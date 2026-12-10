//! Acceptance criterion 5: a host connection with the shape of event-sorcerer's `Conn` and
//! `Prepared<'c>` implements the crate's connection trait, and the calling style
//! `tx.delete().from(..).where_(..).execute()` compiles and runs through the host's extension
//! trait.

mod support;

use std::ops::Deref;
use std::sync::Mutex;

use eaux_sql_builder::{Column, ColumnType, Ident, Value, col, count_all, val};
use support::{Conn, SqlExt};
use turso_core::LimboError;

const T: Ident = Ident::from_static("t");
const K: Ident = Ident::from_static("k");
const V: Ident = Ident::from_static("v");

/// Stands for event-sorcerer's `Tx`: a guard that holds the mutex and dereferences to `Conn`.
/// The extension trait is implemented for `Conn` only, and reaches the guard through `Deref`.
struct Tx<'a>(std::sync::MutexGuard<'a, Conn>);

impl Deref for Tx<'_> {
    type Target = Conn;
    fn deref(&self) -> &Conn {
        &self.0
    }
}

fn count(tx: &Tx<'_>) -> Result<i64, LimboError> {
    let mut found = 0;
    tx.select([count_all()]).from(T).query(|row| {
        found = row.get::<i64>(0)?;
        Ok(())
    })?;
    Ok(found)
}

#[test]
fn the_calling_style_runs_through_a_guard() -> Result<(), LimboError> {
    let db = Mutex::new(Conn::open_in_memory());
    let tx = Tx(db.lock().unwrap());

    tx.create_table(T)
        .column(Column::new(K, ColumnType::Integer).primary_key())
        .column(Column::new(V, ColumnType::Text).not_null())
        .execute()?;
    for (k, v) in [(1, "a"), (2, "b"), (3, "c")] {
        tx.insert_into(T)
            .columns([K, V])
            .values([val(k), val(v)])
            .execute()?;
    }
    assert_eq!(count(&tx)?, 3);

    tx.delete().from(T).where_(col(K).eq(val(2))).execute()?;

    let mut left = Vec::new();
    tx.select([K, V]).from(T).order_by([K]).query(|row| {
        left.push((row.get::<i64>(0)?, row.get::<String>(1)?));
        Ok(())
    })?;
    assert_eq!(left, [(1, "a".to_owned()), (3, "c".to_owned())]);

    tx.update(T)
        .set(V, val("z"))
        .where_(col(K).eq(val(3)))
        .execute()?;
    tx.drop_table(T).if_exists().execute()?;
    Ok(())
}

#[test]
fn prepare_returns_the_parameters_and_borrows_the_connection() -> Result<(), LimboError> {
    let db = Mutex::new(Conn::open_in_memory());
    let tx = Tx(db.lock().unwrap());
    tx.create_table(T)
        .column(Column::new(K, ColumnType::Integer).primary_key())
        .column(Column::new(V, ColumnType::Blob))
        .execute()?;

    // The prepared statement borrows `tx`. `drop(tx)` before its last use would not compile,
    // which is what keeps a prepared statement from outliving the guard.
    let prepared = tx
        .insert_into(T)
        .columns([K, V])
        .values([val(7), val(vec![1u8, 2, 3])])
        .prepare()?;
    assert_eq!(
        prepared.params(),
        [Value::Integer(7), Value::Blob(vec![1, 2, 3])]
    );
    prepared.execute()?;
    assert_eq!(count(&tx)?, 1);

    // A statement that is prepared and never run: preparing is the whole check.
    let probe = tx
        .select([K, V])
        .from(T)
        .limit(eaux_sql_builder::int_literal(0));
    drop(probe.prepare()?);
    Ok(())
}

#[test]
fn a_write_with_returning_runs_with_a_row_callback() -> Result<(), LimboError> {
    let conn = Conn::open_in_memory();
    conn.create_table(T)
        .column(Column::new(K, ColumnType::Integer).primary_key())
        .column(Column::new(V, ColumnType::Text))
        .execute()?;
    let mut returned = Vec::new();
    conn.insert_into(T)
        .columns([K, V])
        .values([val(1), val("a")])
        .returning([K])
        .query(|row| {
            returned.push(row.get::<i64>(0)?);
            Ok(())
        })?;
    assert_eq!(returned, [1]);

    let mut deleted = Vec::new();
    conn.delete()
        .from(T)
        .where_(col(K).eq(val(1)))
        .returning([V])
        .query(|row| {
            deleted.push(row.get::<String>(0)?);
            Ok(())
        })?;
    assert_eq!(deleted, ["a"]);
    Ok(())
}
