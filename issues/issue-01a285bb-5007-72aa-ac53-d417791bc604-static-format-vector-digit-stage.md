# static_format: a vector digit stage for float -> string

## Context

Raised during the grill on the columnar-tables issue
(`issues/issue-01a183dc-f328-747f-bb86-109cfc9e3cf4-static-format-simd-columnar-tables.md`).

In `format_fixed` (`simd_float.hpp`), only the rounding and the split of the scaled integer into
`high` and `low` (each below 10^8) run in vector registers. The rounding has no branches. After
that, the digit stage runs one value at a time in a scalar `for` loop:

- `ascii8` converts each of the two 32-bit halves to eight ASCII digits with 64-bit multiply
  tricks.
- The leading-zero count (`countr_zero`) and the `blank >= 8` mask choices use ternaries. The
  compiler will probably turn them into conditional moves; this has not been checked in the
  generated code.
- The result is assembled into a temporary buffer and copied to the field with `memcpy`.

The goal is to move the digit stage into vector registers as well, so a batch of values is
converted with the same instructions across all lanes. This matters most for the columnar-table
work, where a column is a long run of same-spec values.

## Open questions

- Whether the scalar digit stage is actually the bottleneck. This needs a profile or a benchmark
  that isolates it (`bench/bench.cpp` has `row_simd_pfmt` and related cases).
- Which technique to use for the vector conversion. Not yet chosen.
- NEON (2 lanes of double) and AVX2 (4 lanes) have different widths and different integer
  instructions, so the stage may need a separate implementation for each.
- The output must stay byte-identical to `to()`; `tests/simd_test.cpp` already runs differential
  tests of `simd_to` against `to`.

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/detail/simd_float.hpp:122-200` — `format_fixed`, with the scalar digit loop at line 169.
- `c++/text/static_format/include/eaux/text/static_format/detail/simd_float.hpp:110-120` — `ascii8`.
- `c++/text/static_format/bench/bench.cpp` — SIMD benchmark cases.
- `c++/text/static_format/tests/simd_test.cpp` — differential tests.
