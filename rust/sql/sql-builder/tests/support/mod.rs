//! A stand-in for the host. `Conn` and `Prepared<'c>` have the shape of event-sorcerer's types
//! of the same names (`event-sorcerer-sdk/src/storage/turso_db.rs:462@d363bf9` and
//! `:491@d363bf9`): `Conn` hides the driver's connection, and `Prepared` borrows the `Conn` so
//! that it cannot outlive a guard that holds the connection's mutex.
#![allow(dead_code)]

use std::marker::PhantomData;
use std::num::NonZeroUsize;
use std::sync::Arc;

use eaux_sql_builder::state::select::Projected;
use eaux_sql_builder::{Connection, Cte, Expr, Ident, Sql, Turso, Value, turso};
use turso_core::LimboError;

pub struct Conn {
    backend: Arc<turso_core::Connection>,
}

impl Conn {
    /// A fresh in-memory turso db. It is opened as event-sorcerer opens its group db, with
    /// foreign keys on, and with one setting more: on this connection turso does not read a
    /// double-quoted name as a string.
    pub fn open_in_memory() -> Conn {
        let db = turso_core::Database::open(
            Arc::new(turso_core::MemoryIO::new()),
            ":memory:",
            turso_core::OpenOptions::new(Arc::new(turso_core::SqliteDialect)),
        )
        .expect("open in-memory db");
        let backend = db.connect().expect("connect");
        backend
            .execute("PRAGMA foreign_keys = ON")
            .expect("foreign_keys");
        // The builder quotes every name. With this setting on, which is turso's default, a
        // quoted name that matches no column is read as a string, and a statement that names a
        // missing column still prepares.
        backend.set_dqs_dml(false);
        Conn { backend }
    }

    pub fn double_quoted_strings(&self, on: bool) {
        self.backend.set_dqs_dml(on);
    }
}

pub struct Prepared<'c> {
    inner: turso_core::Statement,
    _conn: PhantomData<&'c Conn>,
}

impl Prepared<'_> {
    /// How many parameters turso found in the text.
    pub fn parameters_count(&self) -> usize {
        self.inner.parameters_count()
    }
}

/// As in event-sorcerer: the empty `Drop` makes the borrow of the `Conn` last until the
/// statement is dropped.
impl Drop for Prepared<'_> {
    fn drop(&mut self) {}
}

impl Connection for Conn {
    type Dialect = Turso;
    type Error = LimboError;
    type Prepared<'c> = Prepared<'c>;

    fn prepare<'c>(&'c self, sql: &Sql) -> Result<Prepared<'c>, LimboError> {
        Ok(Prepared {
            inner: self.backend.prepare(sql.as_str())?,
            _conn: PhantomData,
        })
    }
}

pub fn to_turso(value: Value) -> turso_core::Value {
    match value {
        Value::Null => turso_core::Value::Null,
        Value::Integer(i) => turso_core::Value::from_i64(i),
        Value::Real(f) => turso_core::Value::from_f64(f),
        Value::Text(s) => turso_core::Value::build_text(s),
        Value::Blob(b) => turso_core::Value::Blob(b),
    }
}

impl eaux_sql_builder::Prepared for Prepared<'_> {
    type Error = LimboError;
    type Row = turso_core::Row;

    fn bind(&mut self, index: NonZeroUsize, value: Value) -> Result<(), LimboError> {
        self.inner.bind_at(index, to_turso(value))
    }

    fn run(&mut self) -> Result<(), LimboError> {
        self.inner.run_ignore_rows()
    }

    fn run_with_rows(
        &mut self,
        on_row: impl FnMut(&turso_core::Row) -> Result<(), LimboError>,
    ) -> Result<(), LimboError> {
        self.inner.run_with_row_callback(on_row)
    }
}

/// The host's extension trait on its own connection type. Each method passes the connection to the entry point of the crate, so the builder has the
/// connection when `execute` is called.
pub trait SqlExt: Connection<Dialect = Turso> + Sized {
    fn select<const N: usize>(
        &self,
        columns: [impl Into<Expr>; N],
    ) -> turso::Select<&Self, Projected> {
        turso::select(self, columns)
    }

    fn with_recursive(&self, cte: Cte) -> turso::With<&Self> {
        turso::with_recursive(self, cte)
    }

    fn insert_into(&self, table: impl Into<Ident>) -> turso::InsertStart<&Self> {
        turso::insert_into(self, table)
    }

    fn update(&self, table: impl Into<Ident>) -> turso::UpdateStart<&Self> {
        turso::update(self, table)
    }

    fn delete(&self) -> turso::DeleteStart<&Self> {
        turso::delete(self)
    }

    fn create_table(&self, name: impl Into<Ident>) -> turso::CreateTableStart<&Self> {
        turso::create_table(self, name)
    }

    fn create_index(&self, name: impl Into<Ident>) -> turso::CreateIndexStart<&Self> {
        turso::create_index(self, name)
    }

    fn drop_table(&self, name: impl Into<Ident>) -> turso::DropTable<&Self> {
        turso::drop_table(self, name)
    }
}

impl SqlExt for Conn {}
