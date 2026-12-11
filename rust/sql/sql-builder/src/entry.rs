/// The entry points of one dialect. Each dialect module is this list with its own marker type,
/// so a host's extension trait reads the same whichever database it wraps.
macro_rules! entry_points {
    ($dialect:ident) => {
        use $crate::connection::Slot;
        use $crate::state::select::Projected;
        use $crate::{Cte, Expr, Ident};

        /// `SELECT columns`
        pub fn select<C: Slot<$dialect>, const N: usize>(
            conn: C,
            columns: [impl Into<Expr>; N],
        ) -> Select<C, Projected> {
            $crate::Select::new(conn, columns)
        }

        /// `WITH cte`, in front of a select or a delete.
        pub fn with<C: Slot<$dialect>>(conn: C, cte: Cte) -> With<C> {
            $crate::With::new(conn, false, cte)
        }

        /// `WITH RECURSIVE cte`, in front of a select or a delete.
        pub fn with_recursive<C: Slot<$dialect>>(conn: C, cte: Cte) -> With<C> {
            $crate::With::new(conn, true, cte)
        }

        /// `INSERT INTO table`
        pub fn insert_into<C: Slot<$dialect>>(conn: C, table: impl Into<Ident>) -> InsertStart<C> {
            $crate::InsertStart::new(conn, table)
        }

        /// `UPDATE table`
        pub fn update<C: Slot<$dialect>>(conn: C, table: impl Into<Ident>) -> UpdateStart<C> {
            $crate::UpdateStart::new(conn, table)
        }

        /// `DELETE`
        pub fn delete<C: Slot<$dialect>>(conn: C) -> DeleteStart<C> {
            $crate::DeleteStart::new(conn, None)
        }

        /// `CREATE TABLE name`
        pub fn create_table<C: Slot<$dialect>>(
            conn: C,
            name: impl Into<Ident>,
        ) -> CreateTableStart<C> {
            $crate::CreateTableStart::new(conn, name)
        }

        /// `CREATE INDEX name`
        pub fn create_index<C: Slot<$dialect>>(
            conn: C,
            name: impl Into<Ident>,
        ) -> CreateIndexStart<C> {
            $crate::CreateIndexStart::new(conn, name)
        }

        /// `DROP TABLE name`
        pub fn drop_table<C: Slot<$dialect>>(conn: C, name: impl Into<Ident>) -> DropTable<C> {
            $crate::DropTable::new(conn, name)
        }

        pub type Select<C, S, W = $crate::state::select::NoWith> =
            $crate::Select<$dialect, C, S, W>;
        pub type With<C> = $crate::With<$dialect, C>;
        pub type InsertStart<C> = $crate::InsertStart<$dialect, C>;
        pub type InsertColumns<C, const N: usize> = $crate::InsertColumns<$dialect, C, N>;
        pub type OnConflict<C> = $crate::OnConflict<$dialect, C>;
        pub type Insert<C, S> = $crate::Insert<$dialect, C, S>;
        pub type UpdateStart<C> = $crate::UpdateStart<$dialect, C>;
        pub type Update<C, S> = $crate::Update<$dialect, C, S>;
        pub type DeleteStart<C> = $crate::DeleteStart<$dialect, C>;
        pub type Delete<C, S> = $crate::Delete<$dialect, C, S>;
        pub type CreateTableStart<C> = $crate::CreateTableStart<$dialect, C>;
        pub type CreateTable<C, S> = $crate::CreateTable<$dialect, C, S>;
        pub type CreateIndexStart<C> = $crate::CreateIndexStart<$dialect, C>;
        pub type CreateIndex<C> = $crate::CreateIndex<$dialect, C>;
        pub type DropTable<C> = $crate::DropTable<$dialect, C>;
        pub type Statement<R> = $crate::Statement<$dialect, R>;
    };
}

pub(crate) use entry_points;
