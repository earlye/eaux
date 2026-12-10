use std::marker::PhantomData;

use crate::connection::Detached;
use crate::delete::DeleteStart;
use crate::expr::{Expr, OrderTerm};
use crate::ident::Ident;
use crate::render::{Render, Renderer};
use crate::state::select::{
    CanLimit, CanOrder, CanUnion, Combined, Filtered, HasWith, Limited, NoWith, Ordered, Projected,
    Sourced,
};
use crate::statement::{non_empty, terminals};

/// A table in a `FROM` or a `JOIN`, with an optional alias. An [`Ident`] converts into a table
/// with no alias, and [`Ident::alias`] makes one with an alias.
#[derive(Debug, Clone)]
pub struct Table {
    pub(crate) name: Ident,
    pub(crate) alias: Option<Ident>,
}

impl From<Ident> for Table {
    fn from(name: Ident) -> Self {
        Table { name, alias: None }
    }
}

impl From<&Ident> for Table {
    fn from(name: &Ident) -> Self {
        name.clone().into()
    }
}

/// What a `FROM` reads: a table, or a subselect in parentheses.
#[derive(Debug, Clone)]
pub struct Source(SourceKind);

#[derive(Debug, Clone)]
enum SourceKind {
    Table(Table),
    Query(Box<QueryAst>),
}

impl From<Table> for Source {
    fn from(table: Table) -> Self {
        Source(SourceKind::Table(table))
    }
}

impl From<Ident> for Source {
    fn from(name: Ident) -> Self {
        Table::from(name).into()
    }
}

impl From<&Ident> for Source {
    fn from(name: &Ident) -> Self {
        Table::from(name).into()
    }
}

impl From<Query> for Source {
    fn from(query: Query) -> Self {
        Source(SourceKind::Query(Box::new(query.0)))
    }
}

impl<D, S, W> From<Select<D, Detached, S, W>> for Source {
    fn from(select: Select<D, Detached, S, W>) -> Self {
        Query::from(select).into()
    }
}

#[derive(Debug, Clone)]
struct Join {
    left: bool,
    table: Table,
    on: Expr,
}

#[derive(Debug, Clone)]
struct Core {
    columns: Vec<Expr>,
    from: Option<Source>,
    joins: Vec<Join>,
    filter: Option<Expr>,
}

#[derive(Debug, Clone)]
pub(crate) struct WithAst {
    recursive: bool,
    ctes: Vec<Cte>,
}

#[derive(Debug, Clone)]
pub(crate) struct QueryAst {
    with: Option<WithAst>,
    first: Core,
    unions: Vec<Core>,
    order_by: Vec<OrderTerm>,
    limit: Option<Expr>,
}

impl QueryAst {
    fn new<const N: usize>(with: Option<WithAst>, columns: [impl Into<Expr>; N]) -> Self {
        QueryAst {
            with,
            first: Core {
                columns: columns.into_iter().map(Into::into).collect(),
                from: None,
                joins: Vec::new(),
                filter: None,
            },
            unions: Vec::new(),
            order_by: Vec::new(),
            limit: None,
        }
    }

    fn last_core(&mut self) -> &mut Core {
        self.unions.last_mut().unwrap_or(&mut self.first)
    }

    /// Whether the text of the query ends in a `FROM` clause: its last select has a `FROM` and
    /// no `WHERE`, and the query has no `ORDER BY` and no `LIMIT`.
    pub(crate) fn ends_in_from(&self) -> bool {
        let last = self.unions.last().unwrap_or(&self.first);
        last.from.is_some()
            && last.filter.is_none()
            && self.order_by.is_empty()
            && self.limit.is_none()
    }
}

/// A select that is used as a part of another statement: a subselect, the body of a common
/// table expression, or the source of an `INSERT ... SELECT`.
///
/// A [`Select`] that was started with [`Detached`] converts into a `Query`. A `Query` can be
/// cloned into more than one statement. A parameter in it stays one parameter within each
/// statement that uses it.
#[derive(Debug, Clone)]
pub struct Query(pub(crate) QueryAst);

impl<D, S, W> From<Select<D, Detached, S, W>> for Query {
    fn from(select: Select<D, Detached, S, W>) -> Self {
        Query(select.ast)
    }
}

/// A common table expression: `name(columns) AS (query)`.
#[derive(Debug, Clone)]
pub struct Cte {
    name: Ident,
    columns: Vec<Ident>,
    query: QueryAst,
}

impl Cte {
    pub fn new<const N: usize>(
        name: impl Into<Ident>,
        columns: [Ident; N],
        query: impl Into<Query>,
    ) -> Self {
        const { non_empty::<N>() };
        Cte {
            name: name.into(),
            columns: columns.into(),
            query: query.into().0,
        }
    }
}

