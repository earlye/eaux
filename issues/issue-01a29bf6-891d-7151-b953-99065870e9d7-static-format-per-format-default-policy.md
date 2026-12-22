# static_format: per-format-string default inlining policy

## Context

The inlining policy is chosen per call (`to<P>`, `str<P>`). The design discussion also raised a
per-format-string default that a call can override. Early prefers per call, so the default was
left out of the first version.

Deferred from `issues/resolved/resolved-01a183a8-636d-754b-b925-382b4b483110-static-format-inlining-policy.md`.

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/inlining.hpp`
- `c++/text/static_format/README.md`
