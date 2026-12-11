use std::marker::PhantomData;

use crate::dialect::Turso;
use crate::expr::Expr;
use crate::ident::Ident;
use crate::render::{Render, Renderer};
use crate::select::{Query, QueryAst};
use crate::state::insert::{
    CanResolve, CanReturn, Resolved, Returning, Sourced, UpsertFiltered, Upserting,
};
use crate::statement::{non_empty, terminals};

/// An `INSERT` that waits for its column list.
#[derive(Debug, Clone)]
pub struct InsertStart<D, C> {
    conn: C,
    or_replace: bool,
    table: Ident,
    marker: PhantomData<fn() -> D>,
}

impl<D, C> InsertStart<D, C> {
    pub(crate) fn new(conn: C, table: impl Into<Ident>) -> Self {
        InsertStart {
            conn,
            or_replace: false,
            table: table.into(),
            marker: PhantomData,
        }
    }

    /// The columns that the insert writes. The array's length must match the length of the
    /// array that [`values`](InsertColumns::values) takes, or the code does not compile.
    pub fn columns<const N: usize>(self, columns: [Ident; N]) -> InsertColumns<D, C, N> {
        const { non_empty::<N>() };
        InsertColumns {
            start: self,
            columns,
        }
    }
}

impl<C> InsertStart<Turso, C> {
    /// Makes the statement an `INSERT OR REPLACE`, which only turso has.
    ///
    /// ```
    /// use eaux_sql_builder::{Detached, ident, turso};
    /// let start = turso::insert_into(Detached, ident!("t")).or_replace();
    /// ```
    ///
    /// The common builder does not have the method:
    ///
    /// ```compile_fail
    /// use eaux_sql_builder::{Detached, common, ident};
    /// let start = common::insert_into(Detached, ident!("t")).or_replace();
    /// ```
    pub fn or_replace(mut self) -> Self {
        self.or_replace = true;
        self
    }
}

/// An `INSERT` that has its `N` columns and waits for its rows.
///
/// ```
/// use eaux_sql_builder::{Detached, common, ident, val};
/// let insert = common::insert_into(Detached, ident!("t"))
///     .columns([ident!("a"), ident!("b")])
///     .values([val(1), val(2)]);
/// ```
///
/// Two columns and one value do not compile:
///
/// ```compile_fail
/// use eaux_sql_builder::{Detached, common, ident, val};
/// let insert = common::insert_into(Detached, ident!("t"))
///     .columns([ident!("a"), ident!("b")])
///     .values([val(1)]);
/// ```
#[derive(Debug, Clone)]
pub struct InsertColumns<D, C, const N: usize> {
    start: InsertStart<D, C>,
    columns: [Ident; N],
}

impl<D, C, const N: usize> InsertColumns<D, C, N> {
    fn source(self, source: InsertSource) -> Insert<D, C, Sourced> {
        Insert {
            conn: self.start.conn,
            ast: InsertAst {
                or_replace: self.start.or_replace,
                table: self.start.table,
                columns: self.columns.into(),
                source,
                conflict: None,
                returning: Vec::new(),
            },
            marker: PhantomData,
        }
    }

    /// `VALUES (values)`: one row, with one value for each column.
    pub fn values(self, values: [impl Into<Expr>; N]) -> Insert<D, C, Sourced> {
        self.source(InsertSource::Values(
            values.into_iter().map(Into::into).collect(),
        ))
    }

    /// Inserts the rows that `query` returns. The compiler does not check that the query
    /// returns `N` columns; the database does, when it prepares the statement.
    ///
    /// If the statement also gets an `ON CONFLICT`, the builder writes `WHERE true` after the
    /// query when the query ends in its `FROM` clause, that is, when its last `SELECT` has a
    /// `FROM` and no `WHERE`, and the query has no `ORDER BY` and no `LIMIT`. Without it
    /// SQLite's parser reads the `ON` as the start of a join condition and refuses the
    /// statement.
    pub fn select(self, query: impl Into<Query>) -> Insert<D, C, Sourced> {
        self.source(InsertSource::Query(Box::new(query.into().0)))
    }
}

#[derive(Debug, Clone)]
enum InsertSource {
    Values(Vec<Expr>),
    Query(Box<QueryAst>),
}