/// A `WITH` clause that waits for its statement.
#[derive(Debug, Clone)]
pub struct With<D, C> {
    conn: C,
    ast: WithAst,
    marker: PhantomData<fn() -> D>,
}

impl<D, C> With<D, C> {
    pub(crate) fn new(conn: C, recursive: bool, cte: Cte) -> Self {
        With {
            conn,
            ast: WithAst {
                recursive,
                ctes: vec![cte],
            },
            marker: PhantomData,
        }
    }

    /// Adds another common table expression to the clause.
    pub fn and(mut self, cte: Cte) -> Self {
        self.ast.ctes.push(cte);
        self
    }

    /// `WITH ... SELECT columns`. The type of the select records that it has a `WITH` clause,
    /// so it cannot be the right-hand side of a [`union`](Select::union).
    pub fn select<const N: usize>(
        self,
        columns: [impl Into<Expr>; N],
    ) -> Select<D, C, Projected, HasWith> {
        const { non_empty::<N>() };
        Select {
            conn: self.conn,
            ast: QueryAst::new(Some(self.ast), columns),
            marker: PhantomData,
        }
    }

    /// `WITH ... DELETE`
    pub fn delete(self) -> DeleteStart<D, C> {
        DeleteStart::new(self.conn, Some(self.ast))
    }
}

/// A `SELECT`. The state `S` records the clauses that it has so far; see
/// [`state::select`](crate::state::select).
///
/// ```
/// use eaux_sql_builder::{Detached, col, common, ident};
/// let select = common::select(Detached, [ident!("a")])
///     .from(ident!("t"))
///     .where_(col(ident!("a")).is_null());
/// ```
///
/// A second `WHERE` does not compile:
///
/// ```compile_fail
/// use eaux_sql_builder::{Detached, col, common, ident};
/// let select = common::select(Detached, [ident!("a")])
///     .from(ident!("t"))
///     .where_(col(ident!("a")).is_null())
///     .where_(col(ident!("a")).is_null());
/// ```
///
/// The last type parameter, `W`, records whether the select has a `WITH` clause in front:
/// [`NoWith`] for a select from the `select` entry point, and [`HasWith`] for one from
/// [`With::select`].
#[derive(Debug, Clone)]
pub struct Select<D, C, S, W = NoWith> {
    conn: C,
    ast: QueryAst,
    marker: Marker<D, S, W>,
}

type Marker<D, S, W> = PhantomData<fn() -> (D, S, W)>;

impl<D, C, S, W> Select<D, C, S, W> {
    fn state<T>(self) -> Select<D, C, T, W> {
        Select {
            conn: self.conn,
            ast: self.ast,
            marker: PhantomData,
        }
    }
}

impl<D, C> Select<D, C, Projected> {
    pub(crate) fn new<const N: usize>(conn: C, columns: [impl Into<Expr>; N]) -> Self {
        const { non_empty::<N>() };
        Select {
            conn,
            ast: QueryAst::new(None, columns),
            marker: PhantomData,
        }
    }
}

impl<D, C, W> Select<D, C, Projected, W> {
    /// Adds one more entry to the select list, for a list whose length is known only at run
    /// time.
    pub fn column(mut self, column: impl Into<Expr>) -> Self {
        self.ast.last_core().columns.push(column.into());
        self
    }

    /// `FROM source`
    pub fn from(mut self, source: impl Into<Source>) -> Select<D, C, Sourced, W> {
        self.ast.last_core().from = Some(source.into());
        self.state()
    }
}

impl<D, C, W> Select<D, C, Sourced, W> {
    fn add_join(mut self, left: bool, table: impl Into<Table>, on: impl Into<Expr>) -> Self {
        self.ast.last_core().joins.push(Join {
            left,
            table: table.into(),
            on: on.into(),
        });
        self
    }

    /// `JOIN table ON on`
    pub fn join(self, table: impl Into<Table>, on: impl Into<Expr>) -> Self {
        self.add_join(false, table, on)
    }

    /// `LEFT JOIN table ON on`
    pub fn left_join(self, table: impl Into<Table>, on: impl Into<Expr>) -> Self {
        self.add_join(true, table, on)
    }

    /// `WHERE condition`
    pub fn where_(self, condition: impl Into<Expr>) -> Select<D, C, Filtered, W> {
        self.where_opt(Some(condition))
    }

    /// `WHERE condition` if `condition` is set, and no `WHERE` clause if it is not.
    pub fn where_opt(mut self, condition: Option<impl Into<Expr>>) -> Select<D, C, Filtered, W> {
        self.ast.last_core().filter = condition.map(Into::into);
        self.state()
    }
}

