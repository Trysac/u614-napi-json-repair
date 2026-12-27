//! The repair engine: pure functions over text, an explicit heap stack and no recursion.

use std::collections::HashMap;
use std::fmt;
use std::num::FpCategory;

/// Default `max_length` in bytes.
pub const DEFAULT_MAX_LENGTH: usize = 1_000_000;
/// Default `max_depth`.
pub const DEFAULT_MAX_DEPTH: usize = 512;
/// Default `max_fixes`.
pub const DEFAULT_MAX_FIXES: usize = 10_000;
/// Ceiling applied to `max_depth`, so that dropping a deep tree cannot overflow the stack.
pub const HARD_MAX_DEPTH: usize = 4096;

/// Limits and switches of one repair call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairOptions {
    /// Largest accepted input in bytes.
    pub max_length: usize,
    /// Deepest accepted nesting, capped at [`HARD_MAX_DEPTH`].
    pub max_depth: usize,
    /// Most fixes one call may report.
    pub max_fixes: usize,
    /// Whether cut input may be closed.
    pub allow_truncation: bool,
}

impl Default for RepairOptions {
    fn default() -> Self {
        Self {
            max_length: DEFAULT_MAX_LENGTH,
            max_depth: DEFAULT_MAX_DEPTH,
            max_fixes: DEFAULT_MAX_FIXES,
            allow_truncation: true,
        }
    }
}

/// The kind of one fix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FixKind {
    /// Text that is not part of the value was removed.
    Strip,
    /// A bracket or string was closed at the end of cut input.
    Close,
    /// A comma was added or removed.
    Comma,
    /// A quote was added or an escape was fixed.
    Quote,
    /// A Python literal was replaced.
    PythonLiteral,
    /// A raw control character inside a string was escaped.
    EscapeControlChar,
    /// A key without a value was dropped.
    DropDanglingKey,
    /// A key appeared twice.
    DuplicateKey,
    /// `NaN` or `Infinity` became `null`.
    NonFiniteLiteral,
    /// A number loses information when read as a double.
    Number,
}

impl FixKind {
    /// The stable name of the kind, as shown to callers.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Strip => "strip",
            Self::Close => "close",
            Self::Comma => "comma",
            Self::Quote => "quote",
            Self::PythonLiteral => "python-literal",
            Self::EscapeControlChar => "escape-control-char",
            Self::DropDanglingKey => "drop-dangling-key",
            Self::DuplicateKey => "duplicate-key",
            Self::NonFiniteLiteral => "non-finite-literal",
            Self::Number => "number",
        }
    }
}

/// One change made to the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fix {
    /// What kind of change it was.
    pub kind: FixKind,
    /// Position in the input, counted in UTF-16 code units.
    pub offset: usize,
    /// A short fixed description of the change.
    pub detail: &'static str,
}

/// The result of a successful repair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repaired {
    /// The input itself when no fix was needed, compact JSON otherwise.
    pub text: String,
    /// The fixes, sorted by offset.
    pub fixes: Vec<Fix>,
}

/// Stable machine-readable error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorCode {
    /// The input is blank.
    EmptyInput,
    /// The input cannot be repaired.
    Unrepairable,
    /// The nesting is deeper than allowed.
    MaxDepth,
    /// The input is longer than allowed.
    InputTooLarge,
    /// More fixes than allowed were needed.
    TooManyFixes,
}

impl ErrorCode {
    /// The stable code string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EmptyInput => "EMPTY_INPUT",
            Self::Unrepairable => "UNREPAIRABLE",
            Self::MaxDepth => "MAX_DEPTH",
            Self::InputTooLarge => "INPUT_TOO_LARGE",
            Self::TooManyFixes => "TOO_MANY_FIXES",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a repair failed; the message never holds any of the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairError {
    /// The stable code.
    pub code: ErrorCode,
    /// Where the problem is, counted in UTF-16 code units.
    pub offset: usize,
}

impl RepairError {
    fn new(code: ErrorCode, offset: usize) -> Self {
        Self { code, offset }
    }
}

impl fmt::Display for RepairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}", self.code, self.offset)
    }
}

