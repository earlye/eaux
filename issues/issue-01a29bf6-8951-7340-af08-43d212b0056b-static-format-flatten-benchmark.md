# static_format: benchmark [[gnu::flatten]] as an inlining option

## Context

Whether `[[gnu::flatten]]` is a good policy option has never been measured. The guess against it
is that copying the float conversion into every field would bloat code and the instruction cache.
Benchmark the batch, single-field and `std::string` rows under g++ and clang, and compare binary
size.

Deferred from `issues/resolved/resolved-01a183a8-636d-754b-b925-382b4b483110-static-format-inlining-policy.md`.

## Relevant files

- `c++/text/static_format/include/eaux/text/static_format/inlining.hpp`
- `c++/text/static_format/README.md`
