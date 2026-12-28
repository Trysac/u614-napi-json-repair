# Architecture

`napi-json-repair` has a pure core and a thin binding.

| Module | Role |
|---|---|
| `src/repair.rs` | The engine: options, fixes, errors, the parser and the writer. No I/O and no global state. |
| `src/node.rs` | The Node.js binding: converts options, fixes and errors, and builds the result object. It holds no repair logic. |
| `src/lib.rs` | Declares both modules and includes the README as crate documentation, so its Rust example runs as a doc test. |

## The parser

The parser reads the input as bytes and keeps its own stack of open arrays and objects in the heap. A mode value records what is expected next (a value, a key, a colon, a comma or a closing bracket), so nesting never uses the call stack. The depth limit applies to that stack. The writer that produces compact JSON also uses an explicit work list.

Every repair is recorded as a fix with a byte position. At the end the fixes are sorted stably by position, and the byte positions are converted to UTF-16 units in one pass over the input.

## Output

When no fix was needed, the input is returned unchanged. Otherwise the tree is written as compact JSON, with string escapes as `JSON.stringify` writes them and numbers formatted like `Number.prototype.toString`. Duplicate keys keep the position of the first occurrence and the value of the last.

## Limits

| Limit | Default | Error |
|---|---|---|
| `max_length` (bytes) | 1000000 | `INPUT_TOO_LARGE` |
| `max_depth` | 512, capped at 4096 | `MAX_DEPTH` |
| `max_fixes` | 10000 | `TOO_MANY_FIXES` |

Errors carry a stable code and an offset. Their messages never contain the input.

## Node.js value

The binding passes the repaired text to the `JSON.parse` of the JavaScript engine, so `value` is what JavaScript builds from `text`.

## Known limits

Lone surrogate escapes are rejected, because a Rust string cannot hold them. `tryRepairJson` returns `null` only for `UNREPAIRABLE` and `EMPTY_INPUT`.
