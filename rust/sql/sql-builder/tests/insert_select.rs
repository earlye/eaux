//! An `INSERT ... SELECT` that ends in `ON CONFLICT`. When the select ends in its `FROM`
//! clause, SQLite's parser reads the `ON` as the start of a join condition and refuses the
//! statement, so the builder writes `WHERE true` after the select. turso at the pinned revision
//! accepts the statement with or without it. These tests pin the text and check that turso
//! prepares and runs it.

mod support;

use eaux_sql_builder::{Column, ColumnType, Detached, Expr, Ident, col, excluded, turso, val};
use support::{Conn, SqlExt};
use turso_core::LimboError;

const T: Ident = Ident::from_static("t");
const S: Ident = Ident::from_static("s");
const R: Ident = Ident::from_static("r");
const A: Ident = Ident::from_static("a");
const B: Ident = Ident::from_static("b");

fn tables() -> Result<Conn, LimboError> {
    let conn = Conn::open_in_memory();
    for table in [T, S, R] {
        conn.create_table(table)
            .column(Column::new(A, ColumnType::Integer).primary_key())
            .column(Column::new(B, ColumnType::Text))
            .execute()?;
    }
    conn.insert_into(T)
        .columns([A, B])
        .values([val(1), val("old")])
        .execute()?;
    for (table, a, b) in [(S, 1, "from s"), (S, 2, "from s"), (R, 3, "from r")] {
        conn.insert_into(table)
            .columns([A, B])
            .values([val(a), val(b)])
            .execute()?;
    }
    Ok(conn)
}

fn rows_of_t(conn: &Conn) -> Result<Vec<(i64, String)>, LimboError> {
    let mut found = Vec::new();
    conn.select([A, B]).from(T).order_by([A]).query(|row| {
        found.push((row.get::<i64>(0)?, row.get::<String>(1)?));
        Ok(())
    })?;
    Ok(found)
}

fn row(a: i64, b: &str) -> (i64, String) {
    (a, b.to_owned())
}

#[test]
fn an_upsert_from_a_select_that_ends_in_from_prepares_and_runs() -> Result<(), LimboError> {
    let conn = tables()?;
    let upsert = conn
        .insert_into(T)
        .columns([A, B])
        .select(turso::select(Detached, [A, B]).from(S))
        .on_conflict([A])
        .do_nothing();
    assert_eq!(
        upsert.clone().build().sql().as_str(),
        r#"INSERT INTO "t" ("a", "b") SELECT "a", "b" FROM "s" WHERE true ON CONFLICT ("a") DO NOTHING"#
    );
    upsert.execute()?;
    assert_eq!(rows_of_t(&conn)?, [row(1, "old"), row(2, "from s")]);
    Ok(())
}

#[test]
fn an_upsert_from_a_union_that_ends_in_from_prepares_and_runs() -> Result<(), LimboError> {
    let conn = tables()?;
    let upsert = conn
        .insert_into(T)
        .columns([A, B])
        .select(
            turso::select(Detached, [A, B])
                .from(S)
                .union(turso::select(Detached, [A, B]).from(R)),
        )
        .on_conflict([A])
        .do_update_set(B, excluded(B));
    assert_eq!(
        upsert.clone().build().sql().as_str(),
        r#"INSERT INTO "t" ("a", "b") SELECT "a", "b" FROM "s" UNION SELECT "a", "b" FROM "r" WHERE true ON CONFLICT ("a") DO UPDATE SET "b" = excluded."b""#
    );
    upsert.execute()?;
    assert_eq!(
        rows_of_t(&conn)?,
        [row(1, "from s"), row(2, "from s"), row(3, "from r")]
    );
    Ok(())
}

