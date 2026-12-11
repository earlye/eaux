# 0001: The compiler checks clauses, not the schema

Status: accepted, 2026-12-10

The issue
`issues/resolved/resolved-01a0da47-70bd-7085-b2b9-1f2d1b0ec806-typed-sql-builder.md`
(a path from the root of the repository) left open how much the compiler
checks, and how a statement is built when its shape is decided at run time.
This adopts the issue's recommendations for both. The maintainer did not
decide them individually.

## Context

"A malformed statement does not compile" can mean that the order and
presence of clauses are checked, or also that names are checked against a
schema. event-sorcerer's projection tables have names that are chosen at
run time, so a schema check cannot cover them. Several statements also
decide part of their shape at run time: a `WHERE` term, a `LIMIT` or a
trailing condition is present only when an `Option` is set.

## Decision

Each builder type has a state as its last type parameter. The state records
which clauses the statement has, and the methods for the next clauses exist
only in the states that allow them. A builder is a statement, with `build`,
`prepare`, `execute` or `query`, only in a state that is a whole statement.

A select has one more type parameter, which records whether it has a `WITH`
clause in front. `union` takes as its right-hand side only a select without
one, because the builder would have to drop that `WITH` clause, and the
union could then name a common table expression that it does not define.

Lists whose length is fixed in the source are arrays. An insert's columns
and values are two arrays of the same length `N`, and an empty array fails
the build.

Conditions are not in the type. An `Expr` is an ordinary value that is
combined at run time, with `and_opt`, `all_of`, `where_opt` and `limit_opt`
for the parts that depend on an `Option`.

The crate knows no schema. A wrong table or column name is found by the
database when it prepares the statement.

## Consequences

- A function that returns a builder names a state type in its signature.
- A list whose length is known only at run time is built by repeated calls
  (`.column(...)`, `.set(...)`), not by passing a `Vec`. An insert with a
  number of columns that is known only at run time is not supported yet.
- A schema check can be added later as a layer that produces `Ident` and
  `Expr` values. Nothing here has to change for it.
