//! A column can have more than one `REFERENCES` clause. Turso prepares such a table and enforces
//! each of its foreign keys.

mod support;

use eaux_sql_builder::{Column, ColumnType, Ident, References, val};
use support::{Conn, SqlExt};
use turso_core::LimboError;

const P: Ident = Ident::from_static("p");
const Q: Ident = Ident::from_static("q");
const CHILD: Ident = Ident::from_static("child");
const ID: Ident = Ident::from_static("id");
const A: Ident = Ident::from_static("a");

fn insert(conn: &Conn, table: Ident, column: Ident, value: i64) -> Result<(), LimboError> {
    conn.insert_into(table)
        .columns([column])
        .values([val(value)])
        .execute()
}

#[test]
fn a_column_with_two_references_has_two_foreign_keys() -> Result<(), LimboError> {
    let conn = Conn::open_in_memory();
    for parent in [P, Q] {
        conn.create_table(parent)
            .column(Column::new(ID, ColumnType::Integer).primary_key())
            .execute()?;
    }
    conn.create_table(CHILD)
        .column(
            Column::new(A, ColumnType::Integer)
                .references(References::new(P, ID))
                .references(References::new(Q, ID)),
        )
        .execute()?;

    // `p` holds 1 and 2, and `q` holds 2 and 3.
    for (parent, id) in [(P, 1), (P, 2), (Q, 2), (Q, 3)] {
        insert(&conn, parent, ID, id)?;
    }

    // A value that only one of the two tables holds is refused, whichever table that is. With
    // only one of the two clauses in the table, one of these inserts would succeed.
    assert!(matches!(
        insert(&conn, CHILD, A, 1),
        Err(LimboError::ForeignKeyConstraint(_))
    ));
    assert!(matches!(
        insert(&conn, CHILD, A, 3),
        Err(LimboError::ForeignKeyConstraint(_))
    ));
    insert(&conn, CHILD, A, 2)?;
    Ok(())
}
