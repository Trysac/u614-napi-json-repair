# napi-json-repair

Repairs broken JSON from language models with a Rust core and a Node.js binding. It reports every change as a `Fix` with a kind, a UTF-16 offset and a detail. The Node.js functions are synchronous, so a large repair blocks the event loop while it runs.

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

Valid JSON comes back with `text` equal to the input and no fixes. The exceptions are numbers that lose information and duplicate keys, which are rewritten and reported, and lone surrogate escapes, which are rejected. After any fix, `text` is compact JSON, with numbers written as `JSON.stringify` writes them.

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

## Compared with json-repair

This crate was built to be faster than the TypeScript package [`json-repair`](https://github.com/Trysac/u002-json-repair) (`u002-json-repair`). It is not: see [Performance](#performance). From Node.js, prefer `json-repair`, which is faster and repairs more. This crate is for Rust programs that need the same kind of repair without a JavaScript runtime.

It is not a drop-in replacement. The function names and the shape of the result are the same, but these inputs are repaired by `json-repair` and are `UNREPAIRABLE` here:

| Input | Example |
|---|---|
| Strings in single quotes | `{'a': 'b'}` |
| Numbers outside the JSON grammar | `+1`, `.5`, `5.`, `007` |
| Input cut inside a number or a literal | `{"a":1.`, `{"a":tru` |
| Lone surrogate escapes | `"\ud800"` |
| Keys in typographic quotes | `{“a”:1}` |

Some `detail` texts differ (`newline` here, `raw control character` there), errors are plain `Error` objects, and numbers that lose information are rewritten and reported here while `json-repair` leaves them as they are.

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

Measured on one machine, same session, with three layers timed separately: the pure Rust core (`repair`, no Node), the TypeScript `json-repair` package (`repairJson`) and this crate through Node (`repairJson`, napi build). Each value is the median of 11 timed runs of the per-call mean. The inputs are generated: small (35 characters), medium (15 382 characters, about 400 objects) and large (837 782 characters, 20 000 objects) malformed JSON with trailing commas, unquoted keys and `True`/`False`. They are not the fixture used in earlier revisions of this table, so numbers are not comparable with those. The large case passes `maxFixes: 1e9` because the default fix limit is 10 000. Fix counts: small 6, medium 1 601, large 80 001.

| Input | TS json-repair, ms per call | Pure Rust core, ms per call | this crate (napi), ms per call | TS time / napi time |
| --- | ---: | ---: | ---: | ---: |
| small | 0.0015 | 0.0025 | 0.0064 | 0.23x |
| medium | 0.4430 | 0.4747 | 0.7865 | 0.56x |
| large | 24.4765 | 27.7409 | 52.4486 | 0.47x |

Before the work in this section (commit `ad9f3af`, same method and inputs): core small 0.0038, medium 0.8125, large 42.5643 ms; napi small 0.0129, medium 1.9294, large 109.6731 ms. Changes since: objects build their key index only past 16 members (`src/repair.rs`), the output text is no longer cloned in `build_result` (`src/node.rs`), and the fixes are serialized once to a JSON string in Rust and parsed by the engine's `JSON.parse` (`fixes_json` in `src/node.rs`). The previous napi build (commit `d94db29`, built objects one by one) measured large 71.0 ms in a separate same-session run, against 47.3 ms for this build in that run.

Where the time goes: the core is about as fast as json-repair at medium and large (it is within 15 % at both sizes in this run). The napi layer adds about 25 ms on large over the core. This crate is slower than json-repair for every size measured here. Building the 80 001 fix objects directly was the largest single cost before this change; the JSON-string path removes most of it, but the remaining overhead is at the boundary and in `JSON.parse`, which is not measured in isolation with this build. Passing the input in and returning the text are each under 0.4 ms on large.

Machine: Intel Core Ultra 7 258V, 32 GB RAM, Windows 11. Versions: Node.js 26.13.0, Rust stable, json-repair from the `u002` repository loaded with `--experimental-strip-types`. The napi binary was built with `cargo rustc --locked --release --lib --crate-type cdylib` and loaded as `napi_json_repair.node`. The ratio is json-repair time divided by this crate's time: a ratio below 1 means this crate is slower.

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
