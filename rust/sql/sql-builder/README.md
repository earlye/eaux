# eaux-sql-builder

A typed SQL builder. A builder value is one statement, and it owns its
parameters. The crate has no way to express transaction control, and no way
to put two statements into one.

It is written for a host that shares one connection between several
consumers behind a transaction guard. On such a connection a stray `COMMIT`
ends somebody else's transaction, so the host wants every statement to come
from a type that cannot be a `COMMIT`.

The crate depends on no database driver. The host implements two small
traits for its own connection and prepared statement, and the builder runs
statements through them.

The crate is pre-release. It is versioned `0.0.1-alpha.n` while the design
settles. So far it covers the SQL that turso accepts, to the extent that
[event-sorcerer](https://github.com/earlye/event-sorcerer) uses it. A
postgres builder is planned.

## Usage

The host implements `Connection` and `Prepared`, and adds an extension trait
to its own connection type:

```rust
use eaux_sql_builder::{Connection, Ident, Sql, Turso, Value, turso};

impl Connection for Conn {
    type Dialect = Turso;
    type Error = MyError;
    type Prepared<'c> = MyPrepared<'c>; // may borrow the connection

    fn prepare<'c>(&'c self, sql: &Sql) -> Result<MyPrepared<'c>, MyError> {
        self.driver.prepare(sql.as_str()).map(MyPrepared::new)
    }
}

impl eaux_sql_builder::Prepared for MyPrepared<'_> {
    type Error = MyError;
    type Row = DriverRow;

    fn bind(&mut self, index: NonZeroUsize, value: Value) -> Result<(), MyError> { /* ... */ }
    fn run(&mut self) -> Result<(), MyError> { /* ... */ }
    fn run_with_rows(
        &mut self,
        on_row: impl FnMut(&DriverRow) -> Result<(), MyError>,
    ) -> Result<(), MyError> { /* ... */ }
}

pub trait SqlExt {
    fn delete(&self) -> turso::DeleteStart<&Conn>;
    // select, insert_into, update, ... in the same way
}

impl SqlExt for Conn {
    fn delete(&self) -> turso::DeleteStart<&Conn> {
        turso::delete(self)
    }
}
```

A caller then writes statements against any guard that dereferences to the
connection:

```rust
const EVENTS: Ident = Ident::from_static("es_events");
const ID: Ident = Ident::from_static("id");

tx.delete().from(EVENTS).where_(col(ID).eq(val(id))).execute()?;

tx.select([ID])
    .from(EVENTS)
    .where_(col(TOPIC).eq(val(topic)).and(col(DELETED_BY).is_null()))
    .order_by([LOG_INDEX])
    .limit(val(100))
    .query(|row| { /* the host's own row type */ Ok(()) })?;
```

`tests/support/mod.rs` has a complete host over turso, and `tests/host.rs`
uses it through a guard.

### How a statement ends

| Method | On | What it does |
|---|---|---|
| `execute()` | a statement that returns no rows | prepares, binds, runs |
| `query(on_row)` | a statement that returns rows | prepares, binds, runs, calls `on_row` for each row |
| `prepare()` | any statement | prepares only, and returns a `PreparedStatement` |
| `build()` | any statement | returns a `Statement` that holds no connection |

A `PreparedStatement` has `params()`, the values that it will bind, and
`execute()` or `query(on_row)`. Dropping it without running it is fine; a
statement that exists only so that `prepare` can fail needs nothing more.

A select returns rows. An insert, an update or a delete returns rows only
after `.returning([...])`. The crate does not read rows; the row type is the
host's.

### Statements without a connection

Pass `Detached` in place of the connection:

```rust
let statement = turso::delete(Detached).from(EVENTS).build();
statement.sql().as_str(); // DELETE FROM "es_events"
statement.params();       // &[Value]
statement.prepare(&conn)?.execute()?;
```

A host that runs several statements together keeps a list of `Statement`
values and runs them one at a time inside its own transaction. The crate has
no type for a script.

A detached select is also how a subselect is written. It converts into a
`Query`, which is what `in_`, `exists`, `Cte::new`, `from` and an insert's
`select` take.

### Values, literals and identifiers

- `val(x)` binds `x` as a parameter. `x` is an integer, a float, a `bool`
  (bound as 0 or 1), a string, a `Vec<u8>`, or an `Option` of one of those
  (`None` binds NULL). A `Vec<u8>` is moved into the parameter, not copied.
- `param(x)` makes a parameter that can be used in several places. Every use
  renders the same placeholder number, and the statement holds the value
  once.
- `int_literal(n)`, `text_literal(s)` and `null()` are written into the text
  of the statement. A value is never written into the text unless the caller
  uses one of these three.
- `Ident` is a table, column, index or alias name. `Ident::from_static("x")`
  in a `const`, or `ident!("x")` anywhere, checks the name when the code is
  compiled. `Ident::new(name)` checks a name that arrives at run time. Only
  the empty name and a name with a NUL byte are refused. A dot does not split
  a name.

### Conditions that are decided at run time

The order of clauses is fixed by the types. What goes into a condition is an
ordinary value:

```rust
let condition = col(TOPIC)
    .eq(val(topic))
    .and_opt(after.map(|after| col(LOG_INDEX).gt(val(after))));

select
    .where_opt(all_of(optional_terms))   // no WHERE when there are no terms
    .order_by([col(LOG_INDEX).order(direction)])
    .limit_opt(limit.map(val))           // no LIMIT when it is None
```

An expression, a `Query` and a `Cte` can be cloned and used in more than one
statement. Each statement numbers the parameters for itself.

## What the compiler checks

The compiler checks the order and the presence of clauses. It does not check
names against a schema.

- `delete()` has no `execute` until `.from(table)` is called.
- A second `.where_(...)` does not compile, and neither does an `ORDER BY`
  after a `LIMIT`.
- `.columns([a, b]).values([x])` does not compile: the two arrays must have
  the same length.
- An empty list passed as an array (`select([])`, `order_by([])`) fails the
  build. `cargo build` and `cargo test` report it; `cargo check` does not,
  because the check runs only when code is generated.
- `execute` exists only on a statement that returns no rows, and `query`
  only on one that returns rows.
- A select that has its own `WITH` clause cannot be the right-hand side of a
  `union`. The `WITH` goes in front of the whole union.
- `or_replace()` exists only on the turso builder. A turso entry point takes
  `Detached`, or a connection whose dialect is `Turso`. A detached turso
  statement can be prepared only on a connection whose dialect is `Turso`.

The database still checks what only it can know: that the tables and columns
exist, and that an `INSERT ... SELECT` selects as many columns as it inserts.

## Rendering

Rendering is deterministic: the same calls always produce the same text.

- Keywords are upper case. Clauses are separated by one space. Lists are
  separated by `, `.
- Every identifier is written inside double quotes, with each double quote
  in it doubled: `"metrics.health_projections"`, `"e"."id"`.
- A parameter is written `?N`. Numbers start at 1 and are given in the order
  in which the parameters first appear in the text.
- A text literal is written inside single quotes, with each single quote in
  it doubled. An integer literal is written in decimal.
- A table alias is written with `AS`.
- `AND` and `OR` chains are flat. An `OR` inside an `AND`, and an `AND`
  inside an `OR`, are put in parentheses. `not(x)` is always `NOT (x)`.
  Other operands get parentheses only when they need them. `NOT (x)` and
  `NOT EXISTS (...)` need them as an operand of a comparison, of `+` or `-`,
  of `IS NULL` and of `IN`, because `NOT` binds more weakly than those:
  `(NOT EXISTS (...)) IS NULL`. As a term of an `AND` or an `OR` they need
  none.
- A column of a `CREATE TABLE` is written in the order name, type,
  `NOT NULL`, `PRIMARY KEY`, `REFERENCES`. Each call to `Column::references`
  adds one `REFERENCES` clause, and the clauses are written in the order of
  the calls.
- `ORDER BY` writes `ASC` only when `.asc()` or `.order(Direction::Asc)`
  asked for it.
- An `INSERT ... SELECT` with an `ON CONFLICT` gets `WHERE true` after the
  select when the select ends in its `FROM` clause, that is, when its last
  `SELECT` has a `FROM` and no `WHERE`, and the select has no `ORDER BY` and
  no `LIMIT`:
  `INSERT INTO "t" ("a") SELECT "a" FROM "s" WHERE true ON CONFLICT ("a") DO NOTHING`.
  Without it SQLite's parser reads the `ON` as the start of a join condition
  and refuses the statement. SQLite's documentation asks for the `WHERE`.

`tests/rendering.rs` pins these rules, `tests/precedence.rs` runs the
conditions with parentheses on turso and checks their results,
`tests/insert_select.rs` pins the last rule, and `tests/inventory.rs` pins
the whole text of every statement that it builds.

### turso reads an unknown quoted name as a string

Because every name is quoted, one setting of turso matters. By default,
turso (like SQLite) reads a double-quoted name that matches no column as a
string literal. With that default, `SELECT "no_such_column" FROM "t"`
prepares, and a misspelled column in a `WHERE` compares against a string
instead of failing.

A host on turso should switch this off on each connection, with
`turso_core::Connection::set_dqs_dml(false)`. A statement that names a
missing column then fails when it is prepared. `tests/inventory.rs` has a
test that shows both behaviours.

## Why no statement can be transaction control

The claim is that no API of this crate yields `BEGIN`, `COMMIT`, `ROLLBACK`,
`END`, `SAVEPOINT` or `RELEASE`, and that none yields two statements in one
text, for four reasons.

1. **Text reaches a connection only as an `Sql`.** `Connection::prepare`
   takes `&Sql`. `Sql` has a private field and no public constructor, no
   `From<String>`, no `FromStr` and no `Default`. The only code that makes
   one is the renderer.
2. **The renderer writes a closed set of keywords.** Each statement type
   starts its text with `SELECT`, `WITH`, `INSERT`, `UPDATE`, `DELETE`,
   `CREATE TABLE`, `CREATE INDEX` or `DROP TABLE`. The renderer never
   writes one of the six forbidden keywords, and never writes the character
   `;`, of its own accord.
3. **Text from a caller is always inside quotes.** A caller supplies text in
   two places: an identifier and a text literal. An identifier is written
   inside double quotes with its double quotes doubled, and a text literal
   inside single quotes with its single quotes doubled. So the text cannot
   close its own quotes, and whatever it contains is a name or a string.
   A bound value never enters the text at all. An integer literal is
   formatted from an `i64`.
4. **There is no raw fragment.** No function of the crate takes SQL as a
   string: not an expression, not a function name, not a column type, not a
   sort direction. Functions (`count_all`, `substr`), operators, column types
   and directions are each a Rust function or an enum.

Reasons 1 and 4 are properties of the public API; a doctest on `Sql` shows
that it cannot be made from a string. `tests/inventory.rs` checks reason 2 on
every statement that it builds: the first word is `SELECT`, `WITH`,
`INSERT`, `UPDATE`, `DELETE`, `CREATE` or `DROP`, and the text has no `;`.
`tests/safety.rs` tests reason 3 against turso with names and literals that
contain `;`, quotes, comment markers and the forbidden keywords.

A NUL byte is the one character that quoting does not make safe everywhere,
because some drivers end the text at it. An identifier refuses it. A text
literal does not, and with such a driver the text would end inside the open
quote, so the statement would fail to prepare; it could not become a second
statement. `tests/safety.rs` runs such a literal on turso. Bind a text that
can contain a NUL byte with `val` instead.

## Dialects

Every builder type has a dialect as its first type parameter. `Common` is
the SQL that every supported database accepts, and `Turso` is what turso
accepts. The modules `common` and `turso` hold the same entry points for the
two, and aliases such as `turso::Delete<C, S>`.

The turso builder is the common builder with more methods. Today the only
one is `or_replace()`. `turso::SQLITE_SCHEMA` and `turso::SQLITE_MASTER` name
turso's catalog tables.

The connection decides which builders a caller gets: `Connection::Dialect`
is `Turso` for a turso connection. A turso builder starts from such a
connection or from `Detached`, and only such a connection can prepare a turso
statement. A turso connection also runs common statements.

Expressions are not tied to a dialect, and neither is a `Query`: a select
loses its dialect when it becomes a subselect, a `Cte`, the source of an
insert, or the right-hand side of a `union`. Postgres will be a third marker
type with its own entry module and its own extra methods.

## Supported SQL

- `SELECT` with a select list, `FROM` a table or a subselect, `JOIN` and
  `LEFT JOIN`, `WHERE`, `UNION`, `ORDER BY`, `LIMIT`, and `WITH` or
  `WITH RECURSIVE` in front.
- `INSERT` with `VALUES` or a select, `OR REPLACE` (turso),
  `ON CONFLICT (...) DO NOTHING`, `ON CONFLICT (...) DO UPDATE SET ... WHERE`,
  and `RETURNING`.
- `UPDATE ... SET ... WHERE`, and `RETURNING`.
- `DELETE FROM ... WHERE`, `RETURNING`, and `WITH` in front.
- `CREATE TABLE [IF NOT EXISTS]` with `INTEGER`, `REAL`, `TEXT` and `BLOB`
  columns, `NOT NULL`, `PRIMARY KEY` on a column or over several,
  and `REFERENCES ... [ON DELETE CASCADE]`.
- `CREATE INDEX [IF NOT EXISTS]` and `DROP TABLE [IF EXISTS]`.
- Expressions: columns, parameters, literals, `=`, `<`, `<=`, `>`, `>=`,
  `+`, `-`, `AND`, `OR`, `NOT`, `IS NULL`, `IN (subselect)`, `EXISTS`,
  `NOT EXISTS`, `count(*)`, `substr`, and `excluded.column`.

## Tests

`make test` needs network access the first time, because the tests build
turso from a git revision. turso is a dev-dependency only.

`tests/inventory.rs` is the acceptance test. It builds every production
statement of event-sorcerer that the builder is meant to express (106 of
them, and each kind of shape of the ones whose shape is decided at run
time), and creates event-sorcerer's schema with the builder. For each
statement it compares the rendered text with the expected text, compares the
types of the parameters, in the order of their placeholder numbers, with
what the original binds, prepares the statement on an in-memory turso db,
and runs it unless the original is only prepared. Where the builder numbers
the parameters in another order than the original does, it also compares
the values of the parameters.

## Decisions

`docs/adr/` records the design decisions that are hard to reverse.
