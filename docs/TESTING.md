# Testing

## Running

```sh
cargo test                                  # unit, integration, property and doc tests
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --all --check
```

## Policy

- Integration tests in `tests/` use the public API only. They assert returned values, the fixes with their kinds, offsets and details, and the error codes and offsets.
- Property tests (`proptest!`) in `tests/api.rs` check three things: valid JSON written by `serde_json` comes back unchanged with no fixes; cut JSON is either valid after repair or `UNREPAIRABLE` (or `EMPTY_INPUT` for blank cuts); and arbitrary short text never panics and yields valid JSON with sorted fix offsets.
- The Rust example in the README is compiled and run as a doc test through `src/lib.rs`.
- `tests/api.proptest-regressions` stores seeds of earlier failing cases, which proptest re-runs first.
- The tests use no network and no clock.
- The source files contain no `#[cfg(test)]` unit tests.

## Tiers

There is one tier: everything runs under `cargo test`. The Node.js binding in `src/node.rs` is covered only by the pure helper tests in `tests/node_helpers.rs`; the JavaScript side is checked with the built file, as described in the README.

## Layout

- `tests/api.rs`: integration and property tests of the repair engine, one test per behaviour, including depth, limits, UTF-16 offsets, escapes, numbers and fix ordering.
- `tests/literals.rs`: checks the documented names of fix kinds, error codes and option names.
- `tests/node_helpers.rs`: checks the option conversion, fix conversion, error text and soft-failure rule of the Node.js binding helpers.
- `tests/api.proptest-regressions`: saved proptest seeds.