impl std::error::Error for RepairError {}

/// Repairs `input` and reports every change.
///
/// # Errors
///
/// Returns a [`RepairError`] when the input is blank, too large, nested too deep, needs
/// more fixes than allowed, or cannot be repaired.
pub fn repair(input: &str, options: &RepairOptions) -> Result<Repaired, RepairError> {
    if input.len() > options.max_length {
        return Err(RepairError::new(ErrorCode::InputTooLarge, 0));
    }
    let body = input.strip_prefix('\u{feff}').unwrap_or(input);
    if body.trim().is_empty() {
        return Err(RepairError::new(ErrorCode::EmptyInput, 0));
    }
    let mut parser = Parser::new(input, options);
    match parser.run() {
        Ok(value) => {
            let fixes = finalize(input, parser.fixes);
            let text = if fixes.is_empty() {
                input.to_string()
            } else {
                serialize(&value)
            };
            Ok(Repaired { text, fixes })
        }
        Err(failure) => {
            let prefix = input.get(..failure.at).unwrap_or(input);
            let offset = prefix.encode_utf16().count();
            Err(RepairError::new(failure.code, offset))
        }
    }
}

type Res<T> = Result<T, Fail>;

struct Fail {
    code: ErrorCode,
    at: usize,
}

fn fail<T>(code: ErrorCode, at: usize) -> Res<T> {
    Err(Fail { code, at })
}

struct RawFix {
    kind: FixKind,
    at: usize,
    detail: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Root,
    ArrItem(bool),
    ArrNext,
    Key(bool),
    Colon,
    ObjVal,
    ObjNext,
}

enum Value {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
}

#[derive(Default)]
struct ObjFrame {
    entries: Vec<(String, Value)>,
    index: HashMap<String, usize>,
    key: Option<(String, usize)>,
}

/// Objects with at most this many members are searched linearly; the key index is built only
/// beyond it, so small objects allocate no hash table and no key copies.
const LINEAR_MEMBERS: usize = 16;

impl ObjFrame {
    /// Stores a member; returns true when the key existed and its value was replaced.
    fn insert(&mut self, key: String, value: Value) -> bool {
        let indexed = !self.index.is_empty();
        let found = if indexed {
            self.index.get(&key).copied()
        } else {
            self.entries.iter().position(|(k, _)| *k == key)
        };
        if let Some(position) = found {
            self.entries[position].1 = value;
            return true;
        }
        if !indexed && self.entries.len() >= LINEAR_MEMBERS {
            self.index = self
                .entries
                .iter()
                .enumerate()
                .map(|(i, (k, _))| (k.clone(), i))
                .collect();
        }
        if !self.index.is_empty() {
            self.index.insert(key.clone(), self.entries.len());
        }
        self.entries.push((key, value));
        false
    }
}

enum Frame {
    Arr(Vec<Value>),
    Obj(ObjFrame),
}

fn frame_name(frame: &Frame) -> &'static str {
    match frame {
        Frame::Arr(_) => "array",
        Frame::Obj(_) => "object",
    }
}

enum Hex {
    Val(u32),
    Eof,
    Bad,
}

#[derive(Clone, Copy)]
enum Lit {
    True,
    False,
    Null,
}

/// Literal words: spelling, the fix when it is not valid JSON, and the value.
const WORDS: [(&str, Option<FixKind>, Lit); 8] = [
    ("true", None, Lit::True),
    ("false", None, Lit::False),
    ("null", None, Lit::Null),
    ("True", Some(FixKind::PythonLiteral), Lit::True),
    ("False", Some(FixKind::PythonLiteral), Lit::False),
    ("None", Some(FixKind::PythonLiteral), Lit::Null),
    ("NaN", Some(FixKind::NonFiniteLiteral), Lit::Null),
    ("Infinity", Some(FixKind::NonFiniteLiteral), Lit::Null),
];

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'$'
}

fn is_ident_char(c: u8) -> bool {
    is_ident_start(c) || c.is_ascii_digit()
}

fn is_glue(c: u8) -> bool {
    is_ident_char(c) || matches!(c, b'.' | b'+' | b'-')
}

