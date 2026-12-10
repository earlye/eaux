use std::fmt;
use std::marker::PhantomData;
use std::num::NonZeroUsize;

use crate::connection::{Connection, Prepared};
use crate::dialect::{Accepts, Dialect};
use crate::render::{Render, finish};
use crate::state::{NoRows, RowMode, Rows};
use crate::value::Value;

/// The text of one statement, as a builder rendered it.
///
/// Only this crate can make an `Sql`. The text is one statement, and never transaction control.
/// No function of the crate turns a string into an `Sql`, so this does not compile:
///
/// ```compile_fail
/// let sql = eaux_sql_builder::Sql("COMMIT".to_owned());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sql(String);

impl Sql {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sql {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A finished statement of dialect `D`: its text and the values of its parameters, in the order
/// of their placeholder numbers. `R` is [`Rows`] or [`NoRows`].
///
/// A statement holds no connection, so a host can keep a list of them, look at their text, and
/// run them later.
#[derive(Debug, Clone)]
pub struct Statement<D, R> {
    sql: Sql,
    params: Vec<Value>,
    marker: PhantomData<fn() -> (D, R)>,
}

impl<D: Dialect, R: RowMode> Statement<D, R> {
    pub(crate) fn render(ast: impl Render) -> Self {
        let (sql, params) = finish(ast);
        Self {
            sql: Sql(sql),
            params,
            marker: PhantomData,
        }
    }

    pub fn sql(&self) -> &Sql {
        &self.sql
    }

    /// The value of parameter `?N` is at index `N - 1`.
    pub fn params(&self) -> &[Value] {
        &self.params
    }

    /// Prepares the statement on `conn`. Nothing is bound and nothing runs until the caller
    /// asks the result to run, so preparing alone is a way to check a statement against the
    /// database.
    pub fn prepare<C>(self, conn: &C) -> Result<PreparedStatement<'_, C, R>, C::Error>
    where
        C: Connection,
        C::Dialect: Accepts<D>,
    {
        Ok(PreparedStatement {
            inner: conn.prepare(&self.sql)?,
            params: self.params,
            marker: PhantomData,
        })
    }
}

/// A statement that the host's connection has prepared, with the values that it will bind.
///
/// It holds the host's [`Connection::Prepared`], which may borrow the connection. Here the
/// host's prepared statement holds a reference to the connection:
///
/// ```
/// # use std::num::NonZeroUsize;
/// # use eaux_sql_builder::{Common, Connection, Prepared, Sql, Value};
/// # struct Conn;
/// # struct Stmt<'c>(&'c Conn);
/// # impl Connection for Conn {
/// #     type Dialect = Common;
/// #     type Error = ();
/// #     type Prepared<'c> = Stmt<'c>;
/// #     fn prepare<'c>(&'c self, _: &Sql) -> Result<Stmt<'c>, ()> { Ok(Stmt(self)) }
/// # }
/// # impl Prepared for Stmt<'_> {
/// #     type Error = ();
/// #     type Row = ();
/// #     fn bind(&mut self, _: NonZeroUsize, _: Value) -> Result<(), ()> { Ok(()) }
/// #     fn run(&mut self) -> Result<(), ()> { Ok(()) }
/// #     fn run_with_rows(&mut self, _: impl FnMut(&()) -> Result<(), ()>) -> Result<(), ()> { Ok(()) }
/// # }
/// use eaux_sql_builder::{common, ident};
/// let conn = Conn; // `Conn::Prepared<'c>` holds a `&'c Conn`
/// let prepared = common::delete(&conn).from(ident!("t")).prepare().unwrap();
/// prepared.execute().unwrap();
/// ```
///
/// So the connection cannot be dropped, or a guard around it released, while the prepared
/// statement is still in use. This does not compile:
///
/// ```compile_fail
/// # use std::num::NonZeroUsize;
/// # use eaux_sql_builder::{Common, Connection, Prepared, Sql, Value};
/// # struct Conn;
/// # struct Stmt<'c>(&'c Conn);
/// # impl Connection for Conn {
/// #     type Dialect = Common;
/// #     type Error = ();
/// #     type Prepared<'c> = Stmt<'c>;
/// #     fn prepare<'c>(&'c self, _: &Sql) -> Result<Stmt<'c>, ()> { Ok(Stmt(self)) }
/// # }
/// # impl Prepared for Stmt<'_> {
/// #     type Error = ();
/// #     type Row = ();
/// #     fn bind(&mut self, _: NonZeroUsize, _: Value) -> Result<(), ()> { Ok(()) }
/// #     fn run(&mut self) -> Result<(), ()> { Ok(()) }
/// #     fn run_with_rows(&mut self, _: impl FnMut(&()) -> Result<(), ()>) -> Result<(), ()> { Ok(()) }
/// # }
/// use eaux_sql_builder::{common, ident};
/// let conn = Conn; // `Conn::Prepared<'c>` holds a `&'c Conn`
/// let prepared = common::delete(&conn).from(ident!("t")).prepare().unwrap();
/// drop(conn);
/// prepared.execute().unwrap();
/// ```
pub struct PreparedStatement<'c, C: Connection + 'c, R> {
    inner: C::Prepared<'c>,
    params: Vec<Value>,
    marker: PhantomData<fn() -> R>,
}

impl<'c, C: Connection + 'c, R: RowMode> PreparedStatement<'c, C, R> {
    /// The value of parameter `?N` is at index `N - 1`.
    pub fn params(&self) -> &[Value] {
        &self.params
    }

