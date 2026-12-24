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

## Plan (from the grill)

1. Skip converting the high 8 digits at compile time when `Width <= 9`, and measure it alone.
2. Write a vector digit stage for both NEON (arm64) and AVX2 (x86_64).
3. The caller chooses the vector or the scalar digit stage through a policy, so that they can
   benchmark on their own hardware. There is no speedup bar for merging. The shape is a template
   argument, `fmt.simd_to<simd::scalar_digits>(...)` or `fmt.simd_to<simd::vector_digits>(...)`,
   and the table API's SIMD path takes the same parameter. `scalar_digits` is the default. On a
   build without NEON or AVX2, both policies behave like `to()`.
4. Report benchmarks: NEON measured locally, AVX2 on a CI x86_64 runner.
5. Output must stay byte-identical to `to()` (differential tests in `tests/simd_test.cpp`).

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/detail/simd_float.hpp:122-200` — `format_fixed`, with the scalar digit loop at line 169.
- `c++/text/static_format/include/eaux/text/static_format/detail/simd_float.hpp:110-120` — `ascii8`.
- `c++/text/static_format/bench/bench.cpp` — SIMD benchmark cases.
- `c++/text/static_format/tests/simd_test.cpp` — differential tests.

## Grill Log

### 2026-12-21

- Measured first (Apple M4 Max, NEON; AVX2 not measured): the scalar digit stage is about 4.8 of 6.2 ns per value in `format_fixed<10,4>` (78%), and 68-84% of the SIMD benchmarks in `bench/bench.cpp`. The `z0 != 0` ternary compiles to a real branch.
- Q: What result justifies merging a vector digit stage? — A: First skip converting the high 8 digits at compile time when `Width <= 9`, and measure. Then prototype the NEON digit stage. Merge the NEON stage only if it makes the column-table benchmark at least 1.3x faster than the result of the first step; otherwise keep just the first change and record the numbers here.
- Q: Should this issue include an AVX2 digit stage, or only NEON? — A: Include it. AVX2 can be measured through CI; less accurate than local hardware, but good enough.
- (Raised by the user) The 1.3x merge bar above is dropped. The choice between the vector and the scalar digit stage is a policy that the caller selects, so that they can benchmark on their own hardware.
- Q: Which policy is the default, and is the template-argument shape right? — A: `scalar_digits` is the default.

## Results

Apple M4 Max (NEON), macOS 15, Apple clang 17.0, CMake Release, Google Benchmark 1.10.0,
unpinned (macOS has no CPU affinity), median ns of 10 repetitions. Each run had some background
load (1-minute load average 2 to 4), so differences of a few percent are noise.

### Step 1: skip the high 8 digits when `Width <= 9` (commit `1301f24`)

| benchmark | field | before | step 1 |
|---|---|---:|---:|
| `float_simd_pfmt` | `%8.3f` | 6.29 | 4.28 |
| `row4_simd_pfmt` | `%8.3f` x4 | 24.3 | 15.9 |
| `row128_simd_pfmt` | `%9.3f` x128 | 756 | 521 |
| `row_simd_pfmt` | `%10.4f` x28, unaffected | 164 | 172 |
| `table1024x3_table` | `{:10.3f}` x3, unaffected | 19262 | 19847 |
| `table1024x3_simd_rows` | `{:10.3f}` x3, unaffected | 28023 | 28044 |

### Step 2: the vector digit stage (NEON)

Same machine and settings, with random interleaving. `scalar_digits` is the code of step 1.

| benchmark (`scalar_digits` name) | field | `scalar_digits` | `vector_digits` |
|---|---|---:|---:|
| `float_simd_pfmt` | `%8.3f` | 4.33 | 5.01 |
| `row4_simd_pfmt` | `%8.3f` x4 | 15.9 | 12.4 |
| `row4_wide_simd_pfmt` | every field overflows | 75.5 | 75.7 |
| `row_simd_pfmt` | `%10.4f` x28 | 173 | 124 |
| `row_ascii_simd_pfmt` | `%10.4f` x28 | 171 | 122 |
| `row128_simd_pfmt` | `%9.3f` x128 | 524 | 435 |
| `table1024x3_table` | `{:10.3f}` x3 | 19845 | 14831 |
| `table1024x3_simd_rows` | `{:10.3f}` x3 | 27988 | 15666 |

`vector_digits` is slower on a lone field, because it converts both lanes to use one of them.

### AVX2

CI run 51482586890 on a GitHub `ubuntu-24.04` runner (AMD EPYC 9V74), g++-14, median ns of 10
repetitions. The baseline (`1301f24`) ran in the same job.

| benchmark (`scalar_digits` name) | field | baseline | `scalar_digits` | `vector_digits` |
|---|---|---:|---:|---:|
| `float_simd_pfmt` | `%8.3f` | 39.6 | 41.3 | 31.3 |
| `row4_simd_pfmt` | `%8.3f` x4 | 65.8 | 67.1 | 24.2 |
| `row4_wide_simd_pfmt` | every field overflows | 104 | 108 | 108 |
| `row_simd_pfmt` | `%10.4f` x28 | 449 | 466 | 237 |
| `row_ascii_simd_pfmt` | `%10.4f` x28 | 439 | 457 | 219 |
| `row128_simd_pfmt` | `%9.3f` x128 | 2063 | 2148 | 796 |
| `table1024x3_table` | `{:10.3f}` x3 | 54034 | 56513 | 22535 |
| `table1024x3_simd_rows` | `{:10.3f}` x3 | 80895 | 84983 | 48172 |

`scalar_digits` measured 2 to 5% above the baseline. Each benchmark's variation within the run is
1 to 4%, and the two binaries run one after the other, so this run does not show whether that
difference is real.