fn is_special(c: u8) -> bool {
    c == b'"' || c == b'\\' || c < 0x20
}

fn starts_value(c: u8) -> bool {
    matches!(c, b'"' | b'{' | b'[' | b'-') || c.is_ascii_alphanumeric()
}

fn control_name(c: u8) -> &'static str {
    match c {
        b'\n' => "newline",
        b'\r' => "carriage return",
        b'\t' => "tab",
        _ => "control character",
    }
}

fn prose_end(rest: &[u8]) -> Option<usize> {
    for (i, &c) in rest.iter().enumerate() {
        if c == b'{' || c == b'[' || rest[i..].starts_with(b"```") {
            return Some(i);
        }
    }
    None
}

struct Parser<'a> {
    src: &'a str,
    b: &'a [u8],
    pos: usize,
    opts: &'a RepairOptions,
    max_depth: usize,
    fixes: Vec<RawFix>,
    stack: Vec<Frame>,
    mode: Mode,
    comma: usize,
    root: Option<Value>,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, opts: &'a RepairOptions) -> Self {
        Self {
            src,
            b: src.as_bytes(),
            pos: 0,
            opts,
            max_depth: opts.max_depth.min(HARD_MAX_DEPTH),
            fixes: Vec::new(),
            stack: Vec::new(),
            mode: Mode::Root,
            comma: 0,
            root: None,
        }
    }

    fn fix(&mut self, kind: FixKind, at: usize, detail: &'static str) -> Res<()> {
        self.fixes.push(RawFix { kind, at, detail });
        if self.fixes.len() > self.opts.max_fixes {
            return fail(ErrorCode::TooManyFixes, at);
        }
        Ok(())
    }

    fn run(&mut self) -> Res<Value> {
        if self.src.starts_with('\u{feff}') {
            self.fix(FixKind::Strip, 0, "bom")?;
            self.pos = '\u{feff}'.len_utf8();
        }
        self.leading()?;
        while self.root.is_none() {
            self.skip_trivia()?;
            if self.pos >= self.b.len() {
                self.finish_truncated()?;
            } else {
                self.step()?;
            }
        }
        let Some(root) = self.root.take() else {
            return fail(ErrorCode::Unrepairable, self.pos);
        };
        self.trailing(&root)?;
        Ok(root)
    }

    fn skip_line(&mut self) {
        let rest = &self.b[self.pos..];
        let newline = rest.iter().position(|&c| c == b'\n');
        self.pos = newline.map_or(self.b.len(), |i| self.pos + i + 1);
    }

    fn skip_trivia(&mut self) -> Res<()> {
        let b = self.b;
        loop {
            while self.pos < b.len() && is_space(b[self.pos]) {
                self.pos += 1;
            }
            let rest = &b[self.pos..];
            if rest.starts_with(b"//") {
                self.fix(FixKind::Strip, self.pos, "comment")?;
                self.skip_line();
            } else if rest.starts_with(b"/*") {
                self.fix(FixKind::Strip, self.pos, "comment")?;
                let from = self.pos + 2;
                let close = b[from..].windows(2).position(|w| w == b"*/");
                self.pos = close.map_or(b.len(), |i| from + i + 2);
            } else {
                return Ok(());
            }
        }
    }

    fn word_at(&self) -> (&'a str, usize) {
        let mut end = self.pos;
        while end < self.b.len() && is_ident_char(self.b[end]) {
            end += 1;
        }
        (&self.src[self.pos..end], end)
    }

    fn value_starts_here(&self) -> bool {
        let c = self.b[self.pos];
        match c {
            b'{' | b'[' | b'"' | b'0'..=b'9' => true,
            b'-' => {
                let next = self.b.get(self.pos + 1).copied();
                next.is_some_and(|n| n.is_ascii_digit() || n == b'I')
            }
            _ if is_ident_start(c) => {
                let (word, _) = self.word_at();
                WORDS.iter().any(|w| w.0 == word)
            }
            _ => false,
        }
    }

    fn leading(&mut self) -> Res<()> {
        loop {
            self.skip_trivia()?;
            if self.pos >= self.b.len() {
                return fail(ErrorCode::Unrepairable, self.pos);
            }
            if self.b[self.pos..].starts_with(b"```") {
                self.fix(FixKind::Strip, self.pos, "fence")?;
                self.skip_line();
            } else if self.value_starts_here() {
                return Ok(());
            } else {
                self.strip_prose()?;
            }
        }
    }

    fn strip_prose(&mut self) -> Res<()> {
        let start = self.pos;
        let Some(len) = prose_end(&self.b[start..]) else {
            return fail(ErrorCode::Unrepairable, start);
        };
        self.fix(FixKind::Strip, start, "prose")?;
        self.pos = start + len;
        Ok(())
    }

    fn trailing(&mut self, root: &Value) -> Res<()> {
        self.skip_trivia()?;
        while self.b[self.pos..].starts_with(b"```") {
            self.fix(FixKind::Strip, self.pos, "fence")?;
            self.skip_line();
            self.skip_trivia()?;
        }
        if self.pos >= self.b.len() {
            return Ok(());
        }
        if matches!(root, Value::Arr(_) | Value::Obj(_)) {
            return self.fix(FixKind::Strip, self.pos, "prose");
        }
        fail(ErrorCode::Unrepairable, self.pos)
    }

    fn step(&mut self) -> Res<()> {
        let c = self.b[self.pos];
        match self.mode {
            Mode::Root | Mode::ObjVal => self.step_value(c),
            Mode::ArrItem(_) | Mode::ArrNext => self.step_array(c),
            Mode::Key(_) | Mode::Colon | Mode::ObjNext => self.step_object(c),
        }
    }

    fn step_value(&mut self, c: u8) -> Res<()> {
        if self.mode == Mode::ObjVal && (c == b'}' || c == b',') {
            return self.drop_dangling();
        }
        if let Some(value) = self.start_value()? {
            self.complete(value)?;
        }
        Ok(())
    }

    fn step_array(&mut self, c: u8) -> Res<()> {
        if let Mode::ArrItem(after_comma) = self.mode {
            return match c {
                b']' => self.close_bracket(after_comma),
                b',' => fail(ErrorCode::Unrepairable, self.pos),
                _ => self.step_value(c),
            };
        }
        match c {
            b',' => {
                self.comma = self.pos;
                self.pos += 1;
                self.mode = Mode::ArrItem(true);
                Ok(())
            }
            b']' => self.close_bracket(false),
            _ if starts_value(c) => {
                self.fix(FixKind::Comma, self.pos, "missing comma")?;
                self.mode = Mode::ArrItem(false);
                Ok(())
            }
            _ => fail(ErrorCode::Unrepairable, self.pos),
        }
    }

    fn step_object(&mut self, c: u8) -> Res<()> {
        match self.mode {
            Mode::Key(after_comma) => self.step_key(c, after_comma),
            Mode::Colon => match c {
                b':' => {
                    self.pos += 1;
                    self.mode = Mode::ObjVal;
                    Ok(())
                }
                b'}' | b',' => self.drop_dangling(),
                _ => fail(ErrorCode::Unrepairable, self.pos),
            },
            _ => self.step_after_member(c),
        }
    }

    fn step_key(&mut self, c: u8, after_comma: bool) -> Res<()> {
        let at = self.pos;
        match c {
            b'}' => self.close_bracket(after_comma),
            b'"' => {
                let key = self.parse_string()?;
                self.set_key(key, at);
                Ok(())
            }
            _ if is_ident_start(c) => {
                let (word, end) = self.word_at();
                self.fix(FixKind::Quote, at, "unquoted key")?;
                self.pos = end;
                self.set_key(word.to_string(), at);
                Ok(())
            }
            _ => fail(ErrorCode::Unrepairable, at),
        }
    }

    fn step_after_member(&mut self, c: u8) -> Res<()> {
        match c {
            b',' => {
                self.comma = self.pos;
                self.pos += 1;
                self.mode = Mode::Key(true);
                Ok(())
            }
            b'}' => self.close_bracket(false),
            _ if c == b'"' || is_ident_start(c) => {
                self.fix(FixKind::Comma, self.pos, "missing comma")?;
                self.mode = Mode::Key(false);
                Ok(())
            }
            _ => fail(ErrorCode::Unrepairable, self.pos),
        }
    }

    fn set_key(&mut self, key: String, at: usize) {
        if let Some(Frame::Obj(obj)) = self.stack.last_mut() {
            obj.key = Some((key, at));
        }
        self.mode = Mode::Colon;
    }

    fn close_bracket(&mut self, after_comma: bool) -> Res<()> {
        if after_comma {
            self.fix(FixKind::Comma, self.comma, "trailing comma")?;
        }
        self.pos += 1;
        self.close_top()
    }

    fn close_top(&mut self) -> Res<()> {
        let value = match self.stack.pop() {
            Some(Frame::Arr(items)) => Value::Arr(items),
            Some(Frame::Obj(obj)) => Value::Obj(obj.entries),
            None => return fail(ErrorCode::Unrepairable, self.pos),
        };
        self.complete(value)
    }

    fn complete(&mut self, value: Value) -> Res<()> {
        let at = self.pos;
        match self.stack.last_mut() {
            None => {
                self.root = Some(value);
                Ok(())
            }
            Some(Frame::Arr(items)) => {
                items.push(value);
                self.mode = Mode::ArrNext;
                Ok(())
            }
            Some(Frame::Obj(obj)) => {
                let Some((key, key_at)) = obj.key.take() else {
                    return fail(ErrorCode::Unrepairable, at);
                };
                let duplicate = obj.insert(key, value);
                self.mode = Mode::ObjNext;
                if duplicate {
                    self.fix(FixKind::DuplicateKey, key_at, "last value kept")?;
                }
                Ok(())
            }
        }
    }

    fn drop_dangling(&mut self) -> Res<()> {
        let key_at = match self.stack.last_mut() {
            Some(Frame::Obj(obj)) => obj.key.take().map(|k| k.1),
            _ => None,
        };
        self.mode = Mode::ObjNext;
        if let Some(at) = key_at {
            self.fix(FixKind::DropDanglingKey, at, "key without value")?;
        }
        Ok(())
    }

    fn finish_truncated(&mut self) -> Res<()> {
        let end = self.b.len();
        if self.stack.is_empty() || !self.opts.allow_truncation {
            return fail(ErrorCode::Unrepairable, end);
        }
        match self.mode {
            Mode::ObjVal | Mode::Colon => self.drop_dangling()?,
            Mode::ArrItem(true) | Mode::Key(true) => {
                self.fix(FixKind::Comma, self.comma, "trailing comma")?;
            }
            _ => {}
        }
        while let Some(top) = self.stack.last() {
            let detail = frame_name(top);
            self.fix(FixKind::Close, end, detail)?;
            self.close_top()?;
        }
        Ok(())
    }

    fn start_value(&mut self) -> Res<Option<Value>> {
        let c = self.b[self.pos];
        match c {
            b'{' | b'[' => {
                if self.stack.len() >= self.max_depth {
                    return fail(ErrorCode::MaxDepth, self.pos);
                }
                self.pos += 1;
                if c == b'{' {
                    self.stack.push(Frame::Obj(ObjFrame::default()));
                    self.mode = Mode::Key(false);
                } else {
                    self.stack.push(Frame::Arr(Vec::new()));
                    self.mode = Mode::ArrItem(false);
                }
                Ok(None)
            }
            b'"' => self.parse_string().map(|s| Some(Value::Str(s))),
            b'-' | b'0'..=b'9' => self.parse_number().map(Some),
            _ if is_ident_start(c) => self.parse_word().map(Some),
            _ => fail(ErrorCode::Unrepairable, self.pos),
        }
    }

    fn parse_word(&mut self) -> Res<Value> {
        let start = self.pos;
        let (word, end) = self.word_at();
        let Some(&(name, kind, lit)) = WORDS.iter().find(|w| w.0 == word) else {
            return fail(ErrorCode::Unrepairable, start);
        };
        if let Some(kind) = kind {
            self.fix(kind, start, name)?;
        }
        self.pos = end;
        Ok(match lit {
            Lit::True => Value::Bool(true),
            Lit::False => Value::Bool(false),
            Lit::Null => Value::Null,
        })
    }

    fn boundary(&self, start: usize) -> Res<()> {
        let next = self.b.get(self.pos).copied();
        if next.is_some_and(is_glue) {
            return fail(ErrorCode::Unrepairable, start);
        }
        Ok(())
    }

    fn scan_digits(&self, from: usize) -> usize {
        let mut end = from;
        while end < self.b.len() && self.b[end].is_ascii_digit() {
            end += 1;
        }
        end
    }

    fn parse_number(&mut self) -> Res<Value> {
        let start = self.pos;
        let b = self.b;
        let mut i = start;
        if b[i] == b'-' {
            i += 1;
            if b[i..].starts_with(b"Infinity") {
                self.fix(FixKind::NonFiniteLiteral, start, "-Infinity")?;
                self.pos = i + 8;
                self.boundary(start)?;
                return Ok(Value::Null);
            }
        }
        let int_start = i;
        i = self.scan_digits(i);
        let leading_zero = i - int_start > 1 && b[int_start] == b'0';
        if i == int_start || leading_zero {
            return fail(ErrorCode::Unrepairable, start);
        }
        if b.get(i) == Some(&b'.') {
            let from = i + 1;
            i = self.scan_digits(from);
            if i == from {
                return fail(ErrorCode::Unrepairable, start);
            }
        }
        if matches!(b.get(i), Some(b'e' | b'E')) {
            i += 1;
            if matches!(b.get(i), Some(b'+' | b'-')) {
                i += 1;
            }
            let from = i;
            i = self.scan_digits(from);
            if i == from {
                return fail(ErrorCode::Unrepairable, start);
            }
        }
        let (text, detail) = classify_number(&self.src[start..i]);
        self.pos = i;
        self.boundary(start)?;
        if let Some(detail) = detail {
            self.fix(FixKind::Number, start, detail)?;
        }
        Ok(Value::Num(text))
    }

    fn parse_string(&mut self) -> Res<String> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let from = self.pos;
            while self.pos < self.b.len() && !is_special(self.b[self.pos]) {
                self.pos += 1;
            }
            out.push_str(&self.src[from..self.pos]);
            if self.pos >= self.b.len() {
                return self.unterminated(out);
            }
            let c = self.b[self.pos];
            if c == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if c == b'\\' {
                if !self.escape(&mut out)? {
                    return self.unterminated(out);
                }
            } else {
                self.fix(FixKind::EscapeControlChar, self.pos, control_name(c))?;
                out.push(char::from(c));
                self.pos += 1;
            }
        }
    }

    fn unterminated(&mut self, out: String) -> Res<String> {
        let end = self.b.len();
        if !self.opts.allow_truncation {
            return fail(ErrorCode::Unrepairable, end);
        }
        self.fix(FixKind::Close, end, "string")?;
        Ok(out)
    }

    /// Reads one escape; returns false when the input ends inside it.
    fn escape(&mut self, out: &mut String) -> Res<bool> {
        let at = self.pos;
        let Some(&e) = self.b.get(at + 1) else {
            self.pos = self.b.len();
            return Ok(false);
        };
        let simple = match e {
            b'"' => Some('"'),
            b'\\' => Some('\\'),
            b'/' => Some('/'),
            b'b' => Some('\u{8}'),
            b'f' => Some('\u{c}'),
            b'n' => Some('\n'),
            b'r' => Some('\r'),
            b't' => Some('\t'),
            _ => None,
        };
        if let Some(ch) = simple {
            out.push(ch);
            self.pos = at + 2;
            return Ok(true);
        }
        match e {
            b'\'' => {
                self.fix(FixKind::Quote, at, "escaped single quote")?;
                out.push('\'');
                self.pos = at + 2;
                Ok(true)
            }
            b'u' => {
                if let Some((ch, end)) = self.unicode_escape(at)? {
                    out.push(ch);
                    self.pos = end;
                    Ok(true)
                } else {
                    self.pos = self.b.len();
                    Ok(false)
                }
            }
            _ => fail(ErrorCode::Unrepairable, at),
        }
    }

    fn hex4(&self, from: usize) -> Hex {
        let mut v = 0_u32;
        for i in 0..4 {
            if from + i >= self.b.len() {
                return Hex::Eof;
            }
            match char::from(self.b[from + i]).to_digit(16) {
                Some(d) => v = v * 16 + d,
                None => return Hex::Bad,
            }
        }
        Hex::Val(v)
    }

    /// Decodes a `\u` escape; None means the input ends inside it.
    fn unicode_escape(&self, at: usize) -> Res<Option<(char, usize)>> {
        let hi = match self.hex4(at + 2) {
            Hex::Val(v) => v,
            Hex::Eof => return Ok(None),
            Hex::Bad => return fail(ErrorCode::Unrepairable, at),
        };
        if (0xDC00..0xE000).contains(&hi) {
            return fail(ErrorCode::Unrepairable, at);
        }
        if !(0xD800..0xDC00).contains(&hi) {
            let Some(ch) = char::from_u32(hi) else {
                return fail(ErrorCode::Unrepairable, at);
            };
            return Ok(Some((ch, at + 6)));
        }
        let next = at + 6;
        let n = self.b.len();
        if next >= n || (self.b[next] == b'\\' && next + 1 >= n) {
            return Ok(None);
        }
        if self.b[next] != b'\\' || self.b[next + 1] != b'u' {
            return fail(ErrorCode::Unrepairable, at);
        }
        match self.hex4(next + 2) {
            Hex::Val(lo) if (0xDC00..0xE000).contains(&lo) => {
                let code = 0x1_0000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                Ok(char::from_u32(code).map(|c| (c, next + 6)))
            }
            Hex::Eof => Ok(None),
            _ => fail(ErrorCode::Unrepairable, at),
        }
    }
}

