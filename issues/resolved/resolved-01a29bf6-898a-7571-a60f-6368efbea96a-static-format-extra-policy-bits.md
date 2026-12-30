# static_format: more inlining policy sites

## Context

The policy has two sites, `render` and `float_field`. Candidates for more are `literal`,
`int_conversion` and `text_measure`. Add one only when a measured case needs it, because the
names are public API.

Deferred from `issues/resolved/resolved-01a183a8-636d-754b-b925-382b4b483110-static-format-inlining-policy.md`.

## Resolution

Closed without code on 2026-12-29. No measurement shows that `literal`, `int_conversion` or
`text_measure` needs a policy flag. A search of `detail/write.hpp` shows that the integer and
text-width code is not forced inline or out of line, so the compiler already decides. Adding a
flag later breaks nothing, but removing a public name would. File a new issue if a measurement
shows a need.

One lead for such a measurement: in the README's Apple M4 Pro table, clang 22.1 formats
`0x%02X` into a buffer in 10.2 ns with `_bfmt`, against 6.5 ns with `FMT_COMPILE`. Nothing shows
that inlining is the cause.

Rejected: measuring the three sites now, and adding all three flags without a measurement.

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/inlining.hpp`
- `c++/text/static_format/README.md`

## Grill Log

### 2026-12-29

- Q: What should this issue produce: close without code, measure the three sites first, or add
  all three flags now? — A: Close without code.
