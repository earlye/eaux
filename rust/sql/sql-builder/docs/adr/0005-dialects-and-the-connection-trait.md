# 0005: Dialects are marker types, and the host implements the connection trait

Status: accepted, 2026-12-10

The user decided that dialects are separate builder types, that the
connection decides which builder a caller gets, and that the dependency
between the builder and the host is inverted. How the types express that,
and the answers to open questions 10, 11 and 12 of the `typed-sql-builder`
handoff issue, adopt the handoff's recommendations. The user did not decide
those individually.

## Decision

**Dialects.** `Common` and `Turso` are marker types. Every builder type has
a dialect as its first type parameter, so `Insert<Common, ..>` and
`Insert<Turso, ..>` are different types. Methods that every database has
are implemented for every dialect. A method that only turso has is
implemented for the `Turso` type alone; today that is `or_replace()`. The
modules `common` and `turso` hold the entry points and type aliases.
Postgres will be a third marker with its own module.

What is common and what is turso only follows the recommendation:
`INSERT OR REPLACE` and the names of the catalog tables are turso only.
`ON CONFLICT`, `RETURNING`, `WITH RECURSIVE` and a subselect with `ORDER BY`
and `LIMIT` are common.

**The connection trait.** This crate defines `Connection` and `Prepared`,
and the host implements them. This crate depends on no driver and not on the
host.

- `Connection::Dialect` names the dialect of the database. An entry point of
  the `turso` module takes only a connection whose dialect accepts `Turso`
  statements. That is how the connection decides the builder.
- `Connection::Prepared<'c>` is a generic associated type, so the host's
  prepared statement can borrow the connection and cannot outlive a guard
  that holds it.
- `Connection::prepare` takes `&Sql`. Only this crate can make an `Sql`, so
  the host's implementation cannot be called with text that no builder
  rendered.
- A builder keeps the `&C` that the entry point was given, so `execute()`
  needs no argument. The host's extension trait calls the entry point with
  `self`.

**Rows.** The type of a statement says only whether it returns rows. A
statement that returns rows runs with `query(on_row)`, and the row is the
host's `Prepared::Row`. This crate does not decode rows.

**Prepare only.** `prepare()` binds nothing and runs nothing. A statement
can be prepared and dropped.

## Consequences

- Expressions carry no dialect. That keeps `col(A).eq(val(1))` free of type
  parameters. If a later dialect has an expression that another lacks, the
  crate will need either a dialect on `Expr` or a check when a statement is
  rendered.
- The `Dialect` trait is sealed, so a host cannot add a database.
- `Prepared::Row` has no lifetime parameter. A driver whose row type borrows
  from the statement, as rusqlite's does, will need the associated type to
  become generic over a lifetime. That is a breaking change to make when the
  first such driver is supported.
- `CREATE TABLE` renders the column types `INTEGER`, `REAL`, `TEXT` and
  `BLOB` for every dialect. Postgres has no `BLOB`, so phase 2 must make the
  name of a column type depend on the dialect.
- Check each placement against postgres when phase 2 starts. A wrong
  placement shows only when a second dialect exists.
