# 0006: turso is a dev-dependency only

Status: accepted, 2026-12-10

The issue
`issues/resolved/resolved-01a0da47-70bd-7085-b2b9-1f2d1b0ec806-typed-sql-builder.md`
(a path from the root of the repository) left open how the tests run
against turso. This adopts the issue's recommendation. The maintainer did
not decide it individually.

## Decision

The crate has no dependencies. `turso_core` is a dev-dependency, taken from
the fork that event-sorcerer uses, `github.com/earlye-forks/turso`, and
pinned in `Cargo.toml` with `rev` to the revision in event-sorcerer's
`Cargo.lock` at commit d363bf9 (`ff6103c3017e7affdb34e9b25eb42cabe5a790e7`).

## What was checked

- `cargo package` accepts the git dev-dependency. cargo leaves a
  dev-dependency that has no version out of the packaged manifest, so the
  published crate does not mention turso.
- The tests build and pass with Rust 1.89 on macOS. turso depends on
  `roaring`, whose newest versions need Rust 1.90; the committed
  `Cargo.lock` holds `roaring` 0.11.3, which builds on 1.89. An update of
  the lock file that moves `roaring` forward will break the check on the
  minimum version, and should then be held back.
- The fork's Windows and Linux builds are checked only by CI.

## Consequences

- A user of the crate does not build turso.
- The tests of the packaged crate cannot be run from the package alone,
  because the packaged manifest has no turso. They run from the repository.
- When event-sorcerer moves to another revision of the fork, the `rev` here
  should follow, so that the acceptance test runs against the turso that
  event-sorcerer runs.
