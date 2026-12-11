use std::marker::PhantomData;

use crate::ident::Ident;
use crate::render::{Render, Renderer};
use crate::state::ddl::{Columns, Keyed, Ready};
use crate::statement::{non_empty, terminals};

/// The type of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColumnType {
    Integer,
    Real,
    Text,
    Blob,
}

/// `REFERENCES table (column)`, for [`Column::references`].
#[derive(Debug, Clone)]
pub struct References {
    table: Ident,
    column: Ident,
    on_delete_cascade: bool,
}

impl References {
    pub fn new(table: impl Into<Ident>, column: impl Into<Ident>) -> Self {
        References {
            table: table.into(),
            column: column.into(),
            on_delete_cascade: false,
        }
    }

    /// `ON DELETE CASCADE`
    pub fn on_delete_cascade(mut self) -> Self {
        self.on_delete_cascade = true;
        self
    }
}

/// One column of a `CREATE TABLE`.
///
/// Its parts are rendered in a fixed order, whatever the order of the calls: name, type,
/// `NOT NULL`, `PRIMARY KEY`, and then each `REFERENCES` clause in the order of the
/// [`references`](Column::references) calls.
#[derive(Debug, Clone)]
pub struct Column {
    name: Ident,
    column_type: ColumnType,
    not_null: bool,
    primary_key: bool,
    references: Vec<References>,
}

impl Column {
    pub fn new(name: impl Into<Ident>, column_type: ColumnType) -> Self {
        Column {
            name: name.into(),
            column_type,
            not_null: false,
            primary_key: false,
            references: Vec::new(),
        }
    }

    /// `NOT NULL`
    pub fn not_null(mut self) -> Self {
        self.not_null = true;
        self
    }

    /// `PRIMARY KEY` on this column alone.
    ///
    /// The builder does not count primary keys. If two columns of one table have this, or one
    /// column has it and the table also has
    /// [`CreateTable::primary_key`], the statement builds, and the database refuses it.
    pub fn primary_key(mut self) -> Self {
        self.primary_key = true;
        self
    }

    /// `REFERENCES table (column)`
    ///
    /// Each call adds one clause, and the clauses are written in the order of the calls. A
    /// column that has two clauses has two foreign keys, and turso enforces both.
    pub fn references(mut self, references: References) -> Self {
        self.references.push(references);
        self
    }
}

/// A `CREATE TABLE` that waits for its first column.
#[derive(Debug, Clone)]
pub struct CreateTableStart<D, C> {
    conn: C,
    name: Ident,
    if_not_exists: bool,
    marker: PhantomData<fn() -> D>,
}

impl<D, C> CreateTableStart<D, C> {
    pub(crate) fn new(conn: C, name: impl Into<Ident>) -> Self {
        CreateTableStart {
            conn,
            name: name.into(),
            if_not_exists: false,
            marker: PhantomData,
        }
    }

    /// `CREATE TABLE IF NOT EXISTS`
    pub fn if_not_exists(mut self) -> Self {
        self.if_not_exists = true;
        self
    }

