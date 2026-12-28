# Stack

## Used

| Tool | Why |
|---|---|
| Rust, edition 2024 | `rust-version` 1.88. The core uses the standard library only. |
| Cargo and `Cargo.lock` | Builds and dependency management. |
| napi 3 and napi-derive 3 | Node.js binding in `src/node.rs`. |
| serde_json 1 (dev) | Writes random JSON values in the property tests. |
| proptest 1 (dev) | Property-based tests in `tests/api.rs`. |
| rustfmt and clippy | Formatting and linting; the README commands run clippy with `-D warnings`. |

## Discarded

The specification records no discarded tools.
