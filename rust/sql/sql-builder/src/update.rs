use std::marker::PhantomData;

use crate::delete::render_returning;
use crate::expr::Expr;
use crate::ident::Ident;
use crate::render::{Render, Renderer};
use crate::state::write::{CanReturn, Filtered, Returning, Unfiltered};
use crate::statement::{non_empty, terminals};

/// An `UPDATE` that waits for its first assignment.
#[derive(Debug, Clone)]
pub struct UpdateStart<D, C> {
    conn: C,
    table: Ident,
    marker: PhantomData<fn() -> D>,
}

impl<D, C> UpdateStart<D, C> {
    pub(crate) fn new(conn: C, table: impl Into<Ident>) -> Self {
        UpdateStart {
            conn,
            table: table.into(),
            marker: PhantomData,
        }
    }

    /// `SET column = value`
    pub fn set(self, column: impl Into<Ident>, value: impl Into<Expr>) -> Update<D, C, Unfiltered> {
        Update {
            conn: self.conn,
            ast: UpdateAst {
                table: self.table,
                sets: vec![(column.into(), value.into())],
                filter: None,
                returning: Vec::new(),
            },
            marker: PhantomData,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct UpdateAst {
    table: Ident,
    sets: Vec<(Ident, Expr)>,
    filter: Option<Expr>,
    returning: Vec<Expr>,
}

/// An `UPDATE`. See [`state::write`](crate::state::write) for the states.
#[derive(Debug, Clone)]
pub struct Update<D, C, S> {
    conn: C,
    ast: UpdateAst,
    marker: PhantomData<fn() -> (D, S)>,
}

impl<D, C, S> Update<D, C, S> {
    fn state<T>(self) -> Update<D, C, T> {
        Update {
            conn: self.conn,
            ast: self.ast,
            marker: PhantomData,
        }
    }
}

impl<D, C> Update<D, C, Unfiltered> {
    /// Adds `column = value` to the `SET` list.
    pub fn set(mut self, column: impl Into<Ident>, value: impl Into<Expr>) -> Self {
        self.ast.sets.push((column.into(), value.into()));
        self
    }

    /// `WHERE condition`
    pub fn where_(mut self, condition: impl Into<Expr>) -> Update<D, C, Filtered> {
        self.ast.filter = Some(condition.into());
        self.state()
    }
}

impl<D, C, S: CanReturn> Update<D, C, S> {
    /// `RETURNING columns`. The statement then returns one row for each row that it changed.
    pub fn returning<const N: usize>(
        mut self,
        columns: [impl Into<Expr>; N],
    ) -> Update<D, C, Returning> {
        const { non_empty::<N>() };
        self.ast.returning = columns.into_iter().map(Into::into).collect();
        self.state()
    }
}

terminals!(Update);

pub(crate) fn render_sets(out: &mut Renderer, sets: &[(Ident, Expr)]) {
    out.list(sets, |out, (column, value)| {
        out.ident(column);
        out.push(" = ");
        out.expr(value);
    });
}

impl Render for UpdateAst {
    fn render(&self, out: &mut Renderer) {
        out.push("UPDATE ");
        out.ident(&self.table);
        out.push(" SET ");
        render_sets(out, &self.sets);
        if let Some(filter) = &self.filter {
            out.push(" WHERE ");
            out.expr(filter);
        }
        render_returning(out, &self.returning);
    }
}