#[derive(Debug, Clone)]
enum ConflictAction {
    Nothing,
    Update {
        sets: Vec<(Ident, Expr)>,
        filter: Option<Expr>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct InsertAst {
    or_replace: bool,
    table: Ident,
    columns: Vec<Ident>,
    source: InsertSource,
    conflict: Option<(Vec<Ident>, ConflictAction)>,
    returning: Vec<Expr>,
}

/// An `INSERT`. See [`state::insert`](crate::state::insert) for the states.
#[derive(Debug, Clone)]
pub struct Insert<D, C, S> {
    conn: C,
    ast: InsertAst,
    marker: PhantomData<fn() -> (D, S)>,
}

impl<D, C, S> Insert<D, C, S> {
    fn state<T>(self) -> Insert<D, C, T> {
        Insert {
            conn: self.conn,
            ast: self.ast,
            marker: PhantomData,
        }
    }
}

impl<D, C, S: CanResolve> Insert<D, C, S> {
    /// `ON CONFLICT (columns)`. The next call says what to do on a conflict.
    pub fn on_conflict<const N: usize>(self, columns: [Ident; N]) -> OnConflict<D, C> {
        const { non_empty::<N>() };
        OnConflict {
            insert: self.state(),
            target: columns.into(),
        }
    }
}

/// An `INSERT` that has `ON CONFLICT (columns)` and waits for the action.
#[derive(Debug, Clone)]
pub struct OnConflict<D, C> {
    insert: Insert<D, C, Sourced>,
    target: Vec<Ident>,
}

impl<D, C> OnConflict<D, C> {
    /// `DO NOTHING`
    pub fn do_nothing(mut self) -> Insert<D, C, Resolved> {
        self.insert.ast.conflict = Some((self.target, ConflictAction::Nothing));
        self.insert.state()
    }

    /// `DO UPDATE SET column = value`. [`excluded`](crate::excluded) names the value that the
    /// insert tried to write.
    pub fn do_update_set(
        mut self,
        column: impl Into<Ident>,
        value: impl Into<Expr>,
    ) -> Insert<D, C, Upserting> {
        self.insert.ast.conflict = Some((
            self.target,
            ConflictAction::Update {
                sets: vec![(column.into(), value.into())],
                filter: None,
            },
        ));
        self.insert.state()
    }
}

impl<D, C> Insert<D, C, Upserting> {
    /// Adds `column = value` to the `SET` list of the `DO UPDATE`.
    pub fn set(mut self, column: impl Into<Ident>, value: impl Into<Expr>) -> Self {
        let Some((_, ConflictAction::Update { sets, .. })) = &mut self.ast.conflict else {
            unreachable!("only `do_update_set` makes the state `Upserting`");
        };
        sets.push((column.into(), value.into()));
        self
    }

    /// `WHERE condition` on the `DO UPDATE`: a row that conflicts is updated only if the
    /// condition holds.
    pub fn where_(mut self, condition: impl Into<Expr>) -> Insert<D, C, UpsertFiltered> {
        let Some((_, ConflictAction::Update { filter, .. })) = &mut self.ast.conflict else {
            unreachable!("only `do_update_set` makes the state `Upserting`");
        };
        *filter = Some(condition.into());
        self.state()
    }
}

impl<D, C, S: CanReturn> Insert<D, C, S> {
    /// `RETURNING columns`. The statement then returns one row for each row that it wrote.
    pub fn returning<const N: usize>(
        mut self,
        columns: [impl Into<Expr>; N],
    ) -> Insert<D, C, Returning> {
        const { non_empty::<N>() };
        self.ast.returning = columns.into_iter().map(Into::into).collect();
        self.state()
    }
}

terminals!(Insert);

impl Render for InsertAst {
    fn render(&self, out: &mut Renderer) {
        out.push(if self.or_replace {
            "INSERT OR REPLACE INTO "
        } else {
            "INSERT INTO "
        });
        out.ident(&self.table);
        out.push(" (");
        out.idents(&self.columns);
        out.push(") ");
        match &self.source {
            InsertSource::Values(values) => {
                out.push("VALUES (");
                out.exprs(values);
                out.push(")");
            }
            InsertSource::Query(query) => {
                query.render(out);
                // After a select that ends in its `FROM` clause, a parser reads the `ON` of
                // `ON CONFLICT` as the start of a join condition. SQLite's documentation asks
                // for a `WHERE` clause in that place, even if it is only `WHERE true`.
                if self.conflict.is_some() && query.ends_in_from() {
                    out.push(" WHERE true");
                }
            }
        }
        if let Some((target, action)) = &self.conflict {
            out.push(" ON CONFLICT (");
            out.idents(target);
            match action {
                ConflictAction::Nothing => out.push(") DO NOTHING"),
                ConflictAction::Update { sets, filter } => {
                    out.push(") DO UPDATE SET ");
                    out.sets(sets);
                    out.where_clause(filter.as_ref());
                }
            }
        }
        out.returning(&self.returning);
    }
}