/// Sorts the fixes by position and converts byte offsets to UTF-16 units in one pass.
fn finalize(input: &str, mut raw: Vec<RawFix>) -> Vec<Fix> {
    raw.sort_by_key(|f| f.at);
    let mut chars = input.char_indices();
    let mut current = chars.next();
    let mut units = 0_usize;
    let mut out = Vec::with_capacity(raw.len());
    for f in raw {
        while let Some((index, ch)) = current {
            if index >= f.at {
                break;
            }
            units += ch.len_utf16();
            current = chars.next();
        }
        out.push(Fix {
            kind: f.kind,
            offset: units,
            detail: f.detail,
        });
    }
    out
}

enum Work<'a> {
    Val(&'a Value),
    Key(&'a str),
    Lit(&'static str),
}

/// Writes compact JSON with an explicit work list, so depth never uses the call stack.
fn serialize(root: &Value) -> String {
    let mut out = String::new();
    let mut work = vec![Work::Val(root)];
    while let Some(item) = work.pop() {
        match item {
            Work::Lit(s) => out.push_str(s),
            Work::Key(k) => {
                write_string(&mut out, k);
                out.push(':');
            }
            Work::Val(v) => push_value(v, &mut out, &mut work),
        }
    }
    out
}

fn push_value<'a>(value: &'a Value, out: &mut String, work: &mut Vec<Work<'a>>) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Num(n) => out.push_str(n),
        Value::Str(s) => write_string(out, s),
        Value::Arr(items) => {
            out.push('[');
            work.push(Work::Lit("]"));
            for (i, item) in items.iter().enumerate().rev() {
                work.push(Work::Val(item));
                if i > 0 {
                    work.push(Work::Lit(","));
                }
            }
        }
        Value::Obj(entries) => {
            out.push('{');
            work.push(Work::Lit("}"));
            for (i, (key, val)) in entries.iter().enumerate().rev() {
                work.push(Work::Val(val));
                work.push(Work::Key(key));
                if i > 0 {
                    work.push(Work::Lit(","));
                }
            }
        }
    }
}

