//! Tests of the public API, from outside the crate.

use proptest::prelude::*;
use serde_json::{Map, Value, json};

// Its own import group: rustfmt sorts imports within a group, and the crate name varies.
use napi_json_repair::repair::{ErrorCode, FixKind, RepairOptions, Repaired, repair};

fn run(input: &str) -> Repaired {
    let options = RepairOptions::default();
    repair(input, &options).expect("repairable")
}

fn code_of(input: &str) -> ErrorCode {
    let options = RepairOptions::default();
    repair(input, &options).unwrap_err().code
}

fn code_with(input: &str, options: &RepairOptions) -> ErrorCode {
    repair(input, options).unwrap_err().code
}

fn assert_unrepairable(input: &str) {
    assert_eq!(code_of(input), ErrorCode::Unrepairable, "input {input:?}");
}

fn fix_at(out: &Repaired, index: usize) -> (FixKind, &'static str, usize) {
    let fix = &out.fixes[index];
    (fix.kind, fix.detail, fix.offset)
}

#[test]
fn closes_cut_input() {
    let out = run(r#"{"a":1, "b": [1, 2"#);
    assert_eq!(out.text, r#"{"a":1,"b":[1,2]}"#);
    assert_eq!(out.fixes.len(), 2);
    assert_eq!(fix_at(&out, 0), (FixKind::Close, "array", 18));
    assert_eq!(fix_at(&out, 1), (FixKind::Close, "object", 18));
    let value: Value = serde_json::from_str(&out.text).unwrap();
    assert_eq!(value, json!({"a": 1, "b": [1, 2]}));
}

#[test]
fn valid_json_is_returned_verbatim() {
    let inputs = [
        r#"{"a": [1, 2.0, "x"], "b": null}"#,
        "42",
        " [] ",
        r#""s""#,
        "[1.0, 1e2, 0.1]",
        "[220046607042196.12]",
    ];
    for input in inputs {
        let out = run(input);
        assert_eq!(out.text, input);
        assert!(out.fixes.is_empty(), "input {input:?}");
    }
}

#[test]
fn strips_fences_prose_comments_and_bom() {
    let fenced = run("```json\n{\"a\":1}\n```");
    assert_eq!(fenced.text, r#"{"a":1}"#);
    assert_eq!(fix_at(&fenced, 0), (FixKind::Strip, "fence", 0));
    assert_eq!(fix_at(&fenced, 1), (FixKind::Strip, "fence", 16));

    let prose = run("Sure! {\"a\":1} Hope that helps");
    assert_eq!(prose.text, r#"{"a":1}"#);
    assert_eq!(fix_at(&prose, 0), (FixKind::Strip, "prose", 0));
    assert_eq!(fix_at(&prose, 1), (FixKind::Strip, "prose", 14));

    let commented = run("{\"a\":1 /* c */, // x\n \"b\":2}");
    assert_eq!(commented.text, r#"{"a":1,"b":2}"#);
    assert_eq!(fix_at(&commented, 0), (FixKind::Strip, "comment", 7));
    assert_eq!(fix_at(&commented, 1), (FixKind::Strip, "comment", 16));

    let bom = run("\u{feff}{\"a\":1}");
    assert_eq!(bom.text, r#"{"a":1}"#);
    assert_eq!(fix_at(&bom, 0), (FixKind::Strip, "bom", 0));

    let trailing = run(r#"{"a":1} x"#);
    assert_eq!(fix_at(&trailing, 0), (FixKind::Strip, "prose", 8));

    let open_comment = run("[1] /* x");
    assert_eq!(open_comment.text, "[1]");
}

#[test]
fn repairs_commas() {
    let out = run("[1,2,]");
    assert_eq!(out.text, "[1,2]");
    assert_eq!(fix_at(&out, 0), (FixKind::Comma, "trailing comma", 4));

    let out = run("[1 2]");
    assert_eq!(out.text, "[1,2]");
    assert_eq!(fix_at(&out, 0), (FixKind::Comma, "missing comma", 3));

    let out = run(r#"{"a":1,}"#);
    assert_eq!(out.text, r#"{"a":1}"#);
    assert_eq!(fix_at(&out, 0), (FixKind::Comma, "trailing comma", 6));

    let out = run(r#"{"a":1 "b":2}"#);
    assert_eq!(out.text, r#"{"a":1,"b":2}"#);
    assert_eq!(fix_at(&out, 0), (FixKind::Comma, "missing comma", 7));

    let out = run("[1,");
    assert_eq!(out.text, "[1]");
    assert_eq!(fix_at(&out, 0), (FixKind::Comma, "trailing comma", 2));
}

#[test]
fn quotes_unquoted_keys() {
    let out = run("{a:1}");
    assert_eq!(out.text, r#"{"a":1}"#);
    assert_eq!(fix_at(&out, 0), (FixKind::Quote, "unquoted key", 1));
    let out = run("{ab_1 : 2, $c:3}");
    assert_eq!(out.text, r#"{"ab_1":2,"$c":3}"#);
    let out = run(r#"{"a":1 b:2}"#);
    assert_eq!(out.text, r#"{"a":1,"b":2}"#);
}

#[test]
fn replaces_python_literals() {
    let out = run("[True,False,None]");
    assert_eq!(out.text, "[true,false,null]");
    assert_eq!(fix_at(&out, 0), (FixKind::PythonLiteral, "True", 1));
    assert_eq!(fix_at(&out, 1), (FixKind::PythonLiteral, "False", 6));
    assert_eq!(fix_at(&out, 2), (FixKind::PythonLiteral, "None", 12));
}

#[test]
fn escapes_control_characters() {
    let out = run("[\"a\nb\"]");
    assert_eq!(out.text, r#"["a\nb"]"#);
    assert_eq!(fix_at(&out, 0), (FixKind::EscapeControlChar, "newline", 3));
    let out = run("[\"a\tb\rc\u{1}\"]");
    assert_eq!(out.text, r#"["a\tb\rc\u0001"]"#);
    assert_eq!(out.fixes.len(), 3);
}

#[test]
fn drops_dangling_keys() {
    let out = run(r#"{"a":1,"b":}"#);
    assert_eq!(out.text, r#"{"a":1}"#);
    assert_eq!(out.fixes.len(), 1);
    assert_eq!(
        fix_at(&out, 0),
        (FixKind::DropDanglingKey, "key without value", 7)
    );
    let out = run(r#"{"a":1,"b""#);
    assert_eq!(out.text, r#"{"a":1}"#);
    assert_eq!(
        fix_at(&out, 0),
        (FixKind::DropDanglingKey, "key without value", 7)
    );
    let out = run(r#"{"a":1,"b":"#);
    assert_eq!(out.text, r#"{"a":1}"#);
    let out = run(r#"{"a","b":1}"#);
    assert_eq!(out.text, r#"{"b":1}"#);
}

#[test]
fn keeps_the_last_duplicate_value() {
    let out = run(r#"{"a":1,"a":2}"#);
    assert_eq!(out.text, r#"{"a":2}"#);
    assert_eq!(
        fix_at(&out, 0),
        (FixKind::DuplicateKey, "last value kept", 7)
    );
    let out = run(r#"{"a":1,"b":2,"a":3}"#);
    assert_eq!(out.text, r#"{"a":3,"b":2}"#);
}

#[test]
fn replaces_non_finite_literals() {
    let out = run("[NaN,Infinity,-Infinity]");
    assert_eq!(out.text, "[null,null,null]");
    assert_eq!(fix_at(&out, 0), (FixKind::NonFiniteLiteral, "NaN", 1));
    assert_eq!(fix_at(&out, 1), (FixKind::NonFiniteLiteral, "Infinity", 5));
    assert_eq!(
        fix_at(&out, 2),
        (FixKind::NonFiniteLiteral, "-Infinity", 14)
    );
}

#[test]
fn reports_numbers_that_lose_information() {
    let out = run("[1e999]");
    assert_eq!(out.text, "[null]");
    assert_eq!(fix_at(&out, 0), (FixKind::Number, "out-of-range", 1));
    let out = run("[-0]");
    assert_eq!(out.text, "[0]");
    assert_eq!(fix_at(&out, 0), (FixKind::Number, "negative-zero", 1));
    let out = run("[12345678901234567890]");
    assert_eq!(out.text, "[12345678901234567000]");
    assert_eq!(fix_at(&out, 0), (FixKind::Number, "precision", 1));
    let out = run("[1e-999]");
    assert_eq!(out.text, "[0]");
    assert_eq!(fix_at(&out, 0), (FixKind::Number, "precision", 1));
}

#[test]
fn writes_numbers_like_javascript() {
    let out = run("[1.0,1e2,0.1,1E-7,1e21,100000000000000000000,0.000001,-2.50,]");
    let want = "[1,100,0.1,1e-7,1e+21,100000000000000000000,0.000001,-2.5]";
    assert_eq!(out.text, want);
    assert_eq!(out.fixes.len(), 1);
    let out = run("[1.5e300,123e-20,]");
    assert_eq!(out.text, "[1.5e+300,1.23e-18]");
}

#[test]
fn offsets_count_utf16_units() {
    let out = run("[\"\u{1F600}\",1");
    assert_eq!(out.text, "[\"\u{1F600}\",1]");
    assert_eq!(fix_at(&out, 0), (FixKind::Close, "array", 7));
    let out = run("\u{1F600} [1");
    assert_eq!(fix_at(&out, 0), (FixKind::Strip, "prose", 0));
    assert_eq!(fix_at(&out, 1), (FixKind::Close, "array", 5));
}

#[test]
fn fixes_are_sorted_by_offset() {
    let out = run(r#"{"a":1,"a":[1,2 3]}"#);
    assert_eq!(out.text, r#"{"a":[1,2,3]}"#);
    assert_eq!(
        fix_at(&out, 0),
        (FixKind::DuplicateKey, "last value kept", 7)
    );
    assert_eq!(fix_at(&out, 1), (FixKind::Comma, "missing comma", 16));
}

#[test]
fn rejects_what_cannot_be_repaired() {
    let options = RepairOptions::default();
    let err = repair("Sure: 42", &options).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unrepairable);
    assert_eq!(err.offset, 0);
    assert_eq!(err.to_string(), "UNREPAIRABLE at 0");
    assert_eq!(err.code.as_str(), "UNREPAIRABLE");
    let err = repair("[1}", &options).unwrap_err();
    assert_eq!((err.code, err.offset), (ErrorCode::Unrepairable, 2));
    assert_unrepairable(r#"{"a" 1}"#);
    assert_unrepairable("[,]");
    assert_unrepairable("{,}");
    assert_unrepairable("[1,,2]");
    assert_unrepairable("[01]");
    assert_unrepairable("[1a]");
    assert_unrepairable("[1.]");
    assert_unrepairable("[1e]");
    assert_unrepairable("[-]");
    assert_unrepairable("[tru");
    assert_unrepairable("[Nope]");
    assert_unrepairable("['a']");
    assert_unrepairable("{1:2}");
    assert_unrepairable("1 x");
    assert_unrepairable(r#"{"a":1]"#);
    assert_unrepairable(r#"{"a":1 2}"#);
    assert_unrepairable("[1 }");
    assert_unrepairable("]");
    assert_unrepairable("```");
    assert_unrepairable("/* only */");
}

#[test]
fn rejects_blank_input() {
    assert_eq!(code_of(""), ErrorCode::EmptyInput);
    assert_eq!(code_of("   "), ErrorCode::EmptyInput);
    assert_eq!(code_of("\n\t"), ErrorCode::EmptyInput);
    assert_eq!(code_of("\u{feff}"), ErrorCode::EmptyInput);
    assert_eq!(code_of("").to_string(), "EMPTY_INPUT");
}

#[test]
fn deep_nesting_fails_without_overflow() {
    let deep = "[".repeat(100_000);
    assert_eq!(code_of(&deep), ErrorCode::MaxDepth);
    let unlimited = RepairOptions {
        max_depth: usize::MAX,
        ..RepairOptions::default()
    };
    let deeper = "[".repeat(5000);
    assert_eq!(code_with(&deeper, &unlimited), ErrorCode::MaxDepth);
    let braces = "{\"a\":".repeat(600);
    assert_eq!(code_of(&braces), ErrorCode::MaxDepth);
    let nested = format!("{}{}", "[".repeat(400), "]".repeat(400));
    let out = run(&nested);
    assert_eq!(out.text, nested);
    let cut = "[".repeat(300);
    let out = run(&cut);
    assert_eq!(out.fixes.len(), 300);
    assert_eq!(out.text.len(), 600);
}

#[test]
fn defaults_and_limits() {
    let defaults = RepairOptions::default();
    assert_eq!(defaults.max_length, 1_000_000);
    assert_eq!(defaults.max_depth, 512);
    assert_eq!(defaults.max_fixes, 10_000);
    assert!(defaults.allow_truncation);

    let small = RepairOptions {
        max_length: 3,
        ..RepairOptions::default()
    };
    let err = repair("[1,2]", &small).unwrap_err();
    assert_eq!(err.code, ErrorCode::InputTooLarge);
    assert_eq!(err.to_string(), "INPUT_TOO_LARGE at 0");

    let shallow = RepairOptions {
        max_depth: 2,
        ..RepairOptions::default()
    };
    assert_eq!(repair("[[1]]", &shallow).unwrap().text, "[[1]]");
    let err = repair("[[[1]]]", &shallow).unwrap_err();
    assert_eq!((err.code, err.offset), (ErrorCode::MaxDepth, 2));

    let few = RepairOptions {
        max_fixes: 1,
        ..RepairOptions::default()
    };
    assert_eq!(code_with("[1 2 3]", &few), ErrorCode::TooManyFixes);
    assert_eq!(repair("[1 2]", &few).unwrap().text, "[1,2]");
}

#[test]
fn truncation_can_be_refused() {
    let strict = RepairOptions {
        allow_truncation: false,
        ..RepairOptions::default()
    };
    assert_eq!(code_with("[1,2", &strict), ErrorCode::Unrepairable);
    assert_eq!(code_with(r#"{"a":"b"#, &strict), ErrorCode::Unrepairable);
    assert_eq!(code_with("[", &strict), ErrorCode::Unrepairable);
    let err = repair("[1,2", &strict).unwrap_err();
    assert_eq!(err.offset, 4);
    assert_eq!(repair("[1,2]", &strict).unwrap().text, "[1,2]");
}

#[test]
fn only_the_single_quote_escape_is_accepted() {
    let out = run(r#"["it\'s"]"#);
    assert_eq!(out.text, r#"["it's"]"#);
    assert_eq!(fix_at(&out, 0), (FixKind::Quote, "escaped single quote", 4));
    let options = RepairOptions::default();
    let err = repair(r#"["a\q"]"#, &options).unwrap_err();
    assert_eq!((err.code, err.offset), (ErrorCode::Unrepairable, 3));
}

#[test]
fn decodes_unicode_escapes() {
    let pair = r#"["\ud83d\ude00"]"#;
    let out = run(pair);
    assert_eq!(out.text, pair);
    let out = run(r#"["\ud83d\ude00\u00e9\/",]"#);
    assert_eq!(out.text, "[\"\u{1F600}\u{e9}/\"]");
    assert_unrepairable(r#"["\ud83d"]"#);
    assert_unrepairable(r#"["\ude00"]"#);
    assert_unrepairable(r#"["\ud83dx"]"#);
    assert_unrepairable(r#"["\u12G4"]"#);
    assert_unrepairable(r#"["\ud83d\u0041"]"#);
}

#[test]
fn closes_strings_cut_inside_an_escape() {
    assert_eq!(run(r#"["ab\u12"#).text, r#"["ab"]"#);
    assert_eq!(run(r#""ab\"#).text, r#""ab""#);
    assert_eq!(run(r#"["\ud83d\ude"#).text, r#"[""]"#);
    assert_eq!(run(r#"["\ud83d\"#).text, r#"[""]"#);
    assert_eq!(run(r#"["\ud83d"#).text, r#"[""]"#);
    assert_eq!(run(r#""abc"#).text, r#""abc""#);
    let out = run(r#"{"ab"#);
    assert_eq!(out.text, "{}");
}

#[test]
fn handles_top_level_scalars_and_literals() {
    assert_eq!(run("True").text, "true");
    assert_eq!(run("-Infinity").text, "null");
    assert_eq!(run("[-1.5e+3]").text, "[-1.5e+3]");
    assert_eq!(run("[true,false,null]").fixes.len(), 0);
}

#[test]
fn wrapped_and_nested_repairs_compose() {
    let input = "Here you go:\n```json\n{'a': 1}\n```";
    assert_unrepairable(input);
    let input = "Here you go:\n```json\n{a: [True, NaN,], \"b\": 1 // note\n}\n```\nDone";
    let out = run(input);
    assert_eq!(out.text, r#"{"a":[true,null],"b":1}"#);
    let offsets: Vec<usize> = out.fixes.iter().map(|f| f.offset).collect();
    let mut sorted = offsets.clone();
    sorted.sort_unstable();
    assert_eq!(offsets, sorted);
}

fn arb_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-999_999_999_999_999_i64..999_999_999_999_999_i64).prop_map(Value::from),
        any::<f64>()
            .prop_filter("normal", |f| f.is_normal())
            .prop_map(Value::from),
        "\\PC{0,8}".prop_map(Value::String),
    ];
    leaf.prop_recursive(4, 48, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::hash_map("\\PC{0,5}", inner, 0..4)
                .prop_map(|m| Value::Object(m.into_iter().collect::<Map<String, Value>>())),
        ]
    })
}

proptest! {
    #[test]
    fn valid_json_round_trips_without_fixes(value in arb_json()) {
        let text = serde_json::to_string(&value).unwrap();
        let out = run(&text);
        prop_assert!(out.fixes.is_empty());
        prop_assert_eq!(&out.text, &text);
        // serde_json parses floats without exact round trip, so compare via text only.
        prop_assert!(serde_json::from_str::<Value>(&out.text).is_ok());
    }

    #[test]
    fn cut_json_is_repaired_or_unrepairable(value in arb_json(), cut in 0_usize..400) {
        let text = serde_json::to_string(&value).unwrap();
        let count = text.chars().count();
        let prefix: String = text.chars().take(cut % (count + 1)).collect();
        let options = RepairOptions::default();
        match repair(&prefix, &options) {
            Ok(out) => {
                prop_assert!(serde_json::from_str::<Value>(&out.text).is_ok());
            }
            Err(err) if prefix.trim().is_empty() => {
                prop_assert_eq!(err.code, ErrorCode::EmptyInput);
            }
            Err(err) => prop_assert_eq!(err.code, ErrorCode::Unrepairable),
        }
    }

    #[test]
    fn arbitrary_text_never_panics_and_output_is_valid(
        input in r#"[\[\]{}:,"a-z0-9 .\\+-]{0,40}"#
    ) {
        let options = RepairOptions::default();
        if let Ok(out) = repair(&input, &options) {
            prop_assert!(serde_json::from_str::<Value>(&out.text).is_ok(), "text {:?}", out.text);
            let offsets: Vec<usize> = out.fixes.iter().map(|f| f.offset).collect();
            prop_assert!(offsets.windows(2).all(|w| w[0] <= w[1]));
        }
    }
}
