# Project record

## Objective

Repairs broken JSON from language models with a Rust core and a Node.js binding, and reports every change. The aim of being faster than `json-repair` from Node.js was not reached; see Performance in the README.

## Scope

- In scope: the repair engine, its options, fixes and errors, and the Node.js functions `repairJson` and `tryRepairJson`.
- Out of scope: publishing npm packages with binaries, streaming input, and browsers.

## Timeline

| Date | Event                                                 |
| ---- | ----------------------------------------------------- |
| 2026 | Repository created from the factory utility template. |

## Effort metrics

Values are recorded only when they have been measured.

| Metric                  | Value               |
| ----------------------- | ------------------- |
| Tokens (input / output) | 330263 / 143055     |
| Hours (human)           | pending measurement |
| Cost (USD)              | 0.8623              |
