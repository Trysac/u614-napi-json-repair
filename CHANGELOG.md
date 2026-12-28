# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Rust core and Node.js binding (`repairJson`, `tryRepairJson`) that repair broken JSON from language models and report every fix with kind, UTF-16 offset and detail.
- Initial project structure from the factory utility template.

### Changed

- Documentation no longer says that the crate keeps the API and the fix list of `json-repair`: the README lists the inputs that only `json-repair` repairs and says that this crate is slower from Node.js.
- Faster repair of objects with many members: keys are indexed only past 16 members, the output text is no longer copied in the Node binding, and the fixes are serialized once in Rust and parsed by the engine's `JSON.parse`. Behaviour and public API are unchanged. The README performance table now reports the core, TS and napi layers separately.
