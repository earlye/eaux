use std::num::NonZeroUsize;

use crate::dialect::{Accepts, Dialect};
use crate::statement::Sql;
use crate::value::Value;

/// What this crate needs from the host's connection. The host implements it for its own
/// connection type; this crate depends on no database driver.
///
/// [`prepare`](Connection::prepare) takes an [`Sql`], which only this crate can make. So the
/// implementation cannot be handed text that did not come from a builder.
pub trait Connection {
    /// The dialect of the database behind this connection. It decides which builders the
    /// connection can start: the entry points in [`turso`](crate::turso) take a connection
    /// only if its dialect is [`Turso`](crate::Turso). They also take [`Detached`], which is
    /// no connection; the compiler then checks the dialect at the call to `prepare`.
    type Dialect: Dialect;

    /// The error type of the host's driver.
    type Error;

    /// The host's prepared statement. It may borrow the connection, so that it cannot outlive
    /// a guard that the connection came from.
    type Prepared<'c>: Prepared<Error = Self::Error>
    where
        Self: 'c;

    fn prepare<'c>(&'c self, sql: &Sql) -> Result<Self::Prepared<'c>, Self::Error>;
}

/// What this crate needs from the host's prepared statement.
pub trait Prepared {
    type Error;

    /// The host's row type. This crate hands rows to the caller and does not read them.
    type Row;

    /// Binds one parameter. `index` counts from 1 and matches the `?N` in the text. The value
    /// is passed by value so that the implementation can move a blob into the driver's type.
    fn bind(&mut self, index: NonZeroUsize, value: Value) -> Result<(), Self::Error>;

    /// Runs the statement and ignores any rows.
    fn run(&mut self) -> Result<(), Self::Error>;

    /// Runs the statement and calls `on_row` for each row.
    fn run_with_rows(
        &mut self,
        on_row: impl FnMut(&Self::Row) -> Result<(), Self::Error>,
    ) -> Result<(), Self::Error>;
}

/// Stands in for a connection in a builder that has none. Such a builder makes a statement to
/// keep, with [`build`](crate::Select::build), or a part of another statement, such as a
/// subselect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Detached;

mod sealed {
    pub trait Sealed {}
}

/// What an entry point takes as its connection: a reference to a [`Connection`] whose dialect
/// accepts the statements of dialect `D`, or [`Detached`].
///
/// A connection whose dialect is [`Common`](crate::Common) starts the common builders:
///
/// ```
/// # use std::num::NonZeroUsize;
/// # use eaux_sql_builder::{Common, Connection, Prepared, Sql, Value};
/// # struct Conn;
/// # struct Stmt;
/// # impl Connection for Conn {
/// #     type Dialect = Common;
/// #     type Error = ();
/// #     type Prepared<'c> = Stmt;
/// #     fn prepare(&self, _: &Sql) -> Result<Stmt, ()> { Ok(Stmt) }
/// # }
/// # impl Prepared for Stmt {
/// #     type Error = ();
/// #     type Row = ();
/// #     fn bind(&mut self, _: NonZeroUsize, _: Value) -> Result<(), ()> { Ok(()) }
/// #     fn run(&mut self) -> Result<(), ()> { Ok(()) }
/// #     fn run_with_rows(&mut self, _: impl FnMut(&()) -> Result<(), ()>) -> Result<(), ()> { Ok(()) }
/// # }
/// let conn = Conn; // a connection with `Dialect = Common`
/// let start = eaux_sql_builder::common::delete(&conn);
/// ```
///
/// It cannot start the turso builders:
///
/// ```compile_fail
/// # use std::num::NonZeroUsize;
/// # use eaux_sql_builder::{Common, Connection, Prepared, Sql, Value};
/// # struct Conn;
/// # struct Stmt;
/// # impl Connection for Conn {
/// #     type Dialect = Common;
/// #     type Error = ();
/// #     type Prepared<'c> = Stmt;
/// #     fn prepare(&self, _: &Sql) -> Result<Stmt, ()> { Ok(Stmt) }
/// # }
/// # impl Prepared for Stmt {
/// #     type Error = ();
/// #     type Row = ();
/// #     fn bind(&mut self, _: NonZeroUsize, _: Value) -> Result<(), ()> { Ok(()) }
/// #     fn run(&mut self) -> Result<(), ()> { Ok(()) }
/// #     fn run_with_rows(&mut self, _: impl FnMut(&()) -> Result<(), ()>) -> Result<(), ()> { Ok(()) }
/// # }
/// let conn = Conn; // a connection with `Dialect = Common`
/// let start = eaux_sql_builder::turso::delete(&conn);
/// ```
pub trait Slot<D: Dialect>: sealed::Sealed {}

impl sealed::Sealed for Detached {}
impl<D: Dialect> Slot<D> for Detached {}

impl<C: Connection> sealed::Sealed for &C {}
impl<D: Dialect, C: Connection> Slot<D> for &C where C::Dialect: Accepts<D> {}
