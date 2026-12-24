# eaux-static-format

A prototype, not for publishing. It answers one question: is a Rust formatter that calls its
converters directly enough faster than `format!` to be worth building?

`format!` already parses the format string and rejects type mismatches at compile time. It
formats each field through a function pointer. This crate parses the same syntax at compile
time and calls its own integer and float converters for each field.

```rust
use eaux_static_format::{sformat, swrite};

let s = sformat!("{name:<8}{:10.4}|{:04x}", 3.14159, 255);   // like format!
swrite!(&mut buffer, "{id} {score:.3}");                     // like write!, into a String
```

## Scope

- Values: all integer types, `f32`, `f64`, `str`, `String`, `Box<str>`, `Cow<str>`, and
  shared references to them.
- Specs: `{}`, fill and alignment, `0`, width, `.precision` (floats and strings), `x`
  (integers). Width and precision count `char`s.
- Arguments: `{}`, `{0}`, named arguments and captured variables.

The output is byte for byte that of `format!`. Everything else fails to compile: `?`, `#`, `+`,
`-`, `X`, `e`, `o`, `b`, `p`, `w$` and `.*`, `bool`, `char`, user types, and writing into
anything but a `String`. A precision on an integer also fails, although `format!` accepts it
and ignores it. Widths and precisions above 65535 also fail to compile.

## Results

Median time per call in ns, the mean of two runs. The two runs differ by at most 5.4%.

- Machine: Apple M4 Max, 16 cores, 128 GB, macOS 15.7.9, not pinned to a core, load average
  about 2.
- Toolchain: rustc 1.89.0 (LLVM 20.1.7), `cargo bench` (release, default target CPU),
  criterion 0.5.1.

| case | `format!` | `sformat!` | speedup | `write!` | `write!` + `Direct` | `swrite!` | speedup |
|---|---:|---:|---:|---:|---:|---:|---:|
| `int` | 31.5 | 19.0 | 1.66x | 10.5 | 11.2 | 6.0 | 1.75x |
| `int_width` | 72.9 | 54.5 | 1.34x | 27.3 | 28.6 | 14.8 | 1.84x |
| `hex` | 32.0 | 26.8 | 1.20x | 11.2 | 10.7 | 7.1 | 1.59x |
| `float` | 90.7 | 61.4 | 1.48x | 38.5 | 36.3 | 28.7 | 1.34x |
| `float_prec` | 61.2 | 33.8 | 1.81x | 35.6 | 22.9 | 15.4 | 2.31x |
| `float_width_prec` | 80.8 | 53.1 | 1.52x | 55.4 | 33.6 | 22.8 | 2.43x |
| `float_prec30` | 421 | 286 | 1.47x | 406 | 273 | 267 | 1.52x |
| `float_huge` | 96.9 | 69.7 | 1.39x | 37.7 | 46.2 | 40.6 | **0.93x** |
| `float_huge_prec` | 1361 | 510 | 2.67x | 1324 | 520 | 479 | 2.77x |
| `str` | 22.4 | 17.7 | 1.27x | 6.2 | 6.0 | 3.2 | 1.92x |
| `str_width` | 49.7 | 42.4 | 1.17x | 19.5 | 19.5 | 8.9 | 2.19x |
| `mixed_line` | 120 | 65.5 | 1.83x | 91.5 | 73.0 | 30.3 | 3.02x |
| `row30` | 3240 | 922 | 3.52x | 3008 | 908 | 728 | 4.13x |
| `row30_int` | 267 | 133 | 2.01x | 231 | 256 | 101 | 2.29x |

The cases:

| case | format string | values |
|---|---|---|
| `int`, `int_width` | `{}`, `{:>20}` | `i64`, 1 to 19 digits |
| `hex` | `0x{:08x}` | `u32` |
| `float`, `float_prec`, `float_width_prec`, `float_prec30` | `{}`, `{:.3}`, `{:12.3}`, `{:.30}` | `f64` with 53 random bits, 1e-9 to 1e9 |
| `float_huge`, `float_huge_prec` | `{}`, `{:.3}` | the same times 1e60 |
| `str`, `str_width` | `{}`, `{:<12}` | ASCII labels of 4 to 11 bytes |
| `mixed_line` | `id={} name={} score={:.3} flags={:04x}\n` | one of each |
| `row30` | two `{:<12}` and 28 `{:10.4}` | the row of the C++ bench |
| `row30_int` | 30 `{}` | `u32` below 1000 |

