# 0004: The crate has its own value type

Status: accepted, 2026-12-10

The issue
`issues/resolved/resolved-01a0da47-70bd-7085-b2b9-1f2d1b0ec806-typed-sql-builder.md`
(a path from the root of the repository) left the value type for parameters
open. This adopts the issue's recommendation. The maintainer did not decide
it individually.

## Decision

A parameter's value is a `Value`: `Null`, `Integer(i64)`, `Real(f64)`,
`Text(String)` or `Blob(Vec<u8>)`. The crate does not use the value type of
any driver.

`From` is implemented for `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32`,
`bool`, `f32`, `f64`, `String`, `&str`, `Vec<u8>`, `&[u8]`, and `Option<T>`
of any of those. A `bool` becomes the integer 0 or 1, and `None`
becomes `Null`.

`Prepared::bind` receives the `Value` by value. The host converts it to its
driver's type, and can move the `String` or the `Vec<u8>` out of it.

## Consequences

- A `Vec<u8>` that is passed to `val` keeps its allocation all the way to
  the driver. `tests/rendering.rs` checks the pointer.
- `u64`, `usize`, `isize`, `i128` and `u128` have no conversion, because
  a value of one of those types may not fit in an `i64`. The caller converts
  and decides what to do when the value is too large.
- A database type that is none of the five, such as a postgres array, will
  need a new variant. `Value` is not `#[non_exhaustive]` today, so that will
  be a breaking change.
