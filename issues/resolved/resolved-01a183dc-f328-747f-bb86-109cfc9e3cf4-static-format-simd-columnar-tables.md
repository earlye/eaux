# static_format: format columnar data (one container per column) as a table, with SIMD

## Context

This follows up the row-formatting investigation (`9e0ab57cf558`, now resolved). Early's use case
is data stored as a struct of containers, one container per column (structure of arrays):

```cpp
struct s { std::vector<double> a, b, c; };   // row i is a[i], b[i], c[i]
```

The goal is to format it as a header, one line per row, then a footer, in a single call, using
SIMD. "Containers" here means any container that meets the contiguity rule below. Typical use is
printing things like matrices, but the columns may be different lengths.

Columns suit SIMD better than single rows. Every value in a column has the same spec and type, so
a batch of consecutive rows from one column is a contiguous vector load, and every lane does the
same work.

## Design (settled in the grill)

- **No change to the format-string grammar.** The row format is an ordinary one-row format
  (`"{:8.3f} {:8.3f} {:8.3f}"_bfmt` or `_pfmt`), exactly what `simd_to` already accepts. The
  header and footer formats are ordinary formats with their own scalar arguments. The brace
  syntax idea `{[}...{]}` and spec keys for tables are dropped. Rejected: new spec keys for the
  rounding mode, overflow policy and row count, because Early wants the spec to stay standard.
- **Reusable table formatter.** The formats are compile-time constants, so they are built once:

  ```cpp
  auto const fmt = table().header("..."_bfmt).rows("..."_bfmt).footer("..."_bfmt);
  for (auto const& t : tables)
    fmt.header_data(...).row_data(t.a, t.b, t.c).footer_data(...).to(out);
  ```

  - `fmt` holds only formats (no data, so nothing can dangle).
  - `header_data`, `row_data` and `footer_data` bind data and return a short-lived object that
    holds references. It is meant to be used in one expression.
  - `header` and `footer` are optional. `rows` is required. If the header or footer format takes
    arguments, its data call is required.
  - Argument count and type checks against each format happen at compile time (`static_assert`).
  - The same chain can be written in one expression with the data given inline.
- **Columns are bound explicitly** as arguments to `row_data`. No reflection.
- **Columns must be contiguous, checked at compile time.** A column must satisfy
  `std::ranges::contiguous_range` (plus `sized_range` when no limit is given). Anything else
  fails with a `static_assert`, with no scalar or gather fallback. Accepted: `std::vector`,
  `std::array`, `std::span`, C arrays. Rejected: `std::list`, `std::deque`, `std::vector<bool>`.
- **Fixed-width row format.** Every field of the row format must have a known fixed width, so
  every row has the same length and cell `k` of row `i` is written at
  `i * row_length + offset_k`. A row format with a non-fixed-width field is a `static_assert`.
- **Rounding.** The table path always rounds like `to_chars`, with no spec key. The existing
  `format_fixed` already breaks ties with an FMA error term (exact below 1e15 scaled), and the
  rounding is branchless.
- **Overflow.** A value that does not fit its column fills the whole cell with an overflow
  sentinel, default `_` (for example `________`). The row length stays fixed and the output is
  defined. NaN and infinity are not overflow: they print as `nan`, `inf`, `-inf` (as the scalar
  path does); only a column narrower than that text gets the sentinel.
- **Row count and ragged columns.** The row count is the length of the longest column, optionally
  capped by `.limit(n)` (required when a column is not a `sized_range`). Columns may end at
  different rows. A cell with no data is filled across the whole field with a missing sentinel,
  default `-`. Reads never go past the end of a column.
- **Sentinels and result.** The overflow and missing fills are set with named setters on the bound
  object, `.overflow_fill('_')` and `.missing_fill('-')`, both optional. `.to(out)` returns the
  count of overflowed cells (0 means clean). Missing cells are not counted.
- **SIMD.** Rows where every column has data use the vector path (`format_fixed`). Tail rows where
  some column has ended may start on a scalar path. Output must match `to()` byte for byte, apart
  from the sentinels, which have no `to()` equivalent.

## Out of scope

- A vector digit stage: after rounding, the digit stage of `format_fixed` is scalar. Tracked in
  `issues/issue-01a285bb-5007-72aa-ac53-d417791bc604-static-format-vector-digit-stage.md`.
- Allow `std::vector<bool>` as a column so bitfields can be formatted in tables.
  - It isn't a `contiguous_range`, so the contiguous-only rule rejects it. It would need its own
    exception.
  - The standard gives no access to its packed words (no `data()`). A word-at-a-time path would
    need library-specific access, or go through its iterators, which costs speed.
  - Turning packed bits into one byte per row is a well-known SIMD step (for example, AVX-512
    mask-to-byte moves). `std::bitset` would raise the same questions.
- A configurable fill for tail rows beyond the two sentinels, and masked vector loads for the
  ragged tail.

## Relevant files

- `c++/text/static_format/README.md`, sections "Brace syntax" and "printf syntax": the current
  spec grammars (unchanged by this work; document the new table API here).
- `c++/text/static_format/include/eaux/text/static_format/static_format.hpp`: `compiled_format`,
  `simd_to`, `make_simd_plan`, `simd_spec`, `render_simd`.
- `c++/text/static_format/include/eaux/text/static_format/detail/simd_float.hpp`: `format_fixed`,
  `supports`.
- `c++/text/static_format/tests/simd_test.cpp`: differential tests of `simd_to` against `to`.
- `c++/text/static_format/tests/fail/*.cpp`: compile-fail tests (`// expect: <message>` first line).
- `c++/text/static_format/bench/bench.cpp`: benchmarks.
- Build and test from `c++/`: `make test` (gcc and clang), or `make test-clang` / `make test-gcc`.

## Blocked by

Nothing. The SIMD row formatting it builds on (`9e0ab57cf558`) is resolved.

## Grill Log

### 2026-12-17

- Q: Should tables always round like `to_chars`, with no rounding key? — A: Yes. The existing
  `format_fixed` already breaks ties with an FMA error term, and the rounding is branchless, so
  there is no cost to being exact. No spec key is needed. Values that the fast path can't take
  (NaN, inf, too wide, scaled value at or above 1e15) go to the fallback.
- Q: What happens when a value doesn't fit its column? — A: Early's choice: the cell is filled
  with a sentinel character (e.g. `_`) across the whole field. This replaces both candidate
  policies in the issue (error with undefined contents, and truncation).
- Q: How does the caller learn about overflow, and where is the sentinel set? — A: The call
  returns the count of overflowed cells. The sentinel is a call-site parameter, default `_`.
  Early's principle: keep the format spec standard.
- Q: What is the shape of the table call? — A: No grammar change. A builder where each section
  carries its own arguments, so scalar and column arguments never need to be told apart. Early
  then asked for the reusable form (formats built once, data bound per call), which was adopted
  as the primary shape.
- Q: What is the row count, and what happens when columns have different lengths? — A: The data
  is structure-of-arrays, so columns may legitimately end at different rows. The row count is the
  longest column, with an optional `.limit(n)`. Missing cells are filled with a second sentinel,
  default `-`.
- Q: How are the two sentinels passed? — A: Named setters, `.overflow_fill()` and
  `.missing_fill()`, not positional arguments.
- Side finding: the digit stage after rounding is scalar. Tracked separately in
  `issues/issue-01a285bb-5007-72aa-ac53-d417791bc604-static-format-vector-digit-stage.md`.