How they are compared:

- Every contender formats the same 1024 values in turn, from a fixed seed. Inputs and
  outputs go through `black_box`. Before timing, the bench asserts that all of them write
  the same bytes.
- `format!` and `sformat!` return a new `String`. Both start at the capacity that `format!`
  estimates from the format string; a test checks that the capacities are equal. That
  estimate is 0 for a string that starts with a field and has under 16 literal bytes, so
  both then grow the `String` while they write.
- `write!` and `swrite!` append to one preallocated `String` that is cleared between calls.
- `write!` + `Direct` is `write!` with wrapper types that use this crate's converters. It has
  the calls of `format!` and the conversions of the prototype. Despite its name, `Direct`
  keeps the function pointers of `format!`; only `swrite!` and `sformat!` call directly.

## What the numbers say

- **Returning a `String`, the comparison that matters most:** `sformat!` takes 15% to 72%
  less time than `format!` (1.17x to 3.5x). Single integers and strings gain 5 to 18 ns.
- **The largest gain, the 30-field float row, is mostly the float conversion.** With plain
  `write!`, the `Direct` wrappers alone take the row from 3008 to 908 ns. Direct calls then
  take it to 728 ns. On this row, `core`'s fixed-precision conversion is far slower than the
  `u128` arithmetic of this crate.
- **Direct calls matter where conversion is cheap.** On `row30_int` they take `write!`'s
  231 ns to 101 ns. There the wrappers make things slightly worse (256 ns), because `itoa` is
  no faster than `core` here.
- **Where it is slower:** `swrite!` on a shortest-form float of huge magnitude
  (`float_huge`) is 8% slower than `write!`. ryu writes those with an exponent, and the
  prototype lays the digits out again. The same layout runs for values below about 1e-5.

Not measured: compile time, code size, Linux or x86, non-ASCII strings, and `format!` with
the `Direct` wrappers. The bench loops over one call site with 1024 values, so caches and
branch predictors are warmer than in most programs. The C++ formatter in this repo found
that inlining decisions change its results by tens of percent; nothing here was tuned or
compared that way. The ratios on another machine may well differ.

## Verdict

**Build it out only if there is a caller that formats many fields on a hot path, especially
floats with a precision.** For such a caller the gain is large: a row of float columns takes
less than a third of the time. For occasional short messages with ordinary values it saves tens of
nanoseconds at most, and it is not worth a second formatting macro.

Before building it out, weigh these:

- Much of the float gain needs no macro. Publishing only the converters, as `Display`
  wrappers for `write!`, would be far less code. It gives up the rest: on `row30`, 908
  against 728 ns, and on cheap fields (`row30_int`) a factor of 2.5.
- To replace `format!` it needs `{:?}`, `bool`, `char`, user types and other sinks than
  `String`. Types that it does not know would have to go through `core::fmt`, at
  `format!`'s speed.
- Matching `format!` byte for byte is now this crate's job. ryu breaks ties differently from
  `core`, and `float.rs` corrects that. The tests found it, and they are what would catch a
  change in a future compiler.

### Tables

Nothing was built. The C++ formatter's `table()` takes one container per column and writes a
header, rows and a footer, with fill characters for missing and overflowing cells, and it
rounds `%f` columns in SIMD lanes. In Rust, a `swrite!` in a loop over the rows already
avoids the function pointers, so a table macro would add convenience and the cell rules
rather than speed, unless it also did SIMD rounding. That work was not tried or measured.

## How it works

- `macros/` is the proc-macro crate. It parses the string and emits one call for each field.
- `src/value.rs` has one trait for each kind of spec, so that `{:x}` on a float does not
  compile.
- `src/pad.rs` pads as `core::fmt::Formatter` does.
- `src/float.rs`: shortest digits come from ryu, laid out without an exponent. Fixed
  precision is exact: `u128` arithmetic for precisions up to 22 and values below 2^127, and
  digit by digit beyond that. Integers use itoa.

## Tests

`make` runs the lints and the tests. `tests/differential.rs` compares the converters and the
padding with `format!` over random and boundary values; `tests/macros.rs` compares the macros;
the doctests in `src/lib.rs` check what must not compile. `make test-exhaustive` compares
every `f32`, shortest and `{:.3}`; it takes about 90 seconds on 16 cores and passed. `f64`
is only sampled. `make bench` runs the benchmark.