/// `where_opt(None)` and `limit_opt(None)` leave the builder in the state of a select that has
/// the clause, while the text has none. The rule looks at the text.
#[test]
fn a_select_whose_optional_clause_is_absent_still_ends_in_from() {
    let no_filter = turso::insert_into(Detached, T)
        .columns([A])
        .select(turso::select(Detached, [A]).from(S).where_opt(None::<Expr>))
        .on_conflict([A])
        .do_nothing()
        .build();
    assert_eq!(
        no_filter.sql().as_str(),
        r#"INSERT INTO "t" ("a") SELECT "a" FROM "s" WHERE true ON CONFLICT ("a") DO NOTHING"#
    );

    let no_limit = turso::insert_into(Detached, T)
        .columns([A])
        .select(turso::select(Detached, [A]).from(S).limit_opt(None::<Expr>))
        .on_conflict([A])
        .do_nothing()
        .build();
    assert_eq!(
        no_limit.sql().as_str(),
        r#"INSERT INTO "t" ("a") SELECT "a" FROM "s" WHERE true ON CONFLICT ("a") DO NOTHING"#
    );
}

#[test]
fn a_select_from_a_subselect_or_with_a_join_ends_in_from() -> Result<(), LimboError> {
    let conn = tables()?;
    let from_subselect = conn
        .insert_into(T)
        .columns([A, B])
        .select(turso::select(Detached, [A, B]).from(turso::select(Detached, [A, B]).from(S)))
        .on_conflict([A])
        .do_nothing();
    assert_eq!(
        from_subselect.clone().build().sql().as_str(),
        r#"INSERT INTO "t" ("a", "b") SELECT "a", "b" FROM (SELECT "a", "b" FROM "s") WHERE true ON CONFLICT ("a") DO NOTHING"#
    );
    from_subselect.execute()?;
    assert_eq!(rows_of_t(&conn)?, [row(1, "old"), row(2, "from s")]);

    let conn = tables()?;
    let joined = conn
        .insert_into(T)
        .columns([A, B])
        .select(
            turso::select(Detached, [S.col(A), S.col(B)])
                .from(S)
                .join(R, R.col(A).gt(S.col(A))),
        )
        .on_conflict([A])
        .do_update_set(B, excluded(B));
    assert_eq!(
        joined.clone().build().sql().as_str(),
        r#"INSERT INTO "t" ("a", "b") SELECT "s"."a", "s"."b" FROM "s" JOIN "r" ON "r"."a" > "s"."a" WHERE true ON CONFLICT ("a") DO UPDATE SET "b" = excluded."b""#
    );
    joined.execute()?;
    assert_eq!(rows_of_t(&conn)?, [row(1, "from s"), row(2, "from s")]);
    Ok(())
}

#[test]
fn a_select_that_cannot_be_misread_gets_no_extra_where() {
    let filtered = turso::insert_into(Detached, T)
        .columns([A])
        .select(
            turso::select(Detached, [A])
                .from(S)
                .where_(col(A).gt(val(0))),
        )
        .on_conflict([A])
        .do_nothing()
        .build();
    assert_eq!(
        filtered.sql().as_str(),
        r#"INSERT INTO "t" ("a") SELECT "a" FROM "s" WHERE "a" > ?1 ON CONFLICT ("a") DO NOTHING"#
    );

    let ordered = turso::insert_into(Detached, T)
        .columns([A])
        .select(turso::select(Detached, [A]).from(S).order_by([A]))
        .on_conflict([A])
        .do_nothing()
        .build();
    assert_eq!(
        ordered.sql().as_str(),
        r#"INSERT INTO "t" ("a") SELECT "a" FROM "s" ORDER BY "a" ON CONFLICT ("a") DO NOTHING"#
    );

    let no_from = turso::insert_into(Detached, T)
        .columns([A])
        .select(turso::select(Detached, [val(1)]))
        .on_conflict([A])
        .do_nothing()
        .build();
    assert_eq!(
        no_from.sql().as_str(),
        r#"INSERT INTO "t" ("a") SELECT ?1 ON CONFLICT ("a") DO NOTHING"#
    );

    let no_conflict = turso::insert_into(Detached, T)
        .columns([A])
        .select(turso::select(Detached, [A]).from(S))
        .build();
    assert_eq!(
        no_conflict.sql().as_str(),
        r#"INSERT INTO "t" ("a") SELECT "a" FROM "s""#
    );
}