impl<D, C, S: CanUnion, W> Select<D, C, S, W> {
    /// `UNION other`. Rows that are equal are returned once.
    ///
    /// A `WITH` clause belongs in front of the whole union, so it goes on the left-hand side:
    ///
    /// ```
    /// use eaux_sql_builder::{Cte, Detached, common, ident, int_literal};
    /// let cte = Cte::new(
    ///     ident!("c"),
    ///     [ident!("a")],
    ///     common::select(Detached, [int_literal(1)]),
    /// );
    /// let union = common::with(Detached, cte)
    ///     .select([ident!("a")])
    ///     .from(ident!("c"))
    ///     .union(common::select(Detached, [ident!("a")]).from(ident!("t")));
    /// ```
    ///
    /// A select that has its own `WITH` clause cannot be the right-hand side. This does not
    /// compile:
    ///
    /// ```compile_fail
    /// use eaux_sql_builder::{Cte, Detached, common, ident, int_literal};
    /// let cte = Cte::new(
    ///     ident!("c"),
    ///     [ident!("a")],
    ///     common::select(Detached, [int_literal(1)]),
    /// );
    /// let union = common::select(Detached, [ident!("a")])
    ///     .from(ident!("t"))
    ///     .union(common::with(Detached, cte).select([ident!("a")]).from(ident!("c")));
    /// ```
    pub fn union<D2, S2: CanUnion>(
        mut self,
        other: Select<D2, Detached, S2, NoWith>,
    ) -> Select<D, C, Combined, W> {
        self.ast.unions.push(other.ast.first);
        self.state()
    }
}

impl<D, C, W> Select<D, C, Combined, W> {
    /// `UNION other`. Rows that are equal are returned once. As with the first `union`, `other`
    /// cannot have a `WITH` clause of its own.
    pub fn union<D2, S2: CanUnion>(mut self, other: Select<D2, Detached, S2, NoWith>) -> Self {
        self.ast.unions.push(other.ast.first);
        self
    }
}

impl<D, C, S: CanOrder, W> Select<D, C, S, W> {
    /// `ORDER BY terms`
    pub fn order_by<const N: usize>(
        mut self,
        terms: [impl Into<OrderTerm>; N],
    ) -> Select<D, C, Ordered, W> {
        const { non_empty::<N>() };
        self.ast.order_by = terms.into_iter().map(Into::into).collect();
        self.state()
    }
}

impl<D, C, S: CanLimit, W> Select<D, C, S, W> {
    /// `LIMIT count`. Pass [`val`](crate::val) to bind the count, or
    /// [`int_literal`](crate::int_literal) to write it into the text.
    pub fn limit(self, count: impl Into<Expr>) -> Select<D, C, Limited, W> {
        self.limit_opt(Some(count))
    }

    /// `LIMIT count` if `count` is set, and no `LIMIT` clause if it is not.
    pub fn limit_opt(mut self, count: Option<impl Into<Expr>>) -> Select<D, C, Limited, W> {
        self.ast.limit = count.map(Into::into);
        self.state()
    }
}

terminals!(Select, W);

impl Render for WithAst {
    fn render(&self, out: &mut Renderer) {
        out.push(if self.recursive {
            "WITH RECURSIVE "
        } else {
            "WITH "
        });
        out.list(&self.ctes, |out, cte| {
            out.ident(&cte.name);
            out.push("(");
            out.idents(&cte.columns);
            out.push(") AS (");
            cte.query.render(out);
            out.push(")");
        });
        out.push(" ");
    }
}

fn render_table(out: &mut Renderer, table: &Table) {
    out.ident(&table.name);
    if let Some(alias) = &table.alias {
        out.push(" AS ");
        out.ident(alias);
    }
}

impl Render for Core {
    fn render(&self, out: &mut Renderer) {
        out.push("SELECT ");
        out.exprs(&self.columns);
        if let Some(source) = &self.from {
            out.push(" FROM ");
            match &source.0 {
                SourceKind::Table(table) => render_table(out, table),
                SourceKind::Query(query) => {
                    out.push("(");
                    query.render(out);
                    out.push(")");
                }
            }
        }
        for join in &self.joins {
            out.push(if join.left { " LEFT JOIN " } else { " JOIN " });
            render_table(out, &join.table);
            out.push(" ON ");
            out.expr(&join.on);
        }
        out.where_clause(self.filter.as_ref());
    }
}

impl Render for QueryAst {
    fn render(&self, out: &mut Renderer) {
        if let Some(with) = &self.with {
            with.render(out);
        }
        self.first.render(out);
        for core in &self.unions {
            out.push(" UNION ");
            core.render(out);
        }
        if !self.order_by.is_empty() {
            out.push(" ORDER BY ");
            out.order_by(&self.order_by);
        }
        if let Some(limit) = &self.limit {
            out.push(" LIMIT ");
            out.expr(limit);
        }
    }
}
