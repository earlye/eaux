---
description: retract the pre-rewrite Go module versions and publish a new patch version of each module
---

## Why

The repo's history was rewritten before it went public: author and committer
names and emails were normalized, and commit messages were edited. Every commit
has a new hash. The Go module tags (`go/<module>/vX.Y.Z`) were moved onto the
rewritten commits, so each existing tag now points at a different commit than
the one that was released earlier.

If proxy.golang.org or sum.golang.org ever recorded one of those versions
(through `go get`, `pkg.go.dev` indexing, or a `GOPROXY` fetch), the recorded
checksum no longer matches the code at that tag. A consumer of that version
gets `SECURITY ERROR ... checksum mismatch`. The proxy never forgets a version,
so retagging the same version number cannot fix it.

The module contents have not changed since the existing tags (checked: zero
commits touching each module directory since its latest tag).

## What to do

For each of the 11 Go modules:

1. Add a `retract` directive to the module's `go.mod` that covers every version
   published before the rewrite, with a short rationale comment. Example for
   `go/log`: `retract [v0.0.1, v0.0.10] // history rewritten before public release; use v0.0.11 or later`.
2. Commit the `go.mod` changes.
3. Tag the new commit with the next patch version of each module (annotated,
   signed), and push only these 11 tags.
4. Check `go list -m -versions` and `go list -m -retracted -versions` for each
   module through the proxy, once the proxy has picked up the new tags.

A retraction only takes effect in a version that is published after it, and
the retracting version must itself contain the `retract` line. That is why the
bump and the retract are one release per module.

| Module | Latest existing tag | New tag |
|---|---|---|
| `go/cobra/slogx` | v0.0.3 | v0.0.4 |
| `go/env` | v0.0.3 | v0.0.4 |
| `go/errors/Panic` | v0.0.6 | v0.0.7 |
| `go/fmtx` | v0.0.6 | v0.0.7 |
| `go/log` | v0.0.10 | v0.0.11 |
| `go/maps` | v0.0.6 | v0.0.7 |
| `go/net` | v0.0.2 | v0.0.3 |
| `go/paths/UserDirectory` | v0.0.5 | v0.0.6 |
| `go/strings` | v0.0.3 | v0.0.4 |
| `go/time` | v0.0.5 | v0.0.6 |
| `go/types` | v0.0.2 | v0.0.3 |

Retract range for each module is `[v0.0.1, <latest existing tag>]`. The
versions in the table are the proposal; the owner may choose a different scheme
(for example v0.1.0 for all).

## Related work

- Some modules depend on each other through `replace` directives or pinned
  versions. After bumping, check each `go.mod` for requires on sibling modules
  and update them to the new versions, in dependency order, so that consumers do
  not resolve a retracted sibling.
- `event-sorcerer` (separate repo) may depend on some of these modules. Update
  its `go.mod` and `go.sum` after the new tags exist.

## Done when

- Every Go module has a tag newer than its pre-rewrite versions, and that
  version's `go.mod` retracts the older range.
- `go list -m -u` against a clean module cache offers the new version and does
  not offer a retracted one.
- Sibling `require` lines point at non-retracted versions.
