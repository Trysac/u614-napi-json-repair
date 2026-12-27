# napi-json-repair

Repairs broken JSON from language models with a Rust core and a Node.js binding that keeps the API and the fix list of `json-repair`. Repairing a large answer in plain JavaScript blocks the event loop, and other native parsers do not report what they changed. This crate reports every change as a `Fix` with a kind, a UTF-16 offset and a detail.

## Installation

The package is not published to any registry, so install it from the repository:

```sh
git clone https://github.com/Trysac/u614-napi-json-repair
cd u614-napi-json-repair
cargo build --release
```

To use it from another Rust crate, depend on the repository with `cargo add --git`.

## Usage

```rust
use napi_json_repair::repair::{repair, RepairOptions};

let out = repair(r#"{"a":1, "b": [1, 2"#, &RepairOptions::default()).unwrap();
assert_eq!(out.text, r#"{"a":1,"b":[1,2]}"#);
assert_eq!(out.fixes[0].kind.as_str(), "close");
assert_eq!(out.fixes[0].offset, 18);
```

Valid JSON comes back with `text` equal to the input and no fixes. After any fix, `text` is compact JSON, with numbers written as `JSON.stringify` writes them.

## Node.js

The manifest is fixed, so the extension is built with `cargo rustc` and the result is copied under the name `napi_json_repair.node`.

```sh
# Linux
cargo rustc --release --lib --crate-type cdylib
cp target/release/libnapi_json_repair.so napi_json_repair.node

# macOS
cargo rustc --release --lib --crate-type cdylib -- -C link-arg=-undefined -C link-arg=dynamic_lookup
cp target/release/libnapi_json_repair.dylib napi_json_repair.node

# Windows (cmd)
cargo rustc --release --lib --crate-type cdylib
copy target\release\napi_json_repair.dll napi_json_repair.node
```

```js
const { repairJson, tryRepairJson } = require("./napi_json_repair.node");

const r = repairJson('{"a":1, "b": [1, 2');
console.log(r.value, r.text, r.fixes);
console.log(tryRepairJson("Sure: 42")); // null
```

`repairJson` returns `{ value, text, fixes }`, where `value` is the result of the `JSON.parse` of the engine applied to `text`. On failure it throws an `Error` whose message starts with the code and holds the offset, for example `UNREPAIRABLE at 0`. This differs from the error class of `json-repair`. `tryRepairJson` returns `null` for input that cannot be repaired (`UNREPAIRABLE`, `EMPTY_INPUT`) and still throws for the limit errors.

The Node.js binding is not exercised by `cargo test`; check it with the built file.

## Why not json-repair

`json-repair` runs in JavaScript, so a large repair runs on the event loop of the calling process. This crate does the work in native code and returns every change as a `Fix`. Its API and fix list follow `json-repair`; the error reporting differs as described above.

## Public API

Rust, module `napi_json_repair::repair`:

- `repair(input: &str, options: &RepairOptions) -> Result<Repaired, RepairError>`
- `RepairOptions { max_length, max_depth, max_fixes, allow_truncation }`, with `Default`
- `Repaired { text: String, fixes: Vec<Fix> }`
- `Fix { kind: FixKind, offset: usize, detail: &'static str }`; `FixKind::as_str()`
- `RepairError { code: ErrorCode, offset: usize }`; `ErrorCode::as_str()`; the error displays as `CODE at offset`

Rust, module `napi_json_repair::node`: the binding helpers used by the Node.js functions.

Node.js: `repairJson(text, options?)` returns `{ value, text, fixes }`; `tryRepairJson(text, options?)` returns that object or `null`.

## Fix kinds

| Kind | Details |
|---|---|
| `strip` | `prose`, `fence`, `comment`, `bom` |
| `close` | `array`, `object`, `string` |
| `comma` | `trailing comma`, `missing comma` |
| `quote` | `unquoted key`, `escaped single quote` |
| `python-literal` | `True`, `False`, `None` |
| `escape-control-char` | `newline`, `carriage return`, `tab`, `control character` |
| `drop-dangling-key` | `key without value` |
| `duplicate-key` | `last value kept` |
| `non-finite-literal` | `NaN`, `Infinity`, `-Infinity` (become `null`) |
| `number` | `out-of-range`, `negative-zero`, `precision` |

Offsets count UTF-16 units, and `fixes` is sorted by offset.

## Options and limits

| Option | Default | Error when exceeded |
|---|---|---|
| `maxLength` (bytes) | 1000000 | `INPUT_TOO_LARGE` |
| `maxDepth` | 512 | `MAX_DEPTH` |
| `maxFixes` | 10000 | `TOO_MANY_FIXES` |
| `allowTruncation` | `true` | cut input is `UNREPAIRABLE` when `false` |

`maxDepth` is capped at 4096 so that dropping a deep tree never overflows the stack. The parser keeps its own stack in the heap and uses no recursion.

Other errors: `EMPTY_INPUT` for blank input, and `UNREPAIRABLE` for everything else that cannot be repaired. Only the escape `\'` is accepted as a wrong escape; any other wrong escape such as `\q` is `UNREPAIRABLE`. Lone surrogate escapes such as `\ud800` are also `UNREPAIRABLE`.

## Security

See [docs/SECURITY.md](docs/SECURITY.md) for the threat model and its limits.

## Performance

Measured on one machine, release build of this crate against the TypeScript `json-repair` package (`repairJson`, median of 11 timed runs of the per-call mean, lower is better). The inputs are small (30 characters), medium (17 KB, 400 objects) and large (661 KB, 20 000 objects) malformed JSON documents with trailing commas, unquoted keys and `true`/`false` as in the fixture. The large case passes `maxFixes: 1e9` because the default fix limit is 10 000.

| Input | Characters | json-repair (TS), ms per call | this crate (napi), ms per call | TS time / napi time |
| --- | ---: | ---: | ---: | ---: |
| small | 31 | 0.0016 ms | 0.0077 ms | 0.20x |
| medium | 17 381 | 0.4443 ms | 1.2297 ms | 0.36x |
| large | 661 483 | 23.7325 ms | 62.9139 ms | 0.38x |

Machine: Intel Core Ultra 7 258V, 32 GB RAM, Windows 11. Versions: Node.js 26.13.0, Rust stable (`cargo rustc --release --lib --crate-type cdylib`), json-repair as in the `u002` repository at the time of measurement. The napi binary was built from commit `0673865` (the last code change before this README edit) with `cargo rustc --release --lib --crate-type cdylib` and copied to `napi_json_repair.node`. The ratio is json-repair time divided by this crate's time: a ratio below 1 means this crate is slower, so 0.20x means this crate takes about 5 times as long as json-repair.

No speed gain was found on this machine: the napi build is slower than the TypeScript package for every size measured. The measurement does not separate the cost of the N-API string conversion from the repair itself.

## How to verify

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

Then build the extension as shown above and run it on the built file:

```sh
node -e "const m=require('./napi_json_repair.node');const r=m.repairJson('{\"a\":1, \"b\": [1, 2');console.log(r.text,r.fixes.length)"
```

It prints `{"a":1,"b":[1,2]} 2`.

## License

MIT.
