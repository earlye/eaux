---
description: explore rust compile time formatting
---

We now have a pretty good compile-time formatter for C++. It'd be nice
to have the same for Rust if feasible. It may be easier given Rust's
macro system, or it may be more difficult. Curious to explore.

## Grill Log

### 2026-12-23

- Q: What should a Rust version give that `format!` does not? — A: Answer
  whether it is worth building, with a prototype. It replicates `format!` syntax
  and formats each field through direct calls instead of function pointers, to
  check whether that call overhead is expensive enough to justify the work.
  `format!` already rejects type mismatches at compile time, so the only
  potential benefits are speed and maybe table support.
