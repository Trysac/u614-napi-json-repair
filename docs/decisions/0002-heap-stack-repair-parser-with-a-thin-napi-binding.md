# Heap-stack repair parser with a thin napi binding

Status: accepted (generated, pending human review)

## Context

Repairing large model answers in JavaScript blocks the event loop, and other native parsers do not report what they changed. The repair must report every fix with a UTF-16 offset, survive hostile nesting without a stack overflow, and keep the API of json-repair for Node.js. The manifest is fixed, so the extension is built with cargo rustc as a cdylib.

## Decision

The core in src/repair.rs is a single-pass state machine with an explicit stack of frames in the heap and a mode variable, with no recursion. It builds a small value tree so that duplicate keys can keep the first position and the last value. A work-list writer then produces compact JSON, with numbers formatted like Number.prototype.toString. Valid input is returned untouched. Fixes carry byte offsets, which are sorted and converted to UTF-16 units once at the end. The binding in src/node.rs only converts types and errors, and builds the JavaScript value by running the JSON.parse of the engine on the repaired text. max_depth is capped at 4096 so that dropping the tree cannot overflow the stack.

## Consequences

Nesting depth never uses the call stack and memory is bounded by the input length and the limits. Value and text always agree, because the value is parsed from the text. Lone surrogate escapes are rejected, and valid JSON with such an escape fails with UNREPAIRABLE. The error thrown to JavaScript is a plain Error with the code in its message, which differs from the class of the original library. The napi layer needs the extension to be built and checked outside cargo test.
