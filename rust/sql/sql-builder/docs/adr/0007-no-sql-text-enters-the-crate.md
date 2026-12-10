# 0007: No SQL text enters the crate

Status: accepted, 2026-12-10

The maintainer decided that the builder expresses no transaction control and
that a builder statement is one statement. The issue
`issues/resolved/resolved-01a0da47-70bd-7085-b2b9-1f2d1b0ec806-typed-sql-builder.md`
(a path from the root of the repository) left two things open: how a host
runs several statements together, and what to do about statements whose
exact text matters. The means below, and the answers to those two, adopt the
issue's recommendations. The maintainer did not decide those individually.

## Decision

No function of the crate takes SQL as a string. Every part of a statement
is a typed value: an `Ident`, a `Value`, an `Expr` made by the crate's
functions, or an enum such as `ColumnType` and `Direction`. A function call
in SQL is a Rust function of this crate (`count_all`, `substr`), not a name
that the caller supplies.

`Sql`, the rendered text, has no public constructor. `Connection::prepare`
takes `&Sql`.

When a statement needs grammar that the crate lacks, the grammar is added to
the crate. A raw fragment is not added as a way around it.

There is no type for a script. A host that runs several statements keeps a
list of `Statement` values and runs them one at a time in its own
transaction. A test can read each statement's text and filter the list.

Rendering is deterministic, and the README documents its rules. The
conformance crate of event-sorcerer is not part of this crate's tests; it
can take its text from what the builder renders.

## Consequences

- The README's argument that no API yields transaction control or a second
  statement rests on this decision. One raw fragment would void it.
- Every new function, operator or clause is a change to this crate. The 106
  statements of the acceptance test needed no escape hatch.
- The crate cannot render `PRAGMA`, `BEGIN`, `COMMIT`, `ROLLBACK`,
  `SAVEPOINT` or `RELEASE`. The host's guard issues those itself.
