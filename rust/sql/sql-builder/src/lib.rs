//! A typed SQL builder. A builder value is one statement, it owns its parameters, and it cannot
//! express transaction control or a second statement.
//!
//! - [`turso`] and [`common`] hold the entry points: `select`, `insert_into`, `update`,
//!   `delete`, `with`, `with_recursive`, `create_table`, `create_index` and `drop_table`.
//! - Each entry point takes the host's connection, which implements [`Connection`], or
//!   [`Detached`] for a statement to keep or to use inside another statement.
//! - [`Ident`] is a table or column name, [`Expr`] is an expression, and [`val`] turns a value
//!   into a parameter.
//!
//! See the README for the calling style, the rules of rendering, and why no API of the crate
//! yields transaction control.

mod connection;
mod ddl;
mod delete;
mod dialect;
mod entry;
mod error;
mod expr;
mod ident;
mod insert;
mod render;
mod select;
mod statement;
mod update;
mod value;

pub mod state;

/// Entry points for the SQL that every supported database accepts.
pub mod common {
    use crate::Common;
    crate::entry::entry_points!(Common);
}

/// Entry points for the SQL that turso accepts. The builders here have everything that the
/// builders in [`common`] have, and
/// [`or_replace`](crate::InsertStart::or_replace) as well.
pub mod turso {
    use crate::Turso;
    crate::entry::entry_points!(Turso);

    /// The table that lists the tables and indexes of a turso db.
    pub const SQLITE_SCHEMA: Ident = Ident::from_static("sqlite_schema");
    /// The older name of [`SQLITE_SCHEMA`].
    pub const SQLITE_MASTER: Ident = Ident::from_static("sqlite_master");
}

pub use connection::{Connection, Detached, Prepared, Slot};
pub use ddl::{
    Column, ColumnType, CreateIndex, CreateIndexStart, CreateTable, CreateTableStart, DropTable,
    References,
};
pub use delete::{Delete, DeleteStart};
pub use dialect::{Accepts, Common, Dialect, Turso};
pub use error::{Error, Result};
pub use expr::{
    Direction, Expr, OrderTerm, Param, all_of, any_of, col, count_all, excluded, exists,
    int_literal, not, not_exists, null, param, substr, text_literal, val,
};
pub use ident::Ident;
pub use insert::{Insert, InsertColumns, InsertStart, OnConflict};
pub use select::{Cte, Query, Select, Source, Table, With};
pub use statement::{PreparedStatement, Sql, Statement};
pub use update::{Update, UpdateStart};
pub use value::Value;
