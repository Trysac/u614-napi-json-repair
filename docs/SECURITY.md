# Security notes

## Threat model

`napi-json-repair` has no I/O in its core. The Node.js binding receives strings from the calling JavaScript code and returns values to it.

Defended:

- Input size: `max_length` (bytes) is checked before parsing, and larger input fails with `INPUT_TOO_LARGE`.
- Nesting: the parser keeps open containers on a heap stack, not the call stack. `max_depth` is capped at 4096, so deep input fails with `MAX_DEPTH`. The writer is iterative too.
- Fix count: `max_fixes` bounds how many fixes one call may report (`TOO_MANY_FIXES`).
- Error messages hold only the code and the offset, never the input text.
- Invalid escapes and lone surrogate escapes are rejected instead of being decoded silently.

Not defended:

- Content: a repaired value is well-formed JSON, but it is not checked against any schema, and wrong content produced by a model is kept.
- Duplicate keys: the last value silently replaces the first. A `duplicate-key` fix is reported.
- Numbers: precision loss and out-of-range values are reported as fixes, but the repaired value is still returned.
- Limits are set by the caller: `max_length` and `max_fixes` have defaults of 1000000 bytes and 10000 fixes, and a caller may raise them.
- The Node.js binding runs inside the host process and has no sandbox or authentication.
- The Node.js binding is not covered by `cargo test`.

## Publishing

The package is not published to any registry. No publishing credential is used or stored by this repository.
