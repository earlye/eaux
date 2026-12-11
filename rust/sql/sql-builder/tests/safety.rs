//! No API of the crate yields transaction control or two statements in one. These tests show
//! the part of that claim that a test can show: text that a caller supplies stays inside its
//! quotes, so it cannot end the statement, start a second one, or become transaction control.
//! The README argues the rest: the crate has no API that takes SQL text.

mod support;

use eaux_sql_builder::{Column, ColumnType, Ident, col, count_all, text_literal, val};
use support::{Conn, SqlExt};
use turso_core::LimboError;

const T: Ident = Ident::from_static("t");
const K: Ident = Ident::from_static("k");

const HOSTILE: [&str; 6] = [
    "x'; DROP TABLE t; --",
    "x\"; DROP TABLE t; --",
    "; COMMIT",
    "COMMIT",
    "'); ROLLBACK; SELECT ('",
    "/* */ END; --",
];

fn table_with_two_rows() -> Result<Conn, LimboError> {
    let conn = Conn::open_in_memory();
    conn.create_table(T)
        .column(Column::new(K, ColumnType::Text).primary_key())
        .execute()?;
    for k in ["a", "b"] {
        conn.insert_into(T)
            .columns([K])
            .values([val(k)])
            .execute()?;
    }
    Ok(conn)
}

fn rows(conn: &Conn, table: &Ident) -> Result<i64, LimboError> {
    let mut found = -1;
    conn.select([count_all()]).from(table).query(|row| {
        found = row.get::<i64>(0)?;
        Ok(())
    })?;
    Ok(found)
}

#[test]
fn hostile_text_in_a_literal_stays_a_string() -> Result<(), LimboError> {
    let conn = table_with_two_rows()?;
    for hostile in HOSTILE {
        conn.delete()
            .from(T)
            .where_(col(K).eq(text_literal(hostile)))
            .execute()?;
        assert_eq!(rows(&conn, &T)?, 2, "after {hostile:?}");

        // The literal is the same string that went in: a row with that key is found by it.
        conn.insert_into(T)
            .columns([K])
            .values([val(hostile)])
            .execute()?;
        let mut found = 0;
        conn.select([K])
            .from(T)
            .where_(col(K).eq(text_literal(hostile)))
            .query(|_row| {
                found += 1;
                Ok(())
            })?;
        assert_eq!(found, 1, "{hostile:?}");
        conn.delete()
            .from(T)
            .where_(col(K).eq(text_literal(hostile)))
            .execute()?;
    }
    Ok(())
}

/// A text literal with a NUL byte is written as it is. A driver may end the text of the
/// statement at the NUL byte, which leaves the quote open, so the statement fails to prepare.
/// A driver that reads past the NUL byte runs one `DELETE` that matches no row. Either way the
/// text after the NUL byte does not run as a statement of its own.
#[test]
fn a_nul_byte_in_a_literal_does_not_start_a_second_statement() -> Result<(), LimboError> {
    let conn = table_with_two_rows()?;
    let outcome = conn
        .delete()
        .from(T)
        .where_(col(K).eq(text_literal("x\0'; DELETE FROM t; --")))
        .execute();
    if let Err(e) = &outcome {
        println!("turso refused the statement: {e}");
    }
    assert_eq!(rows(&conn, &T)?, 2);
    Ok(())
}

#[test]
fn hostile_text_in_an_identifier_stays_a_name() -> Result<(), LimboError> {
    let conn = table_with_two_rows()?;
    for hostile in HOSTILE {
        let name = Ident::new(hostile).expect("quoting makes the name safe");
        conn.create_table(&name)
            .column(Column::new(&name, ColumnType::Integer))
            .execute()?;
        conn.insert_into(&name)
            .columns([name.clone()])
            .values([val(1)])
            .execute()?;
        assert_eq!(rows(&conn, &name)?, 1, "{hostile:?}");
        conn.drop_table(&name).execute()?;
        assert_eq!(rows(&conn, &T)?, 2, "after {hostile:?}");
    }
    Ok(())
}

#[test]
fn every_statement_starts_with_a_keyword_that_is_not_transaction_control() {
    use eaux_sql_builder::{Cte, Detached, turso};
    let texts = [
        turso::select(Detached, [K]).build().sql().to_string(),
        turso::with_recursive(
            Detached,
            Cte::new(T, [K], turso::select(Detached, [val(1)])),
        )
        .select([K])
        .build()
        .sql()
        .to_string(),
        turso::insert_into(Detached, T)
            .columns([K])
            .values([val(1)])
            .build()
            .sql()
            .to_string(),
        turso::update(Detached, T)
            .set(K, val(1))
            .build()
            .sql()
            .to_string(),
        turso::delete(Detached).from(T).build().sql().to_string(),
        turso::create_table(Detached, T)
            .column(Column::new(K, ColumnType::Integer))
            .build()
            .sql()
            .to_string(),
        turso::create_index(Detached, K)
            .on(T, [K])
            .build()
            .sql()
            .to_string(),
        turso::drop_table(Detached, T).build().sql().to_string(),
    ];
    let first_words: Vec<&str> = texts
        .iter()
        .map(|text| text.split(' ').next().unwrap())
        .collect();
    assert_eq!(
        first_words,
        [
            "SELECT", "WITH", "INSERT", "UPDATE", "DELETE", "CREATE", "CREATE", "DROP"
        ]
    );
}
