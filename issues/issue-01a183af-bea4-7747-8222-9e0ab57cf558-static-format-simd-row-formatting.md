# static_format: investigate SIMD for formatting rows of fixed-precision fields

## Context

Early wants to find out whether SIMD can speed up static_format on rows of data, such as
`%8.3f %8.3f %8.3f %8.3f`. Their sketch of the idea:

- Preallocate the output buffer.
- Load all the parameters.
- Format the fields of the row in parallel instead of one after another.

static_format knows the whole format string at compile time. For a row like this it knows every
field's spec and its fixed width, so each field's place in the output may be computable before
any conversion starts. Fields can widen when a value needs more than 8 characters, so that
can't be assumed.

### Decisions from the grill (2026-12-13)

- Deliverable: a prototype row-formatting path, a benchmark against the current path, and a go/no-go verdict written into this issue. If the prototype is not a clear win it still ships only as an opt-in.
- The SIMD path is opt-in through a separate entry point or policy tag. The default scalar path is untouched.
- AVX2 (x86-64) and NEON (arm64), chosen at compile time, with a scalar fallback. No `-march=native` by default.
- Correctness bar: byte-identical to the scalar path, tested on NaN, infinity, over-width values, negative zero and rounding ties.
- The baseline below is stale. Use the "Current state (after PR #10)" numbers in the Grill Log.

### Current state (historical, before PR #10)

Today every float field is converted on its own with `std::to_chars` (`float_chars` in
`detail/write.hpp`). From the README benchmark (Ryzen 9 3900X, commit `5a5db785`):

- **A lone `%8.3f`:** 52.4 ns (g++) and 51.7 ns (clang). Of that, about 40 ns is libstdc++'s
  `std::to_chars(value, fixed, 3)`, and about 10 ns is static_format's own work, half of it
  width padding.
- **The 30-argument row case** (two `%-12s` labels and 28 `%10.4f`): 1741 ns (g++) and
  1488 ns (clang) into a buffer. That's roughly 53–62 ns per float field. This case is the
  natural baseline for a row experiment.

## Related

- `issues/issue-01a17dba-52d1-70e8-bcaa-180b5caa4ded-static-format-float-speed.md` targets the
  same cost, the per-field fixed-precision float conversion, by vendoring Dragonbox or handing
  number fields to fmt. A SIMD row path would replace per-field conversion for the cases it
  covers, so the two approaches may overlap or compete. Neither blocks the other.

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/detail/write.hpp:199-210`:
  `float_chars` and `shortest_chars`, the current per-field float conversion.
- `c++/text/static_format/include/eaux/text/static_format/detail/sink.hpp`: output buffer
  handling.
- `c++/text/static_format/bench/bench.cpp`: benchmark cases, including the 30-argument row.
- `c++/text/static_format/README.md:95-148`: benchmark results and where static_format loses
  to `FMT_COMPILE`.

## Grill Log

### 2026-12-13

- Context found: the "Current state" numbers above are stale. After PR #10 (vendored Dragonbox and the fmt fixed-precision port), the 30-argument row costs about 688 ns on the Ryzen with g++ (about 23 ns per field) and about 324 ns on the M4 Pro with clang 22 (about 11 ns per field). A lone `%8.3f` takes about 20 ns (Ryzen) and 11 ns (M4). Issue `01a17dba` (float speed) is resolved. The code has no SIMD or arch flags today.
- Q: What should the fix produce? — A: A prototype row-formatting path plus a benchmark against the current path, with a go/no-go verdict recorded in the issue. Merge the prototype only if it wins by a margin. Otherwise the benchmark and findings are the deliverable.
- Q: What bar must the prototype clear to be merged? — A: No fixed speedup threshold. The library should offer the SIMD path as an option alongside the scalar path, so it can be merged as an opt-in even if it is not a universal win. The benchmark records where each path wins (30-argument row, lone field, long rows or many rows).
- Q: How does a caller choose the SIMD path? — A: A separate entry point or policy tag (for example `simd_format(...)` or a `row<simd>` wrapper). The default path is untouched. A policy type leaves room for other backends later, such as CUDA.
- Decided without asking (defaults, no objection): AVX2 on x86-64 and NEON on arm64, selected at compile time; fall back to the scalar path on other targets and when the instructions are not enabled; no `-march=native` in the default build; differential tests against the scalar path for byte-identical output, including NaN, infinity, over-width values, negative zero and rounding ties.
- Note from Early: rounding, over-width values, NaN and infinity can probably be handled branchlessly, but this is unverified. Even if SIMD only wins on large tables, that may justify it, and CUDA is a possible later target.
