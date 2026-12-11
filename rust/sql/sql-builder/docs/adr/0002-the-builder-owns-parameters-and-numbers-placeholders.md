# 0002: The builder owns parameters and numbers the placeholders

Status: accepted, 2026-12-10

The maintainer decided that the builder owns parameters. The issue
`issues/resolved/resolved-01a0da47-70bd-7085-b2b9-1f2d1b0ec806-typed-sql-builder.md`
(a path from the root of the repository) left three things open: how a
fragment is shared between statements, how placeholders are written, and
which values are written into the text. The rest of this record adopts the
issue's recommendations for them. The maintainer did not decide those
individually.

## Context

event-sorcerer writes `?` in some statements and `?1` in others, uses one
number for one value in several places, and passes fragments of SQL between
functions as strings, with the binds kept in step by hand.

## Decision

A value enters a statement at the place where it is used, as `val(x)`. The
statement keeps the value. The caller never writes a placeholder and never
binds by position.

The builder always renders numbered placeholders, `?1`, `?2`, and so on. It
gives the numbers when it renders, in the order in which the parameters
first appear in the text.

A `Param` has an identity. A clone of a `Param` is the same parameter, so
using one `Param` in two places renders one number twice and binds one
value.

Expressions, subselects (`Query`) and common table expressions (`Cte`) are
values that can be cloned into several statements. They carry their own
parameters, and each statement numbers them for itself.

A value is written into the text only when the caller asks for it by name,
with `int_literal`, `text_literal` or `null`. The builder escapes a text
literal.

## Consequences

- The numbers in a rendered statement can differ from the numbers in the
  hand-written original. The count and the types of the binds are the same.
- A `Param` holds its value behind a shared pointer. When a statement is
  finished, a value moves out without a copy if the statement was its only
  holder. If the caller still holds a clone of the `Param`, or of a fragment
  that contains it, the value is copied.
- A placeholder has no type of its own. `SELECT ?1` and
  `INSERT ... SELECT ?1, "id", ?2` render as they are, and the database
  gives the placeholder a type from the bound value.
