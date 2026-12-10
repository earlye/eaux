//! Marker types for the last type parameter of a builder. They record which clauses a statement
//! already has, and through that which methods the builder offers next.
//!
//! A caller seldom names these types. They show up in the signature of a function that returns
//! a builder.

mod sealed {
    pub trait Sealed {}
}

/// Whether a statement returns rows: [`Rows`] or [`NoRows`].
pub trait RowMode: sealed::Sealed {}

/// The statement returns rows. It runs with `query` and a row callback.
#[derive(Debug, Clone, Copy)]
pub struct Rows;

/// The statement returns no rows. It runs with `execute`.
#[derive(Debug, Clone, Copy)]
pub struct NoRows;

impl sealed::Sealed for Rows {}
impl sealed::Sealed for NoRows {}
impl RowMode for Rows {}
impl RowMode for NoRows {}

/// A state in which the builder holds a whole statement.
pub trait Complete: sealed::Sealed {
    type Rows: RowMode;
}

macro_rules! states {
    ($($(#[$doc:meta])* $name:ident => $rows:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy)]
        pub struct $name;
        impl super::sealed::Sealed for $name {}
        impl super::Complete for $name {
            type Rows = super::$rows;
        }
    )*};
}

/// States of [`Select`](crate::Select).
pub mod select {
    states! {
        /// Has a select list and no `FROM`.
        Projected => Rows,
        /// Has a `FROM`, and maybe joins.
        Sourced => Rows,
        /// Has had its chance at a `WHERE`.
        Filtered => Rows,
        /// Is a `UNION` of two or more selects.
        Combined => Rows,
        /// Has an `ORDER BY`.
        Ordered => Rows,
        /// Has had its chance at a `LIMIT`.
        Limited => Rows,
    }

    /// The select has no `WITH` clause in front. This is the fourth type parameter of a
    /// [`Select`](crate::Select) that an entry point `select` starts.
    #[derive(Debug, Clone, Copy)]
    pub struct NoWith;

    /// The select has a `WITH` clause in front, because [`With::select`](crate::With::select)
    /// started it. Such a select cannot be the right-hand side of a `UNION`.
    #[derive(Debug, Clone, Copy)]
    pub struct HasWith;

    /// A state that can take a `UNION`, and that can be the right side of one.
    pub trait CanUnion: super::sealed::Sealed {}
    impl CanUnion for Projected {}
    impl CanUnion for Sourced {}
    impl CanUnion for Filtered {}

    /// A state that can take an `ORDER BY`.
    pub trait CanOrder: super::sealed::Sealed {}
    impl CanOrder for Sourced {}
    impl CanOrder for Filtered {}
    impl CanOrder for Combined {}

    /// A state that can take a `LIMIT`.
    pub trait CanLimit: super::sealed::Sealed {}
    impl CanLimit for Sourced {}
    impl CanLimit for Filtered {}
    impl CanLimit for Combined {}
    impl CanLimit for Ordered {}
}

/// States of [`Insert`](crate::Insert).
pub mod insert {
    states! {
        /// Has its rows, from `VALUES` or from a select.
        Sourced => NoRows,
        /// Has `ON CONFLICT ... DO NOTHING`.
        Resolved => NoRows,
        /// Has `ON CONFLICT ... DO UPDATE SET`.
        Upserting => NoRows,
        /// Has a `WHERE` on its `DO UPDATE`.
        UpsertFiltered => NoRows,
        /// Has a `RETURNING`.
        Returning => Rows,
    }

    /// A state that can take an `ON CONFLICT`.
    pub trait CanResolve: super::sealed::Sealed {}
    impl CanResolve for Sourced {}

    /// A state that can take a `RETURNING`.
    pub trait CanReturn: super::sealed::Sealed {}
    impl CanReturn for Sourced {}
    impl CanReturn for Resolved {}
    impl CanReturn for Upserting {}
    impl CanReturn for UpsertFiltered {}
}

/// States of [`Update`](crate::Update) and [`Delete`](crate::Delete).
pub mod write {
    states! {
        /// Has no `WHERE`, so it touches every row.
        Unfiltered => NoRows,
        /// Has a `WHERE`.
        Filtered => NoRows,
        /// Has a `RETURNING`.
        Returning => Rows,
    }

    /// A state that can take a `RETURNING`.
    pub trait CanReturn: super::sealed::Sealed {}
    impl CanReturn for Unfiltered {}
    impl CanReturn for Filtered {}
}

/// States of [`CreateTable`](crate::CreateTable), [`CreateIndex`](crate::CreateIndex) and
/// [`DropTable`](crate::DropTable).
pub mod ddl {
    states! {
        /// A `CREATE TABLE` that has one or more columns.
        Columns => NoRows,
        /// A `CREATE TABLE` that has a `PRIMARY KEY` over several columns.
        Keyed => NoRows,
        /// The one state of a `CREATE INDEX` and of a `DROP TABLE`.
        Ready => NoRows,
    }
}
