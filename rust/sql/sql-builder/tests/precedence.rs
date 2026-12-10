//! The parentheses that the builder writes keep the meaning of the expression. Each assertion
//! runs a condition on turso whose result differs between the reading that the builder's call
//! asks for and the reading that a database gives to the same text without the parentheses.

mod support;

use eaux_sql_builder::{
    Column, ColumnType, Detached, Expr, Ident, Query, col, count_all, int_literal, not, not_exists,
    turso, val,
};
use support::{Conn, SqlExt};
use turso_core::LimboError;

const T: Ident = Ident::from_static("t");
const EMPTY: Ident = Ident::from_static("empty");
const A: Ident = Ident::from_static("a");
const B: Ident = Ident::from_static("b");

/// `t` holds the one row `(a, b) = (1, NULL)`, and `empty` holds no row.
fn tables() -> Result<Conn, LimboError> {
    let conn = Conn::open_in_memory();
    for table in [T, EMPTY] {
        conn.create_table(table)
            .column(Column::new(A, ColumnType::Integer).primary_key())
            .column(Column::new(B, ColumnType::Integer))
            .execute()?;
    }
    conn.insert_into(T)
        .columns([A, B])
        .values([val(1), val(None::<i64>)])
        .execute()?;
    Ok(conn)
}

/// Whether the one row of `t` passes `condition`.
fn holds(conn: &Conn, condition: Expr) -> Result<bool, LimboError> {
    let mut count = 0;
    conn.select([count_all()])
        .from(T)
        .where_(condition)
        .query(|row| {
            count = row.get::<i64>(0)?;
            Ok(())
        })?;
    Ok(count == 1)
}

fn some_row() -> Query {
    turso::select(Detached, [int_literal(1)]).from(T).into()
}

fn no_row() -> Query {
    turso::select(Detached, [int_literal(1)]).from(EMPTY).into()
}

#[test]
fn a_negated_exists_keeps_its_meaning_as_an_operand() -> Result<(), LimboError> {
    let conn = tables()?;
    // `(NOT EXISTS (...)) IS NULL` is false. `NOT (EXISTS (...) IS NULL)` is true.
    assert!(!holds(&conn, not_exists(some_row()).is_null())?);
    assert!(!holds(&conn, not_exists(no_row()).is_null())?);
    // `(NOT EXISTS (some row)) + 1` is 1. `NOT (EXISTS (some row) + 1)` is 0.
    assert!(holds(
        &conn,
        not_exists(some_row())
            .plus(int_literal(1))
            .eq(int_literal(1))
    )?);
    // `(NOT EXISTS (some row)) = 2` is false. `NOT (EXISTS (some row) = 2)` is true.
    assert!(!holds(&conn, not_exists(some_row()).eq(int_literal(2)))?);
    // As the right-hand operand: `a` is 1, and `NOT EXISTS (no row)` is 1.
    assert!(holds(&conn, col(A).eq(not_exists(no_row())))?);
    assert!(!holds(&conn, col(A).eq(not_exists(some_row())))?);
    // As a term of an `AND` it needs no parentheses.
    assert!(holds(
        &conn,
        col(A).eq(int_literal(1)).and(not_exists(no_row()))
    )?);
    assert!(!holds(
        &conn,
        col(A).eq(int_literal(1)).and(not_exists(some_row()))
    )?);
    Ok(())
}

#[test]
fn not_and_is_null_keep_their_meaning_as_operands() -> Result<(), LimboError> {
    let conn = tables()?;
    // `(NOT (a = 1)) IS NULL` is false. `NOT ((a = 1) IS NULL)` is true.
    assert!(!holds(&conn, not(col(A).eq(int_literal(1))).is_null())?);
    // `(NOT (a = 1)) + 1` is 1. `NOT ((a = 1) + 1)` is 0.
    assert!(holds(
        &conn,
        not(col(A).eq(int_literal(1)))
            .plus(int_literal(1))
            .eq(int_literal(1))
    )?);
    // `a = (NOT (a = 2))` is `1 = 1`.
    assert!(holds(&conn, col(A).eq(not(col(A).eq(int_literal(2)))))?);
    // `2 = (b IS NULL)` is false. `(2 = b) IS NULL` is true.
    assert!(!holds(&conn, int_literal(2).eq(col(B).is_null()))?);
    assert!(holds(&conn, int_literal(2).eq(col(B)).is_null())?);
    // `(b IS NULL) + 1 = 2` is true. `b IS NULL` on its own is 1.
    assert!(holds(
        &conn,
        col(B).is_null().plus(int_literal(1)).eq(int_literal(2))
    )?);
    Ok(())
}
