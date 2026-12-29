# static_format: per-format-string default inlining policy

## Context

The inlining policy is chosen per call (`to<P>`, `str<P>`). The design discussion also raised a
per-format-string default that a call can override. Early prefers per call, so the default was
left out of the first version.

Deferred from `issues/resolved/resolved-01a183a8-636d-754b-b925-382b4b483110-static-format-inlining-policy.md`.

## Decided scope

- Add two literal suffixes, `_bfmt_noinline` and `_pfmt_noinline`. A format written with one of
  them uses `inlining::all_outline` for `operator()`, `str` and `to` when the call names no
  policy.
- A call still overrides it with `str<P>` or `to<P>`.
- `_bfmt` and `_pfmt` are unchanged (`all_inline`), so there are no `_inline` suffixes.
- No suffixes for `compiler_decides` or mixed policies. Those stay per call.
- `to_n`, `simd_to` and `table()` keep ignoring policies. The README says so.
- The existing `all_outline` preset and `outline_*` flags keep their names.

Rejected: a `.with_policy<P>` member (suffixes read better where the string is written), and the
suffix names `_outline` (reads like a hierarchical bulleted list), `_compact` (could mean compact
output) and `_small` (could mean short strings or small buffers).

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/static_format.hpp`
- `c++/text/static_format/include/eaux/text/static_format/table.hpp`
- `c++/text/static_format/include/eaux/text/static_format/inlining.hpp`
- `c++/text/static_format/README.md`

## Grill Log

### 2026-12-29

- Q: Still want this, or decline it? A: Not declined. Early proposed alternative literal suffixes instead of a member on the format.
- Q: Which suffixes, and what name? A: `noinline`, i.e. `_bfmt_noinline` and `_pfmt_noinline`.
