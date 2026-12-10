use std::marker::PhantomData;

use crate::expr::Expr;
use crate::ident::Ident;
use crate::render::{Render, Renderer};
use crate::select::WithAst;
use crate::state::write::{CanReturn, Filtered, Returning, Unfiltered};
use crate::statement::{non_empty, terminals};

/// A `DELETE` that waits for its table.
///
/// It is not a statement yet, so it has no `build`, `prepare` or `execute`:
///
/// ```
/// use eaux_sql_builder::{Detached, common, ident};
/// let statement = common::delete(Detached).from(ident!("t")).build();
/// assert_eq!(statement.sql().as_str(), "DELETE FROM \"t\"");
/// ```
///
/// ```compile_fail
/// use eaux_sql_builder::{Detached, common};
/// let statement = common::delete(Detached).build();
/// ```
#[derive(Debug, Clone)]
pub struct DeleteStart<D, C> {
    conn: C,
    with: Option<WithAst>,
    marker: PhantomData<fn() -> D>,
}

impl<D, C> DeleteStart<D, C> {
    pub(crate) fn new(conn: C, with: Option<WithAst>) -> Self {
        DeleteStart {
            conn,
            with,
            marker: PhantomData,
        }
    }

    /// `DELETE FROM table`
    pub fn from(self, table: impl Into<Ident>) -> Delete<D, C, Unfiltered> {
        Delete {
            conn: self.conn,
            ast: DeleteAst {
                with: self.with,
                table: table.into(),
                filter: None,
                returning: Vec::new(),
            },
            marker: PhantomData,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DeleteAst {
    with: Option<WithAst>,
    table: Ident,
    filter: Option<Expr>,
    returning: Vec<Expr>,
}

/// A `DELETE`. See [`state::write`](crate::state::write) for the states.
#[derive(Debug, Clone)]
pub struct Delete<D, C, S> {
    conn: C,
    ast: DeleteAst,
    marker: PhantomData<fn() -> (D, S)>,
}

impl<D, C, S> Delete<D, C, S> {
    fn state<T>(self) -> Delete<D, C, T> {
        Delete {
            conn: self.conn,
            ast: self.ast,
            marker: PhantomData,
        }
    }
}

impl<D, C> Delete<D, C, Unfiltered> {
    /// `WHERE condition`
    pub fn where_(mut self, condition: impl Into<Expr>) -> Delete<D, C, Filtered> {
        self.ast.filter = Some(condition.into());
        self.state()
    }
}

impl<D, C, S: CanReturn> Delete<D, C, S> {
    /// `RETURNING columns`. The statement then returns one row for each row that it deleted.
    pub fn returning<const N: usize>(
        mut self,
        columns: [impl Into<Expr>; N],
    ) -> Delete<D, C, Returning> {
        const { non_empty::<N>() };
        self.ast.returning = columns.into_iter().map(Into::into).collect();
        self.state()
    }
}

terminals!(Delete);

pub(crate) fn render_returning(out: &mut Renderer, returning: &[Expr]) {
    if !returning.is_empty() {
        out.push(" RETURNING ");
        out.exprs(returning);
    }
}

impl Render for DeleteAst {
    fn render(&self, out: &mut Renderer) {
        if let Some(with) = &self.with {
            with.render(out);
        }
        out.push("DELETE FROM ");
        out.ident(&self.table);
        if let Some(filter) = &self.filter {
            out.push(" WHERE ");
            out.expr(filter);
        }
        render_returning(out, &self.returning);
    }
}
