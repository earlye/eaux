mod sealed {
    pub trait Sealed {}
}

/// A marker for the SQL that one database accepts. It is the first type parameter of every
/// builder type, so `Insert<Common, ..>` and `Insert<Turso, ..>` are different types.
///
/// The trait is sealed. A new database is added in this crate: a marker type, its [`Accepts`]
/// implementations, an entry module like [`turso`](crate::turso), and `impl` blocks for the
/// builder methods that only that database has.
pub trait Dialect: sealed::Sealed + 'static {}

/// The SQL that every supported database accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Common;

/// The SQL that turso accepts: everything in [`Common`], and `INSERT OR REPLACE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turso;

impl sealed::Sealed for Common {}
impl sealed::Sealed for Turso {}
impl Dialect for Common {}
impl Dialect for Turso {}

/// Implemented for the dialect of a connection, for each dialect of statement that the
/// connection can run. A turso connection accepts [`Common`] and [`Turso`] statements.
pub trait Accepts<D: Dialect>: Dialect {}

impl Accepts<Common> for Common {}
impl Accepts<Common> for Turso {}
impl Accepts<Turso> for Turso {}