    pub fn column(self, column: Column) -> CreateTable<D, C, Columns> {
        CreateTable {
            conn: self.conn,
            ast: CreateTableAst {
                name: self.name,
                if_not_exists: self.if_not_exists,
                columns: vec![column],
                primary_key: Vec::new(),
            },
            marker: PhantomData,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CreateTableAst {
    name: Ident,
    if_not_exists: bool,
    columns: Vec<Column>,
    primary_key: Vec<Ident>,
}

/// A `CREATE TABLE`. See [`state::ddl`](crate::state::ddl) for the states.
#[derive(Debug, Clone)]
pub struct CreateTable<D, C, S> {
    conn: C,
    ast: CreateTableAst,
    marker: PhantomData<fn() -> (D, S)>,
}

impl<D, C, S> CreateTable<D, C, S> {
    fn state<T>(self) -> CreateTable<D, C, T> {
        CreateTable {
            conn: self.conn,
            ast: self.ast,
            marker: PhantomData,
        }
    }
}

impl<D, C> CreateTable<D, C, Columns> {
    pub fn column(mut self, column: Column) -> Self {
        self.ast.columns.push(column);
        self
    }

    /// `PRIMARY KEY (columns)` over several columns, after the last column.
    ///
    /// The types allow this clause once. They do not see a column that already has
    /// [`Column::primary_key`]; the database refuses a table that has both.
    pub fn primary_key<const N: usize>(mut self, columns: [Ident; N]) -> CreateTable<D, C, Keyed> {
        const { non_empty::<N>() };
        self.ast.primary_key = columns.into();
        self.state()
    }
}

terminals!(CreateTable);

impl Render for CreateTableAst {
    fn render(&self, out: &mut Renderer) {
        out.push(if self.if_not_exists {
            "CREATE TABLE IF NOT EXISTS "
        } else {
            "CREATE TABLE "
        });
        out.ident(&self.name);
        out.push(" (");
        out.list(&self.columns, |out, column| {
            out.ident(&column.name);
            out.push(match column.column_type {
                ColumnType::Integer => " INTEGER",
                ColumnType::Real => " REAL",
                ColumnType::Text => " TEXT",
                ColumnType::Blob => " BLOB",
            });
            if column.not_null {
                out.push(" NOT NULL");
            }
            if column.primary_key {
                out.push(" PRIMARY KEY");
            }
            for references in &column.references {
                out.push(" REFERENCES ");
                out.ident(&references.table);
                out.push(" (");
                out.ident(&references.column);
                out.push(")");
                if references.on_delete_cascade {
                    out.push(" ON DELETE CASCADE");
                }
            }
        });
        if !self.primary_key.is_empty() {
            out.push(", PRIMARY KEY (");
            out.idents(&self.primary_key);
            out.push(")");
        }
        out.push(")");
    }
}

/// A `CREATE INDEX` that waits for its table and columns.
#[derive(Debug, Clone)]
pub struct CreateIndexStart<D, C> {
    conn: C,
    name: Ident,
    if_not_exists: bool,
    marker: PhantomData<fn() -> D>,
}

impl<D, C> CreateIndexStart<D, C> {
    pub(crate) fn new(conn: C, name: impl Into<Ident>) -> Self {
        CreateIndexStart {
            conn,
            name: name.into(),
            if_not_exists: false,
            marker: PhantomData,
        }
    }

    /// `CREATE INDEX IF NOT EXISTS`
    pub fn if_not_exists(mut self) -> Self {
        self.if_not_exists = true;
        self
    }

    /// `ON table (columns)`
    pub fn on<const N: usize>(
        self,
        table: impl Into<Ident>,
        columns: [Ident; N],
    ) -> CreateIndex<D, C, Ready> {
        const { non_empty::<N>() };
        CreateIndex {
            conn: self.conn,
            ast: CreateIndexAst {
                name: self.name,
                if_not_exists: self.if_not_exists,
                table: table.into(),
                columns: columns.into(),
            },
            marker: PhantomData,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CreateIndexAst {
    name: Ident,
    if_not_exists: bool,
    table: Ident,
    columns: Vec<Ident>,
}

/// A `CREATE INDEX`.
#[derive(Debug, Clone)]
pub struct CreateIndex<D, C, S = Ready> {
    conn: C,
    ast: CreateIndexAst,
    marker: PhantomData<fn() -> (D, S)>,
}

terminals!(CreateIndex);

impl Render for CreateIndexAst {
    fn render(&self, out: &mut Renderer) {
        out.push(if self.if_not_exists {
            "CREATE INDEX IF NOT EXISTS "
        } else {
            "CREATE INDEX "
        });
        out.ident(&self.name);
        out.push(" ON ");
        out.ident(&self.table);
        out.push(" (");
        out.idents(&self.columns);
        out.push(")");
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DropTableAst {
    name: Ident,
    if_exists: bool,
}

/// A `DROP TABLE`.
#[derive(Debug, Clone)]
pub struct DropTable<D, C, S = Ready> {
    conn: C,
    ast: DropTableAst,
    marker: PhantomData<fn() -> (D, S)>,
}

impl<D, C> DropTable<D, C, Ready> {
    pub(crate) fn new(conn: C, name: impl Into<Ident>) -> Self {
        DropTable {
            conn,
            ast: DropTableAst {
                name: name.into(),
                if_exists: false,
            },
            marker: PhantomData,
        }
    }

    /// `DROP TABLE IF EXISTS`
    pub fn if_exists(mut self) -> Self {
        self.ast.if_exists = true;
        self
    }
}

terminals!(DropTable);

impl Render for DropTableAst {
    fn render(&self, out: &mut Renderer) {
        out.push(if self.if_exists {
            "DROP TABLE IF EXISTS "
        } else {
            "DROP TABLE "
        });
        out.ident(&self.name);
    }
}
