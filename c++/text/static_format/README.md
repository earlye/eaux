# eaux::text::static_format

Formatting with the format string parsed by the compiler. Two literal suffixes, one per syntax, each also with a `_noinline` form:

- `"0x%02X"_pfmt` takes printf syntax, plus boost's `%N%`.
- `"{:#04x}"_bfmt` takes `std::format`'s replacement-field syntax.

The `_noinline` forms, `_pfmt_noinline` and `_bfmt_noinline`, take the same syntax and produce the
same output, but `operator()`, `str` and `to` are kept out of line by default (see
[Inlining policy](#inlining-policy)).

The string becomes a template argument, is parsed at compile time into an array of segments,
and every call expands that array over the arguments. Nothing is parsed at run time, a bad
format string or a mismatched argument fails the build, and neither long strings nor dozens of
arguments approach template-depth limits. Header-only, C++23, CMake target
`eaux::text::static_format` (which links `eaux::text::ascii` and `eaux::text::unicode`).

```cpp
#include <eaux/text/static_format/static_format.hpp>

using namespace eaux::text::static_format::literals;

std::string s = "0x%02X"_pfmt(255);                         // "0xFF"
std::string t = "{:>8.3f}|{:<6}|"_bfmt(3.14159, "σ");  // "   3.142|σ     |"

char buffer[64];
char* end = "%d-%02d-%02d"_pfmt.to(buffer, 2026, 10, 26);   // any output iterator
auto [out, size] = "%-12s"_pfmt.to_n(buffer, 8, label);     // size: the untruncated length
```

## printf syntax

`%[N$][flags][width][.precision][length][{spec}]conversion`, `%%`, and `%N%`.

| Conversion | Accepts |
|---|---|
| `d i` | integral types except `bool`, `char`, `wchar_t`, `char8_t`, `char16_t`, `char32_t` |
| `u o x X` | any integral type; negative values are reinterpreted as unsigned, as in C |
| `f F e E g G a A` | floating point |
| `c` | character types, including `signed char` and `unsigned char` (an `int` needs a cast) |
| `s` | `char const*`, `char` arrays, `std::string`, `std::string_view`, `eaux::text::ascii_string_view` |
| `p` | pointers |
| `v` | anything with a `std::formatter`, else anything with `operator<<` |
| `V` | types with an `eaux::text::static_format::formatter` (below) |

- Flags `- + # space 0` mean what they mean in C. `^` centers, `=` pads between the sign or
  base prefix and the digits, and `>` right-aligns explicitly.
- Length modifiers (`hh h l ll z j t L`) are accepted and ignored, so `sprintf` strings paste in.
- `%N$` and `%N%` select arguments by position (from 1) and may repeat; a string cannot mix them
  with sequential conversions. `%N%` formats like `{N-1}` would.
- Every argument passed must be used at least once, in both syntaxes; an unused argument, or a
  reference past the last one, is a compile error. This differs from `std::format`, which
  allows extra arguments (see ADR 0002).
- `%v` and `%V` take width, precision and the alignment flags `- ^ >` only.
- A braced spec before the conversion carries extra keys. The only built-in key is `ascii`:
  `%{ascii}s` requires an `ascii_string_view` argument. For `%V` the braces hold the user
  formatter's spec, e.g. `%-12{.3;kN}V`.
- `%c` writes a `char16_t`, `char32_t` or `wchar_t` as UTF-8; a surrogate or a value above
  U+10FFFF becomes U+FFFD.
- `%C`, `%S`, `%n` and `*` widths are compile errors.

## Brace syntax

`{[arg-id][:[[fill]align][sign][#][0][width][.precision][type]]}` with `{{` and `}}`, following
`std::format`'s rules for the built-in types.
Not supported yet: nested `{}` for dynamic width or precision, the `L` option and the `?` type.
Chrono and range specs (`{:%Y-%m-%d}`, `{::x}`) work wherever the standard library formats
those types, because such fields go to `std::formatter` (below). One deliberate difference from
`std::format`: `{:c}` on an integer writes that code point as UTF-8 (`{:c}` of `0x4E2D` is
`中`), and a value that is not a Unicode scalar value becomes U+FFFD instead of throwing.

A field on any other type uses, in order: `eaux::text::static_format::formatter<T>`, then
`std::formatter<T>` (its spec checked at compile time), then `operator<<` if the spec is empty.

## User types

```cpp
template <> struct eaux::text::static_format::formatter<force> {
  struct spec { int decimals; bool kilo; };                  // a structural type
  static constexpr spec parse(std::string_view text);        // throw to reject: fails the build
  template <class Out> static Out format(spec const&, Out out, force const&);
};

"%-12{.3;kN}V"_pfmt(f);   // parse(".3;kN") runs at compile time
"{:.3;kN}"_bfmt(f);
```

## Text

Text is UTF-8 everywhere and the unit is the extended grapheme cluster: width counts display
columns (East Asian wide characters count 2), string precision is a column budget that never
splits a cluster, and `to_n` stops at the last whole cluster that fits. This departs from C's
byte counting on purpose, so columns stay aligned when a label is `µs` or `σ_max`. Runtime
strings are scanned for non-ASCII bytes a word at a time and take a length-equals-width fast
path when there are none; `ascii_string_view` skips even that scan. Malformed UTF-8 passes
through. Integers go through `std::to_chars`; floats through vendored Dragonbox and a port of
fmt's fixed-precision digits (ADR 0003), which write exactly what `std::to_chars` writes, so
output is always "C"-locale and needs no dependency. MSVC builds need
`/utf-8`, which the CMake target adds. See `docs/adr/`.

## SIMD

`fmt.simd_to(out, args...)` writes what `to()` writes, byte for byte, and formats adjacent `%f`
fields with a fixed width in vector registers (NEON on arm64, AVX2 with FMA on x86-64; the library
never adds those flags to your build). It is opt-in: measure it on your values and hardware.

Rounding always runs in vector lanes. You choose how the digits are then converted:

```cpp
namespace simd = eaux::text::static_format::simd;

fmt.simd_to<simd::scalar_digits>(out, x, y);  // one value at a time; the default
fmt.simd_to<simd::vector_digits>(out, x, y);  // in NEON or AVX2 registers

table_fmt.row_data(a, b).to<simd::vector_digits>(out);     // tables take the same choice
table_fmt.row_data(a, b).write<simd::vector_digits>(out);
```

On an Apple M4 Max, `vector_digits` is faster on rows of several fields and slower on a lone
field (`%8.3f`: 5.0 ns against 4.3). Without NEON or AVX2, or with a non-contiguous `out`,
`simd_to` writes what `to()` writes, under either digit policy.

## Tables

`#include <eaux/text/static_format/table.hpp>` formats data stored as one container per column
(structure of arrays) as a header, a line per row and a footer, in one call. The formats are
compile-time constants, so they are built once; the data is bound on each call.

```cpp
#include <eaux/text/static_format/table.hpp>

using namespace eaux::text::static_format;       // table()
using namespace eaux::text::static_format::literals;

struct s { std::vector<double> a, b, c; };       // row i is a[i], b[i], c[i]

auto const fmt = table()
    .header("{:>8} {:>8} {:>8}\n"_bfmt)
    .rows("{:8.3f} {:8.3f} {:8.3f}\n"_bfmt)
    .footer("{} rows\n"_bfmt);

for (auto const& t : tables) {
  std::size_t const overflowed =
      fmt.header_data("a", "b", "c").row_data(t.a, t.b, t.c).footer_data(t.a.size()).to(buffer);
}
```

- `fmt` holds only formats. `header_data`, `row_data` and `footer_data` return a short-lived object
  that holds references to the data, meant for one expression. They can be called in any order.
  `header` and `footer` are optional, and `rows` is required. A header or footer format with
  arguments needs its data call.
- The row format is an ordinary one-row format in either syntax. It includes its own line ending.
  Columns are the arguments of `row_data`, one per argument of the row format (a field may repeat
  a column with `{0}` or `%1$f`).
- Every field of the row format must be a `%f` field (`f` or `F`, `float` or `double` column) with a
  width and a one-byte fill, so every row has the same length. Integer and string fields are not
  supported. A field that meets the `simd_spec` conditions (no `0` or `#` flag, no `+` or space,
  no left alignment, precision from 1 to 12, and a width of at least precision + 2) rounds in
  vector lanes with the same code as `simd_to`; every other field goes through the scalar
  formatter. The output matches `to()` byte for byte.
- A column must be a `std::ranges::contiguous_range` (`std::vector`, `std::array`, `std::span`, a
  C array), and a `std::ranges::sized_range` unless `.limit(n)` is given (an unsized column is then
  read up to `n` elements). `std::list`, `std::deque` and `std::vector<bool>` are rejected with a
  `static_assert`, as are a missing `rows`, a column count that differs from the row format's
  arguments, and a row field that is not a fixed-width `%f`.
- The row count is the length of the longest column, capped by `.limit(n)`. A cell below the end of
  its column is filled across the whole field with the missing fill, `'-'` by default
  (`.missing_fill(c)`). Nothing is read past the end of a column. Missing cells are not counted.
- A value whose text is wider than the field fills the whole field with the overflow fill, `'_'`
  by default (`.overflow_fill(c)`), so rows keep their length. NaN and infinity print as `nan`,
  `inf`, `-inf` and `-nan` unless the field is narrower than that text, which is an overflow.
- `.to(out)` returns the number of overflowed cells (0 means clean). `.write(out)` also returns the
  end: `{out, overflowed}`. With a contiguous `out`, the buffer must hold the header, `row_count()` times
  the row length in bytes, and the footer. Other output iterators work too.

## Inlining policy

By default, the code that formats each field is forced inline. Under Apple clang 17.0 on arm64, that
is fastest for loops of float fields and for short lines. It also makes each additional call site of
a format add more code (see [Inlining presets](#inlining-presets)). A call can choose another policy
as a template argument; the output is identical under every policy.

A format string can also choose its own default. A format written with `_bfmt_noinline` or
`_pfmt_noinline` uses `all_outline` for `operator()`, `str` and `to` when the call names no
policy, and a call can still override it with `str<P>` or `to<P>`. `_bfmt` and `_pfmt` default to
`all_inline`. There are no suffixes for the other policies; choose those on each call.

```cpp
namespace inlining = eaux::text::static_format::inlining;

"{:8.3f}"_bfmt.to<inlining::all_outline>(buffer, x);
std::string s = "{:8.3f}"_bfmt.str<inlining::compiler_decides>(x);
"{:8.3f}"_bfmt.to<inlining::policy{.outline_float_field = true}>(buffer, x);

"{:8.3f}"_bfmt_noinline.to(buffer, x);                        // all_outline
"{:8.3f}"_bfmt_noinline.to<inlining::all_inline>(buffer, x);  // overridden by the call
```

A policy has four flags, an inline and an outline flag for each of two sites: `render` (the body
of `to`, the renderer and its segment loop) and `float_field` (the glue around the float conversion). A site with
neither flag is left to the compiler; both flags on one site fails the build. Presets: `all_inline`,
`all_outline` and `compiler_decides`.

`to_n`, `simd_to` and `table()` take no inlining policy. They always use
`all_inline`, even for a `_noinline` format. The template argument of `simd_to`, and of a table's
`to` and `write`, chooses the digit stage instead.

## Benchmarks

`make bench` (from `c++/`) builds `bench/` optimized with each compiler and runs it. CI
builds it, and runs only the SIMD and table cases, on x86-64 with AVX2, reporting them in the job
summary. Each case writes into a preallocated buffer; the `string_` cases return
`std::string`. The `row` cases format a 30-argument table row (two `%-12s` labels and 28
`%10.4f`), and `row_ascii` passes the labels as `ascii_string_view`. The shortest `{}`, `%g` and
`%e` cases and the float batch take 17-digit values from 1e-9 to 1e9; the batch writes 16 lines
of `"%.6e %g %10.4f\n"` (48 float fields) per call. printf has no shortest form, so `_pfmt` and
snprintf have no shortest case. The table cases format 1024 rows of three `{:10.3f}` columns:
`table1024x3_table` uses `table()` and `table1024x3_simd_rows` calls `simd_to` once per row.
The `_simd_` cases use `simd::scalar_digits`, and the `_vector` cases `simd::vector_digits`.

`bench/bench.jsonl` is the benchmark history: one JSON object per commit, compiler and case,
with the host, the compiler, whether the run was pinned, and each contender's median ns.
`make bench-record` (or `python3 bench/record.py` where make is missing) benchmarks the
committed tree with every compiler it finds and appends to it; it refuses while tracked files
have changes, so every row is tied to the exact commit measured.

Median ns per call on an AMD Ryzen 9 3900X, Linux 7.0, CMake Release (`-O3`), libstdc++ 15,
fmt 12.2.0, Google Benchmark 1.10.0, pinned to one core, 5 repetitions. These are the rows that
`make bench-record` appended to `bench/bench.jsonl` for commit
`a5d8a13e3029` (the float conversion of ADR 0003, renderer forced inline):

| case | snprintf | std::format_to | fmt FMT_COMPILE | `_pfmt` | `_bfmt` |
|---|---:|---:|---:|---:|---:|
| `0x%02X`, g++ 15.2 | 46.0 | 69.0 | 9.4 | 6.3 | **6.3** |
| `0x%02X`, clang 21.1 | 47.7 | 56.3 | 12.4 | **6.0** | 6.1 |
| `%8.3f`, g++ | 198 | 115 | 39.0 | **19.7** | 19.9 |
| `%8.3f`, clang | 200 | 122 | 42.6 | 21.6 | **21.6** |
| shortest `{}`, g++ | | 82.7 | **21.6** | | 29.8 |
| shortest `{}`, clang | | 71.9 | **25.6** | | 29.2 |
| `%g`, g++ | 182 | 114 | 32.8 | **18.8** | 18.9 |
| `%g`, clang | 184 | 122 | 34.6 | 23.4 | **22.9** |
| `%e`, g++ | 180 | 99.8 | 29.4 | **19.0** | 19.0 |
| `%e`, clang | 182 | 112 | 37.8 | **19.2** | 19.2 |
| float batch (48 fields), g++ | 9322 | 5737 | 1718 | **1008** | 1019 |
| float batch (48 fields), clang | 9336 | 5739 | 1792 | **912** | 914 |
| short mixed line, g++ | 307 | 263 | 56.7 | **47.7** | 49.2 |
| short mixed line, clang | 303 | 231 | 65.2 | 38.4 | **38.1** |
| 30-argument row, g++ | 5708 | 3890 | 1933 | **688** | 711 |
| 30-argument row, clang | 5697 | 4191 | 2274 | **677** | 692 |
| row, `ascii_string_view` labels, g++ | | | | 656 | 655 |
| row, `ascii_string_view` labels, clang | | | | 669 | 657 |

| returning `std::string` | std::format | fmt FMT_COMPILE | `_pfmt` | `_bfmt` |
|---|---:|---:|---:|---:|
| `0x%02X`, g++ | 75.8 | 18.5 | **15.0** | 15.2 |
| `0x%02X`, clang | 66.7 | **19.5** | 19.8 | 19.7 |
| short mixed line, g++ | 286 | 166 | **87.8** | 90.6 |
| short mixed line, clang | 253 | 178 | 71.2 | **69.6** |
| 30-argument row, g++ | 3924 | 2468 | **843** | 885 |
| 30-argument row, clang | 4244 | 2952 | **867** | 971 |

Where it loses to `FMT_COMPILE`:

- Shortest `{}` on a double: 38% slower under g++, 14% under clang. Both run Dragonbox; the
  rest is static_format's layout, which reproduces `std::to_chars`' choice between fixed and
  scientific.
- A tiny result returned as `std::string` (`0x%02X`) is level under clang (1-2%); under g++ it
  is ahead.

It is ahead in every other case: integers into a buffer, every precision float field, the float
batch, and the 30-argument row and the mixed line both ways. The `ascii_string_view` row is 1-8%
faster than the plain one, within run-to-run noise for this row: scanning two 12-byte labels
for non-ASCII bytes costs almost nothing.

Profiling `%8.3f` on `std::to_chars` put about 80% of the time in libstdc++'s Ryu-printf
conversion (~580 instructions, more than fmt's whole field under g++). ADR 0003 records the
replacement and the alternatives measured. The vendored conversion halves the cost of every
precision float field (`%8.3f` 48 to 20 ns, about 320 instructions where libstdc++ took 660)
and puts static_format ahead of `FMT_COMPILE` there.

The same on an Apple M4 Pro, macOS 15 (Darwin 24.6), CMake Release, Apple clang 17.0 with its
libc++ 20.1 and Homebrew clang 22.1 with libc++ 22.1, same fmt and Google Benchmark. macOS
cannot pin a process to a core, so these runs are unpinned. Commit
`3a0f66acca09cfb9a80e395530469ca16917ced5`, with the vendored float conversion:

| case | snprintf | std::format_to | fmt FMT_COMPILE | `_pfmt` | `_bfmt` |
|---|---:|---:|---:|---:|---:|
| `0x%02X`, Apple clang 17.0 | 26.3 | 24.8 | 6.4 | 5.6 | **5.5** |
| `0x%02X`, clang 22.1 | 27.1 | 33.8 | **6.5** | 10.0 | 10.2 |
| `%8.3f`, Apple clang | 79.6 | 47.0 | 21.6 | 16.5 | **16.3** |
| `%8.3f`, clang | 82.2 | 48.0 | 21.1 | 11.4 | **11.2** |
| shortest `{}`, Apple clang | | 44.3 | **12.3** | | 26.3 |
| shortest `{}`, clang | | 48.1 | **12.2** | | 27.3 |
| `%g`, Apple clang | 70.1 | 56.6 | **16.9** | 17.8 | 17.4 |
| `%g`, clang | 71.7 | 59.3 | **17.0** | 17.6 | 17.9 |
| `%e`, Apple clang | 91.3 | 41.1 | 15.9 | **10.3** | 10.4 |
| `%e`, clang | 92.4 | 41.1 | 16.4 | 9.7 | **9.4** |
| float batch (48 fields), Apple clang | 3630 | 2427 | 899 | 565 | **564** |
| float batch (48 fields), clang | 3747 | 2482 | 883 | **581** | 589 |
| short mixed line, Apple clang | 148 | 105 | 31.4 | 26.2 | **26.1** |
| short mixed line, clang | 148 | 107 | 31.1 | 20.9 | **20.7** |
| 30-argument row, Apple clang | 2115 | 1493 | 1193 | 503 | **490** |
| 30-argument row, clang | 2183 | 1511 | 1158 | **324** | 337 |
| row, `ascii_string_view` labels, Apple clang | | | | 496 | **494** |
| row, `ascii_string_view` labels, clang | | | | **321** | 334 |

| returning `std::string` | std::format | fmt FMT_COMPILE | `_pfmt` | `_bfmt` |
|---|---:|---:|---:|---:|
| `0x%02X`, Apple clang | 27.2 | **10.5** | 17.2 | 17.3 |
| `0x%02X`, clang | 35.7 | **9.6** | 15.6 | 13.3 |
| short mixed line, Apple clang | 122 | 85.1 | **47.2** | 47.4 |
| short mixed line, clang | 125 | 82.9 | **43.3** | 43.7 |
| 30-argument row, Apple clang | 1603 | 1722 | **565** | 571 |
| 30-argument row, clang | 1597 | 1616 | **433** | 434 |

Where it loses to `FMT_COMPILE`:

- Shortest `{}` on a double: about 2.1x under Apple clang and 2.2x under clang 22.1, a much
  wider gap than on Linux.
- `%g`: 3-4% slower under both compilers.
- The tiny `0x%02X`: about 55% (3.5 ns) slower into a buffer under clang 22.1, and 39-64%
  (4-7 ns) slower returned as `std::string` under both.

It is ahead in every other case. The vendored conversion puts `%8.3f` 25% (Apple clang) and 47%
(clang 22.1) ahead of `FMT_COMPILE`, where it was level before, and `%e` 35-43% ahead. The float
batch is 34-37% faster, the 30-argument row 59% (Apple clang) and 72% (clang 22.1) faster into a
buffer, and returned as `std::string` the row takes a quarter to a third of `FMT_COMPILE`'s time and
the mixed line a little over half.

### Inlining presets

Under the default policy, `all_inline`, the code of `to`, `render`, `emit_all` and `write_float` is
forced inline (`EAUX_STATIC_FORMAT_ALWAYS_INLINE`); the float conversion itself is not.

Median ns per call on an Apple M4 Max, macOS 15.7 (Darwin 24.6), CMake Release (`-O3`), Apple clang
17.0 with its libc++, Google Benchmark 1.10.0, on battery power, unpinned. The code is commit
`f7b2989` plus the preset switch in `bench/bench.cpp` and `bench/CMakeLists.txt`. Each preset was
built once, and the three binaries then ran in turn, five rounds of 5 repetitions each. A cell is
the median of the five rounds' medians, written `_pfmt` / `_bfmt` (shortest `{}` has `_bfmt` only). The five rounds of a
cell lie within 11% of each other. A `*` means that all five rounds were faster, or all five
slower, than every round of `all_inline`. Treat an unmarked difference as noise.

| case | `all_inline` (default) | `compiler_decides` | `all_outline` |
|---|---:|---:|---:|
| `0x%02X` | 5.4 / 5.4 | 5.6 / 5.5 | 8.9\* / 8.9\* |
| `%8.3f` | 16.8 / 16.8 | 16.5 / 16.3 | 18.1\* / 17.5 |
| shortest `{}` | 27.3 | 27.0 | 27.5 |
| `%g` | 18.0 / 18.0 | 17.8 / 17.7 | 21.0\* / 20.7\* |
| `%e` | 10.8 / 10.7 | 10.2\* / 10.3\* | 12.7\* / 12.9\* |
| float batch (48 fields) | 574 / 575 | 741\* / 761\* | 796\* / 802\* |
| short mixed line | 26.4 / 26.4 | 27.9\* / 27.8\* | 30.3\* / 30.2\* |
| 30-argument row | 520 / 508 | 528 / 519 | 516 / 518 |
| row, `ascii_string_view` labels | 511 / 505 | 510 / 513 | 503 / 507 |
| `0x%02X`, `std::string` | 17.2 / 17.3 | 17.9 / 18.0 | 17.5 / 17.6 |
| short mixed line, `std::string` | 47.1 / 47.3 | 48.6\* / 49.1\* | 50.2\* / 49.9\* |
| 30-argument row, `std::string` | 574 / 577 | 603 / 610\* | 603 / 588 |

`all_inline` here is the default policy measured again in the same session. Its numbers are within
5% of the Apple clang rows of the M4 Pro tables above, which come from a different machine and commit.

To reproduce, run this from `c++/`. It builds one directory per preset, then runs the three binaries
in turn for five rounds:

```sh
for p in all_inline compiler_decides all_outline; do
  cmake -S . -B build/bench-$p -DCMAKE_BUILD_TYPE=Release -DEAUX_BUILD_TESTS=OFF \
    -DEAUX_BUILD_BENCH=ON -DEAUX_STATIC_FORMAT_BENCH_INLINING=$p
  cmake --build build/bench-$p --parallel
done
for round in 1 2 3 4 5; do
  for p in all_inline compiler_decides all_outline; do
    build/bench-$p/text/static_format/bench/eaux_text_static_format_bench \
      '--benchmark_filter=^(hex|float|shortest|general|scientific|float_batch|mixed|row|row_ascii|string_hex|string_mixed|string_row)_(pfmt|bfmt)$' \
      --benchmark_repetitions=5 --benchmark_report_aggregates_only=true --benchmark_min_time=0.3s \
      --benchmark_out=build/bench-$p/round-$round.json --benchmark_out_format=json
  done
done
```

The numbers in the table come from a run that also changed which preset went first in each round.

How the other presets compare with the default, `all_inline`:

- The float batch differs the most. It takes 29-32% longer under `compiler_decides` and 39-40%
  longer under `all_outline`.
- The short mixed line takes about 6% longer under `compiler_decides` and 15% longer under
  `all_outline`.
- On `%e`, `compiler_decides` is 4-6% faster, and `all_outline` is 18-21% slower.
- Under `all_outline`, `0x%02X` into a buffer takes 3.5 ns (65%) longer, and `%g` 15-17% longer.
  `%8.3f` with `_pfmt` takes 8% longer.
- The 30-argument row into a buffer shows no difference beyond noise.
- No other preset returned a `std::string` faster than the default under this compiler. They were
  level or up to 7% slower.

The cost of the default is code size when one format is used in many places. The table gives the
`__text` bytes of an object file in which 1, 2, 8 or 32 functions each call the short mixed line with
`_pfmt.to` (Apple clang 17.0, arm64):

| call sites | `all_inline` | `compiler_decides` | `all_outline` |
|---:|---:|---:|---:|
| 1 | 4892 | 5064 | 5148 |
| 2 | 5304 | 5160 | 5232 |
| 8 | 7788 | 5748 | 5748 |
| 32 | 17724 | 8100 | 7812 |

Each additional call site adds about 410 bytes under `all_inline` and about 90-100 under the other
two. The benchmark binary calls most formats from one place only, so there the default gives the
smallest code: its `__text` is 2.3 KB smaller than under `compiler_decides` and 5.1 KB smaller
than under `all_outline`.

To reproduce the table, save this as `sites.cpp` in `c++/`:

```cpp
#include <eaux/text/static_format/static_format.hpp>
#include <string_view>
#include <utility>

using namespace eaux::text::static_format::literals;
constexpr auto policy = eaux::text::static_format::inlining::PRESET;

template <int Site>
[[gnu::noinline]] char* call(char* out, std::string_view s, int a, int b, double x) {
  return "%s: %d of %d done (%5.1f%%)"_pfmt.to<policy>(out, s, a + Site, b, x);
}

using fn = char* (*)(char*, std::string_view, int, int, double);
template <int... I>
void fill(fn* table, std::integer_sequence<int, I...>) {
  ((table[I] = &call<I>), ...);
}
void sites(fn* table) { fill(table, std::make_integer_sequence<int, SITES>{}); }
```

Then run this from `c++/`. It prints the `__text` size of each object file:

```sh
for n in 1 2 8 32; do
  for p in all_inline compiler_decides all_outline; do
    clang++ -std=c++23 -O3 -DNDEBUG -DPRESET=$p -DSITES=$n -Itext/static_format/include \
      -Itext/ascii/include -Itext/unicode/include -c sites.cpp -o sites.o
    echo "$n $p $(size -m sites.o | grep __text)"
  done
done
```

These presets have not been measured under g++, other clang versions or x86-64. A comparison on
Linux (x86-64, g++ 15.2 and clang 21.1) predates the presets and has not been re-run. It compared
forced inlining with leaving these functions to the compiler:

- With forced inlining, the float batch was 28% faster under clang and 17-21% faster under g++.
  Single fields stayed within 3%.
- Some `std::string` results were slower. Under g++, the mixed line was about 25% slower with
  `_bfmt` and 6% slower with `_pfmt`. Under clang, the `std::string` 30-argument row with `_bfmt`
  was about 10% slower.

Measure your own case before you rely on either set of results.
