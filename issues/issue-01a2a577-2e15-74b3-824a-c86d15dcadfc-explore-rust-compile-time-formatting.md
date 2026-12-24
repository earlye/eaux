---
description: explore rust compile time formatting
---

We now have a pretty good compile-time formatter for C++. It'd be nice
to have the same for Rust if feasible. It may be easier given Rust's
macro system, or it may be more difficult. Curious to explore.

## Goal

Find out whether a Rust formatter is worth building. `format!` already
parses the format string and rejects type mismatches at compile time, so
the only potential benefits are speed and maybe table support. `format!`
formats each field through function pointers. The question is whether
direct calls are enough faster to justify the work.

## Plan

Build a prototype in `rust/text/static-format`, not for publishing.

- A macro that accepts `format!` syntax and formats each field through
  direct calls, with its own integer and float conversion (stable Rust
  cannot construct a `Formatter` outside `write!`).
- Scope: integers, floats and strings, with `{}`, width, alignment, zero
  padding, `{:x}` and `{:.3}`. Output matches `format!` byte for byte,
  checked by tests. Width counts `char`s, as `format!` does.
- Tables are not built; the verdict only discusses them.
- Benchmark `format!`, which is what most people use and what the crate
  is intended to replace, against a form of the prototype that also
  returns a `String`. This comparison matters most.
- Also benchmark writing into a reused buffer: `write!` with standard
  types, `write!` with wrapper types that use the prototype's converters,
  and the prototype.
- The crate's README reports the speedup per case on the machine used and
  says whether it is worth building out.

## Grill Log

### 2026-12-23

- Q: What should a Rust version give that `format!` does not? — A: Answer
  whether it is worth building, with a prototype. It replicates `format!` syntax
  and formats each field through direct calls instead of function pointers, to
  check whether that call overhead is expensive enough to justify the work.
  `format!` already rejects type mismatches at compile time, so the only
  potential benefits are speed and maybe table support.
- Q: How should the benchmark separate the cost of the calls from the cost of
  conversion? — A: If it is faster, the cause does not matter much. Measuring
  all three variants has no downside except AI tokens, so it was read as
  acceptable. The other assumptions (scope, identical output, location,
  verdict) were not objected to.