fn hex_digit(v: u32) -> char {
    char::from_digit(v, 16).unwrap_or('0')
}

/// Writes a string the way `JSON.stringify` does.
pub(crate) fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        let short = match ch {
            '"' => Some('"'),
            '\\' => Some('\\'),
            '\u{8}' => Some('b'),
            '\u{c}' => Some('f'),
            '\n' => Some('n'),
            '\r' => Some('r'),
            '\t' => Some('t'),
            _ => None,
        };
        if let Some(letter) = short {
            out.push('\\');
            out.push(letter);
        } else if u32::from(ch) < 0x20 {
            let code = u32::from(ch);
            out.push_str("\\u00");
            out.push(hex_digit(code >> 4));
            out.push(hex_digit(code & 15));
        } else {
            out.push(ch);
        }
    }
    out.push('"');
}

fn to_i64(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX / 4)
}

fn to_usize(n: i64) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// The shortest round-trip digits of `f` and the position of the decimal point.
fn shortest_digits(f: f64) -> (String, i64) {
    let text = format!("{:e}", f.abs());
    let (mantissa, exponent) = text.split_once('e').unwrap_or((text.as_str(), "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    (digits, exponent.parse::<i64>().unwrap_or(0) + 1)
}

fn push_exponent(out: &mut String, digits: &str, exponent: i64) {
    let (first, rest) = digits.split_at(1);
    out.push_str(first);
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out.push('e');
    out.push(if exponent < 0 { '-' } else { '+' });
    out.push_str(&exponent.abs().to_string());
}

/// Formats a finite non-zero double the way `Number.prototype.toString` does.
fn js_number(f: f64) -> String {
    let (digits, point) = shortest_digits(f);
    let count = to_i64(digits.len());
    let mut out = String::new();
    if f < 0.0 {
        out.push('-');
    }
    if (count..=21).contains(&point) {
        out.push_str(&digits);
        out.push_str(&"0".repeat(to_usize(point - count)));
    } else if (1..=21).contains(&point) {
        let (whole, fraction) = digits.split_at(to_usize(point));
        out.push_str(whole);
        out.push('.');
        out.push_str(fraction);
    } else if (-5..=0).contains(&point) {
        out.push_str("0.");
        out.push_str(&"0".repeat(to_usize(-point)));
        out.push_str(&digits);
    } else {
        push_exponent(&mut out, &digits, point - 1);
    }
    out
}

fn parse_exponent(text: &str) -> i64 {
    let digits = text.trim_start_matches(['+', '-']);
    let value = digits.parse::<i64>().unwrap_or(i64::MAX / 4);
    let sign = if text.starts_with('-') { -1 } else { 1 };
    value * sign
}

/// The significant digits of a literal and the position of its decimal point.
fn literal_canon(literal: &str) -> (String, i64) {
    let body = literal.trim_start_matches('-');
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(i) => (&body[..i], parse_exponent(&body[i + 1..])),
        None => (body, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let all = format!("{whole}{fraction}");
    let trimmed = all.trim_start_matches('0');
    let skipped = to_i64(all.len() - trimmed.len());
    let point = to_i64(whole.len()) + exponent - skipped;
    (trimmed.trim_end_matches('0').to_string(), point)
}

fn zero_detail(literal: &str, digits: &str) -> Option<&'static str> {
    if digits.is_empty() {
        return literal.starts_with('-').then_some("negative-zero");
    }
    Some("precision")
}

/// Returns the text a number is written as and the loss it causes, if any.
fn classify_number(literal: &str) -> (String, Option<&'static str>) {
    let out_of_range = (String::from("null"), Some("out-of-range"));
    let Ok(value) = literal.parse::<f64>() else {
        return out_of_range;
    };
    if value.is_infinite() {
        return out_of_range;
    }
    let (digits, _) = literal_canon(literal);
    if matches!(value.classify(), FpCategory::Zero) {
        return (String::from("0"), zero_detail(literal, &digits));
    }
    let (short, _) = shortest_digits(value);
    // The literal and the shortest form name the same double. When both have the
    // same digit count the literal loses nothing, even if the two tie-breaks pick
    // different last digits (serde_json writes ...196.12 where Rust prints ...196.13).
    let exact = digits.len() <= short.len();
    let detail = if exact { None } else { Some("precision") };
    (js_number(value), detail)
}
