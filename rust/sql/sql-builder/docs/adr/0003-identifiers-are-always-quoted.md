# 0003: Identifiers are a checked type and are always quoted

Status: accepted, 2026-12-10

The user decided that identifiers are a newtype. The rules adopt the
recommendation for open question 4 of the `typed-sql-builder` handoff issue.
The user did not decide them individually.

## Decision

`Ident` is the only way to name a table, a column, an index, an alias or a
common table expression.

- `Ident::new(name)` checks a name that arrives at run time and returns a
  `Result`. `Ident::from_static(name)` is a `const fn`, and in a `const`
  item a bad name fails the build. The `ident!` macro forces that position.
- A name is bad only if it is empty or contains a NUL byte. There is no
  limit on length and no check for keywords.
- A dot is an ordinary character. `metrics.health_projections` is one name.
  A name that is qualified by a schema will be a different type.
- An identifier is always rendered inside double quotes, with each double
  quote in it doubled.

## Consequences

- No name needs a rule about keywords or characters, because quoting makes
  every accepted name safe.
- The text of a statement differs from a hand-written one that leaves names
  unquoted. A database that folds the case of unquoted names, as postgres
  does, will treat a quoted name as case-sensitive.
- On turso, a quoted name that matches no column is read as a string literal
  unless the host calls `set_dqs_dml(false)` on the connection. With the
  default, a layout probe such as `SELECT "missing" FROM "t" LIMIT 0`
  prepares, and so does not detect an older layout. The README says so, and
  `tests/inventory.rs` has a test for both settings. The host must switch
  the setting off; this crate cannot, because it does not see the driver.