    /// The host's prepared statement, with nothing bound yet, and the values to bind.
    pub fn into_parts(self) -> (C::Prepared<'c>, Vec<Value>) {
        (self.inner, self.params)
    }

    fn bind(self) -> Result<C::Prepared<'c>, C::Error> {
        let mut inner = self.inner;
        for (i, value) in self.params.into_iter().enumerate() {
            inner.bind(NonZeroUsize::MIN.saturating_add(i), value)?;
        }
        Ok(inner)
    }
}

impl<'c, C: Connection + 'c> PreparedStatement<'c, C, NoRows> {
    /// Binds every parameter and runs the statement.
    pub fn execute(self) -> Result<(), C::Error> {
        self.bind()?.run()
    }
}

impl<'c, C: Connection + 'c> PreparedStatement<'c, C, Rows> {
    /// Binds every parameter, runs the statement, and calls `on_row` for each row.
    pub fn query(
        self,
        on_row: impl FnMut(&<C::Prepared<'c> as Prepared>::Row) -> Result<(), C::Error>,
    ) -> Result<(), C::Error> {
        self.bind()?.run_with_rows(on_row)
    }
}

/// Fails the build when a list that is passed as an array is empty.
pub(crate) const fn non_empty<const N: usize>() {
    assert!(N > 0, "the list must not be empty");
}

/// The methods that end a builder whose third type parameter is its state; any extra
/// identifiers name type parameters that come after the state.
macro_rules! terminals {
    ($builder:ident $(, $extra:ident)*) => {
        impl<D: $crate::Dialect, C, S: $crate::state::Complete $(, $extra)*> $builder<D, C, S $(, $extra)*> {
            /// Finishes the statement without a connection.
            pub fn build(self) -> $crate::Statement<D, S::Rows> {
                $crate::Statement::render(self.ast)
            }
        }

        impl<D: $crate::Dialect, S: $crate::state::Complete $(, $extra)*> $builder<D, $crate::Detached, S $(, $extra)*> {
            /// Finishes the statement and prepares it on `conn`.
            pub fn prepare<C>(
                self,
                conn: &C,
            ) -> Result<$crate::PreparedStatement<'_, C, S::Rows>, C::Error>
            where
                C: $crate::Connection,
                C::Dialect: $crate::Accepts<D>,
            {
                self.build().prepare(conn)
            }
        }

        impl<'c, D: $crate::Dialect, C, S: $crate::state::Complete $(, $extra)*> $builder<D, &'c C, S $(, $extra)*>
        where
            C: $crate::Connection,
            C::Dialect: $crate::Accepts<D>,
        {
            /// Finishes the statement and prepares it on the connection that started it.
            pub fn prepare(self) -> Result<$crate::PreparedStatement<'c, C, S::Rows>, C::Error> {
                let conn = self.conn;
                $crate::Statement::<D, S::Rows>::render(self.ast).prepare(conn)
            }
        }

        impl<'c, D: $crate::Dialect, C, S $(, $extra)*> $builder<D, &'c C, S $(, $extra)*>
        where
            C: $crate::Connection,
            C::Dialect: $crate::Accepts<D>,
            S: $crate::state::Complete<Rows = $crate::state::NoRows>,
        {
            /// Prepares the statement, binds its parameters and runs it.
            pub fn execute(self) -> Result<(), C::Error> {
                self.prepare()?.execute()
            }
        }

        impl<'c, D: $crate::Dialect, C, S $(, $extra)*> $builder<D, &'c C, S $(, $extra)*>
        where
            C: $crate::Connection,
            C::Dialect: $crate::Accepts<D>,
            S: $crate::state::Complete<Rows = $crate::state::Rows>,
        {
            /// Prepares the statement, binds its parameters, runs it, and calls `on_row` for
            /// each row.
            pub fn query(
                self,
                on_row: impl FnMut(
                    &<C::Prepared<'c> as $crate::Prepared>::Row,
                ) -> Result<(), C::Error>,
            ) -> Result<(), C::Error> {
                self.prepare()?.query(on_row)
            }
        }
    };
}

pub(crate) use terminals;
