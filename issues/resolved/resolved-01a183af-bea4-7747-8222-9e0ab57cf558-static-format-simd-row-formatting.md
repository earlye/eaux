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

## Findings

### Verdict: opt-in only, and the opt-in is worth keeping. The speedup comes from the algorithm, not from the vector width.

Prototype: `format.simd_to(out, args...)` on a compiled format (`detail/simd_float.hpp`, plus the
plan code in `static_format.hpp`). `to()` is unchanged. Adjacent `%<width>.<precision>f` fields
(precision 1-12, right aligned, single-byte fill, no `+`, `0`, or `#`) are grouped at compile time,
4 lanes with AVX2+FMA or 2 with NEON. Per group, in vector lanes: scale by 10^p, recover the
product's exact rounding error with an FMA, round half to even on the exact value, check that the
result has at most 15 digits and fits the field, and split it into two 8-digit halves. Per lane,
in integer code: eight digits at a time with a multiply-shift trick, then blank the leading
zeros, place the point and sign, and copy the field to its precomputed offset. If any lane of a
group is NaN, infinity, wider than its field, or 10^15 or more after scaling, the whole group is
formatted by the scalar path (so a widened field shifts what follows correctly). Without AVX2+FMA
or NEON, or with a non-contiguous output iterator, `simd_to` is `to`. The default build gets no
extra flags; `-DEAUX_STATIC_FORMAT_AVX2=ON` adds `-mavx2 -mfma` (`/arch:AVX2` on MSVC) to the
tests and benchmark only.

Correctness: `tests/simd_test.cpp` compares `simd_to` with `to` byte for byte over about 436,000
checks: NaN, +-inf, +-0, denormals, DBL_MAX, exact and near ties at 1-6 decimals, powers of ten
and their neighbours, runs of nines at every width edge, values past 10^15, random magnitudes,
float arguments, mixed string/int/float rows, the 30-argument row shape, and formats that never
take the vector path (`%-8.3f`, `%+8.3f`, `%08.3f`, `%.3f`, `%8.0f`, `%e`, `%g`, centered brace
fields). The digit trick `ascii8` was also checked against snprintf for all 10^8 inputs, in a one-off run that is not committed. All
tests pass.

Benchmarks (Apple M4 Max, arm64 NEON, Apple clang 17.0.0, Release, median of 5 runs, one thread,
not pinned; ns per call, buffer output):

| Case | scalar `to` | `simd_to` | speedup |
| --- | --- | --- | --- |
| lone `%8.3f` | 16.4 | 6.3 | 2.6x |
| 4 fields `%8.3f %8.3f %8.3f %8.3f\n` | 56.5 | 24.4 | 2.3x |
| 30-argument row (2 labels, 28 `%10.4f`) | 493 | 166 | 3.0x |
| 128 fields `%9.3f` | 1983 | 765 | 2.6x |
| 4 fields, every one wider than its field (worst case) | 71.9 | 73.4 | 0.98x |

To separate the algorithm from the lanes, I temporarily replaced the vector type with a
one-lane scalar `double` (same code, no SIMD) and reran: 189 ns on the 30-argument row, 846 ns on
128 fields, 6.6 ns on a lone field, 25.6 ns on 4 fields. So one lane gets about 90% of the
speedup. NEON's two lanes add roughly 10%. The win is mostly that the fixed-width `%f` case with
a small scaled value needs no Dragonbox or fmt digit generation: an exact FMA rounding check plus
a short integer layout replaces it. That experiment was not committed.

Reading of the numbers:

- The row case is not limited by per-field setup. The speedup stays between 2.3x and 3.0x from 1 field to 128 fields.
- When every field misses the fast path the cost is about 2% on top of the scalar path.
- The input-dependence is real: values must be finite, under about 10^15 after scaling, and fit
  the field. A row with many wide values loses the speedup for the whole group of 2 or 4 fields.
- A scalar version of this algorithm (no SIMD) could be added to the default path for
  fixed-width `%f` fields and would capture most of the gain without opt-in or CPU flags. That
  competes with the opt-in SIMD design and is probably the better next step.

Not measured or not done:

- AVX2 timings. This machine is arm64. The AVX2 code compiled with `-mavx2 -mfma` for x86_64 and
  the full test binary passed (644,067 assertions) under Rosetta, which runs AVX2, but I did not
  benchmark it (emulated timings are meaningless). x86 speedup is unknown.
- g++ and MSVC. Both `make` compiler slots here (`g++` and `clang++`) are Apple clang 17, so
  GCC 14, clang 18 and MSVC were not built. The code uses only standard intrinsics and
  `-Wconversion` clean builds, but it is unverified there.
- Only `double` and `float` arguments, only `%f` with a width, only right alignment and a
  single-byte fill. Other fields in the same row use the scalar path.
- No CUDA or other backend. The `simd_to` entry point is a member function, not yet a policy tag.
- `bench/bench.jsonl` was not touched and `make bench-record` was not run.

## Grill Log

### 2026-12-13

- Context found: the "Current state" numbers above are stale. After PR #10 (vendored Dragonbox and the fmt fixed-precision port), the 30-argument row costs about 688 ns on the Ryzen with g++ (about 23 ns per field) and about 324 ns on the M4 Pro with clang 22 (about 11 ns per field). A lone `%8.3f` takes about 20 ns (Ryzen) and 11 ns (M4). Issue `01a17dba` (float speed) is resolved. The code has no SIMD or arch flags today.
- Q: What should the fix produce? — A: A prototype row-formatting path plus a benchmark against the current path, with a go/no-go verdict recorded in the issue. Merge the prototype only if it wins by a margin. Otherwise the benchmark and findings are the deliverable.
- Q: What bar must the prototype clear to be merged? — A: No fixed speedup threshold. The library should offer the SIMD path as an option alongside the scalar path, so it can be merged as an opt-in even if it is not a universal win. The benchmark records where each path wins (30-argument row, lone field, long rows or many rows).
- Q: How does a caller choose the SIMD path? — A: A separate entry point or policy tag (for example `simd_format(...)` or a `row<simd>` wrapper). The default path is untouched. A policy type leaves room for other backends later, such as CUDA.
- Decided without asking (defaults, no objection): AVX2 on x86-64 and NEON on arm64, selected at compile time; fall back to the scalar path on other targets and when the instructions are not enabled; no `-march=native` in the default build; differential tests against the scalar path for byte-identical output, including NaN, infinity, over-width values, negative zero and rounding ties.
- Note from Early: rounding, over-width values, NaN and infinity can probably be handled branchlessly, but this is unverified. Even if SIMD only wins on large tables, that may justify it, and CUDA is a possible later target.
