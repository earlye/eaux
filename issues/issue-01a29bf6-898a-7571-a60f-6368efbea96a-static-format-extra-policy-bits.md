# static_format: more inlining policy sites

## Context

The policy has two sites, `render` and `float_field`. Candidates for more are `literal`,
`int_conversion` and `text_measure`. Add one only when a measured case needs it, because the
names are public API.

Deferred from `issues/resolved/resolved-01a183a8-636d-754b-b925-382b4b483110-static-format-inlining-policy.md`.

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/inlining.hpp`
- `c++/text/static_format/README.md`
