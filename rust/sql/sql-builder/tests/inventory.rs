//! The acceptance test: the builder can write every statement of the statement list
//! `issues/attachments/01a0da47-1f2d1b0ec806-sql-inventory.md`, each one prepares on turso, and
//! each one carries the parameters that the original binds. The list belongs to the issue
//! `issues/resolved/resolved-01a0da47-70bd-7085-b2b9-1f2d1b0ec806-typed-sql-builder.md`.
//!
//! [`cases`] builds every production statement of event-sorcerer that is neither transaction
//! control nor a `PRAGMA`. Each case names its entry in the statement list (`id`) and the place
//! in event-sorcerer at commit d363bf9 where the statement is written (`cite`). A statement
//! whose shape is decided at run time has a case for each kind of shape, under the same `id`.
//! [`INVENTORY`] is the list of the 106 ids, and the test fails unless the cases cover exactly
//! that list.
//!
//! Each case also holds the text that the builder must render (`expected`). That text matches
//! the entry in the statement list: it has the same tables, columns, operators and
//! clauses, and it binds the values that the original binds and writes the ones that the
//! original writes into the text. It differs from the original in the ways that the README
//! documents: every name is quoted, placeholders are numbered, and an alias has `AS`.
//!
//! The test creates event-sorcerer's schema with the 19 DDL cases, then checks every case: its
//! text, the types of its parameters in the order of their placeholder numbers, that turso
//! prepares it, and, unless the original is only prepared, that turso runs it. Where the builder
//! numbers the parameters in another order than the original does, the case also lists the
//! values of the parameters, and the test compares them.

mod support;

use std::collections::BTreeSet;

use eaux_sql_builder::state::select::{Limited, Projected, Sourced};
use eaux_sql_builder::state::{NoRows, RowMode, Rows};
use eaux_sql_builder::turso::{self, SQLITE_MASTER, SQLITE_SCHEMA};
use eaux_sql_builder::{
    Column, ColumnType, Cte, Detached, Direction, Expr, Ident, Query, References, Statement, Turso,
    Value, all_of, col, count_all, excluded, int_literal, not, not_exists, null, param, substr,
    text_literal, val,
};
use support::Conn;
use turso_core::LimboError;

/// The 106 statements, by their id in the statement list. The DDL of `event_store.rs` has no
/// ids there, so those entries are named by the line on which each statement starts.
const INVENTORY: [&str; 106] = [
    // SELECT: 43
    "T1",
    "L1",
    "E-P1",
    "E-P2",
    "E-P3",
    "E-P4",
    "L4",
    "L9",
    "S3",
    "P7",
    "P8",
    "P10",
    "P12",
    "P13",
    "P14",
    "E1",
    "E2",
    "E5",
    "E7",
    "E9",
    "E10",
    "E11",
    "E12",
    "E13",
    "E14",
    "E15",
    "E16",
    "E17",
    "E26",
    "E27",
    "E28",
    "E32",
    "E34",
    "E35",
    "E37",
    "E38",
    "E39",
    "E43",
    "E48",
    "E51",
    "E52",
    "E54",
    "E55",
    // INSERT: 15
    "L7",
    "L8",
    "S2",
    "P4",
    "P5",
    "P16",
    "P19",
    "E3",
    "E4",
    "E18",
    "E24",
    "E25",
    "E36",
    "E42",
    "E50",
    // UPDATE: 7
    "P11",
    "E6",
    "E30",
    "E33",
    "E44",
    "E45",
    "E49",
    // DELETE: 21
    "L5",
    "L6",
    "S4",
    "P6",
    "P9",
    "P17",
    "P18",
    "E8",
    "E19",
    "E20",
    "E21",
    "E22",
    "E23",
    "E29",
    "E31",
    "E40",
    "E41",
    "E46",
    "E47",
    "E53",
    "E56",
    // CREATE TABLE: 13
    "L2",
    "L3",
    "S1",
    "E-DDL:86",
    "E-DDL:94",
    "E-DDL:111",
    "E-DDL:118",
    "E-DDL:126",
    "E-DDL:142",
    "E-DDL:146",
    "E-DDL:161",
    "P1",
    "P15",
    // CREATE INDEX: 6
    "E-DDL:92",
    "E-DDL:108",
    "E-DDL:109",
    "E-DDL:110",
    "E-DDL:117",
    "P2",
    // DROP TABLE: 1
    "P3",
];

/// The type of one bind, as the statement list gives it. `IntOrNull` is the list's "int?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    Int,
    Text,
    Blob,
    IntOrNull,
    TextOrNull,
    BlobOrNull,
}
use Ty::{Blob, BlobOrNull, Int, IntOrNull, Text, TextOrNull};

impl Ty {
    fn nullable(self) -> bool {
        matches!(self, IntOrNull | TextOrNull | BlobOrNull)
    }

    fn accepts(self, value: &Value) -> bool {
        match value {
            Value::Null => self.nullable(),
            Value::Integer(_) => matches!(self, Int | IntOrNull),
            Value::Text(_) => matches!(self, Text | TextOrNull),
            Value::Blob(_) => matches!(self, Blob | BlobOrNull),
            Value::Real(_) => false,
        }
    }
}

enum Built {
    Rows(Statement<Turso, Rows>),
    NoRows(Statement<Turso, NoRows>),
}

impl From<Statement<Turso, Rows>> for Built {
    fn from(statement: Statement<Turso, Rows>) -> Self {
        Built::Rows(statement)
    }
}

impl From<Statement<Turso, NoRows>> for Built {
    fn from(statement: Statement<Turso, NoRows>) -> Self {
        Built::NoRows(statement)
    }
}

impl Built {
    fn sql(&self) -> &str {
        match self {
            Built::Rows(statement) => statement.sql().as_str(),
            Built::NoRows(statement) => statement.sql().as_str(),
        }
    }

    fn params(&self) -> &[Value] {
        match self {
            Built::Rows(statement) => statement.params(),
            Built::NoRows(statement) => statement.params(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum How {
    /// Part of the schema: run before every other case.
    Schema,
    /// The original is prepared and never run.
    PrepareOnly,
    Run,
    /// Run after every other case, because it drops a table.
    RunLast,
}

struct Case {
    id: &'static str,
    cite: &'static str,
    shape: &'static str,
    /// The types of the parameters, in the order of the builder's placeholder numbers: `?1`
    /// first. The builder numbers parameters in the order in which they first appear in the
    /// text. Where the original numbers them in another order, a comment on the case says so.
    binds: Vec<Ty>,
    /// The values of the parameters in the same order, for a case whose order differs from the
    /// original's. The types alone cannot show that two parameters of one type are in the
    /// right places.
    values: Option<Vec<Value>>,
    /// The text that the builder must render.
    expected: &'static str,
    how: How,
    built: Built,
}

impl Case {
    /// Sets the values that the statement must carry, in the order of the placeholder numbers.
    fn values(&mut self, values: impl Into<Vec<Value>>) {
        self.values = Some(values.into());
    }
}

#[derive(Default)]
struct Cases(Vec<Case>);

impl Cases {
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        how: How,
        id: &'static str,
        cite: &'static str,
        shape: &'static str,
        binds: &[Ty],
        expected: &'static str,
        built: impl Into<Built>,
    ) -> &mut Case {
        self.0.push(Case {
            id,
            cite,
            shape,
            binds: binds.to_vec(),
            values: None,
            expected,
            how,
            built: built.into(),
        });
        self.0.last_mut().expect("the case that was just added")
    }

    fn run(
        &mut self,
        id: &'static str,
        cite: &'static str,
        binds: &[Ty],
        expected: &'static str,
        built: impl Into<Built>,
    ) {
        self.add(How::Run, id, cite, "", binds, expected, built);
    }

    fn shape(
        &mut self,
        id: &'static str,
        cite: &'static str,
        shape: &'static str,
        binds: &[Ty],
        expected: &'static str,
        built: impl Into<Built>,
    ) -> &mut Case {
        self.add(How::Run, id, cite, shape, binds, expected, built)
    }

    fn schema(
        &mut self,
        id: &'static str,
        cite: &'static str,
        expected: &'static str,
        built: impl Into<Built>,
    ) {
        self.add(How::Schema, id, cite, "", &[], expected, built);
    }

    /// A statement that the original prepares and never runs. None of them binds anything.
    fn probe(
        &mut self,
        id: &'static str,
        cite: &'static str,
        expected: &'static str,
        built: impl Into<Built>,
    ) {
        let built = built.into();
        assert!(
            built.params().is_empty(),
            "{id} ({cite}): a statement that is only prepared has no parameters, this one carries {:?}",
            built.params(),
        );
        self.add(How::PrepareOnly, id, cite, "", &[], expected, built);
    }
}

macro_rules! idents {
    ($($name:ident = $text:literal),* $(,)?) => {
        $(const $name: Ident = Ident::from_static($text);)*
    };
}

idents! {
    ES_RAFT_LOG = "es_raft_log",
    ES_RAFT_LOG_META = "es_raft_log_meta",
    ES_RAFT_STATE_MACHINE_META = "es_raft_state_machine_meta",
    ES_BUNDLES = "es_bundles",
    ES_EVENTS = "es_events",
    ES_LINK_EDGES = "es_link_edges",
    ES_EVICT_PURGES = "es_evict_purges",
    ES_TTL_RECALCS = "es_ttl_recalcs",
    ES_GROUP_CONFIG = "es_group_config",
    ES_CHECKPOINT_STAGING = "es_checkpoint_staging",
    ES_CHECKPOINT_STAGING_BUNDLES = "es_checkpoint_staging_bundles",
    ES_CHECKPOINT_PROJECTION_STAGING = "es_checkpoint_projection_staging",
    CHAIN = "chain",
    E = "e",
    B = "b",
    L = "l",
    C = "c",
    NAME = "name",
    TYPE = "type",
    LOG_INDEX = "log_index",
    META_JSON = "meta_json",
    PAYLOAD = "payload",
    KEY = "key",
    VALUE = "value",
    VALUE_JSON = "value_json",
    BYTES = "bytes",
    UNSTORED_DELETE_AFTER = "unstored_delete_after",
    UNSTORED_RANGES = "unstored_ranges",
    ID = "id",
    PART = "part",
    TOPIC = "topic",
    EVENT_KIND = "event_kind",
    HEADERS = "headers",
    PART_START = "part_start",
    BODY_START = "body_start",
    PART_END = "part_end",
    INGESTED_AT = "ingested_at",
    DELETE_AFTER = "delete_after",
    DELETED_BY = "deleted_by",
    LINK_KEY = "link_key",
    TARGET_ID = "target_id",
    SOURCE_ID = "source_id",
    REQUEST_ID = "request_id",
    START_OF_CHAIN = "start_of_chain",
    AS_PROJECTION = "as_projection",
    MODE = "mode",
    TTL_MILLIS = "ttl_millis",
    TOMBSTONE_TTL_MILLIS = "tombstone_ttl_millis",
    TOMBSTONE_PURGE_AFTER = "tombstone_purge_after",
    CURSOR_LOG_INDEX = "cursor_log_index",
    CURSOR_PART = "cursor_part",
    CURSOR_ID = "cursor_id",
    PROJECTION_TYPE = "projection_type",
    SOURCE_INDEX = "source_index",
    BODY = "body",
    UPSERTED_AT = "upserted_at",
    UPSERTED_LOG_INDEX = "upserted_log_index",
    UPSERTED_PART = "upserted_part",
}

const EVENT_COLUMNS: [Ident; 12] = [
    ID,
    LOG_INDEX,
    PART,
    TOPIC,
    EVENT_KIND,
    HEADERS,
    PART_START,
    BODY_START,
    PART_END,
    INGESTED_AT,
    DELETE_AFTER,
    DELETED_BY,
];
const EVENT_BINDS: [Ty; 12] = [
    Text, Int, Int, Text, Text, Blob, Int, Int, Int, Int, IntOrNull, TextOrNull,
];
const BUNDLE_COLUMNS: [Ident; 4] = [LOG_INDEX, BYTES, UNSTORED_DELETE_AFTER, UNSTORED_RANGES];
const PURGE_COLUMNS: [Ident; 5] = [LOG_INDEX, PART, REQUEST_ID, START_OF_CHAIN, LINK_KEY];
const RECALC_COLUMNS: [Ident; 13] = [
    LOG_INDEX,
    PART,
    REQUEST_ID,
    TOPIC,
    AS_PROJECTION,
    MODE,
    TTL_MILLIS,
    TOMBSTONE_TTL_MILLIS,
    DELETE_AFTER,
    TOMBSTONE_PURGE_AFTER,
    CURSOR_LOG_INDEX,
    CURSOR_PART,
    CURSOR_ID,
];
const ROW_COLUMNS: [Ident; 9] = [
    ID,
    SOURCE_INDEX,
    HEADERS,
    BODY,
    DELETE_AFTER,
    DELETED_BY,
    UPSERTED_AT,
    UPSERTED_LOG_INDEX,
    UPSERTED_PART,
];
const ROW_BINDS: [Ty; 9] = [Text, Int, Blob, Blob, IntOrNull, TextOrNull, Int, Int, Int];

fn int_value(value: i64) -> Value {
    Value::Integer(value)
}

fn text_value(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn select<const N: usize>(columns: [impl Into<Expr>; N]) -> turso::Select<Detached, Projected> {
    turso::select(Detached, columns)
}

fn insert_into(table: impl Into<Ident>) -> turso::InsertStart<Detached> {
    turso::insert_into(Detached, table)
}

fn update(table: impl Into<Ident>) -> turso::UpdateStart<Detached> {
    turso::update(Detached, table)
}

fn delete_from(
    table: impl Into<Ident>,
) -> turso::Delete<Detached, eaux_sql_builder::state::write::Unfiltered> {
    turso::delete(Detached).from(table)
}

fn integer(name: Ident) -> Column {
    Column::new(name, ColumnType::Integer)
}

fn text(name: Ident) -> Column {
    Column::new(name, ColumnType::Text)
}

fn blob(name: Ident) -> Column {
    Column::new(name, ColumnType::Blob)
}

fn event_values() -> [Expr; 12] {
    [
        val("id"),
        val(1),
        val(0),
        val("topic"),
        val("kind"),
        val(b"[]".to_vec()),
        val(0),
        val(2),
        val(4),
        val(1_700_000_000_000_i64),
        val(None::<i64>),
        val(None::<&str>),
    ]
}

fn row_values() -> [Expr; 9] {
    [
        val("id"),
        val(7),
        val(b"[]".to_vec()),
        val(b"{}".to_vec()),
        val(Some(99)),
        val(None::<&str>),
        val(1_700_000_000_000_i64),
        val(3),
        val(0),
    ]
}

/// `SELECT_EVENTS` (`event_store.rs:813@d363bf9`): the head that E9 to E12 and E16 share.
fn select_events() -> turso::Select<Detached, Sourced> {
    let mut columns: Vec<Expr> = EVENT_COLUMNS.iter().map(|column| E.col(column)).collect();
    columns.push(body_of_event());
    let columns: [Expr; 13] = columns.try_into().expect("13 columns");
    select(columns)
        .from(ES_EVENTS.alias(E))
        .left_join(ES_BUNDLES.alias(B), B.col(LOG_INDEX).eq(E.col(LOG_INDEX)))
}

/// `substr(b.bytes, e.body_start + 1, e.part_end - e.body_start)`
fn body_of_event() -> Expr {
    substr(
        B.col(BYTES),
        E.col(BODY_START).plus(int_literal(1)),
        E.col(PART_END).minus(E.col(BODY_START)),
    )
}

fn live() -> Expr {
    E.col(DELETED_BY).is_null()
}

/// `after_sql` (`event_store.rs:976@d363bf9`): one tail behind two heads, for E16 and E17.
fn after(
    head: turso::Select<Detached, Sourced>,
    topic: Option<&str>,
) -> turso::Select<Detached, Limited> {
    let log_index = param(5);
    head.where_(
        E.col(LOG_INDEX)
            .ge(&log_index)
            .and(E.col(LOG_INDEX).gt(&log_index).or(E.col(PART).gt(val(-1))))
            .and(live())
            .and_opt(topic.map(|topic| E.col(TOPIC).eq(val(topic)))),
    )
    .order_by([E.col(LOG_INDEX), E.col(PART)])
    .limit(val(100))
}

/// `CHAIN_CTE` (`event_store.rs:1903@d363bf9`).
fn chain() -> Cte {
    Cte::new(
        CHAIN,
        [ID],
        select([val("start")]).union(
            select([E.col(SOURCE_ID)])
                .from(ES_LINK_EDGES.alias(E))
                .join(CHAIN.alias(C), E.col(TARGET_ID).eq(C.col(ID)))
                .where_(E.col(LINK_KEY).eq(val("physical"))),
        ),
    )
}

fn in_chain() -> Expr {
    col(ID)
        .in_(select([ID]).from(CHAIN))
        .and(col(DELETED_BY).is_null())
}

/// `DOOMED` (`event_store.rs:1955@d363bf9`).
fn doomed_in_chain() -> Query {
    select([ID])
        .from(ES_EVENTS)
        .where_(in_chain())
        .order_by([col(LOG_INDEX).desc(), col(PART).desc()])
        .limit(val(50))
        .into()
}

/// `doomed_ids` (`event_store.rs:1222@d363bf9`, `projection.rs:438@d363bf9`): the cutoff and
/// the limit are written into the text.
fn doomed_ids(table: &Ident, cutoff: i64, limit: i64) -> Query {
    select([ID])
        .from(table)
        .where_(col(DELETE_AFTER).lt(int_literal(cutoff)))
        .order_by([DELETE_AFTER, ID])
        .limit(int_literal(limit))
        .into()
}

fn l4(
    lower: Option<i64>,
    upper: Option<i64>,
    direction: Direction,
    limit: Option<i64>,
) -> Statement<Turso, Rows> {
    select([LOG_INDEX, META_JSON, PAYLOAD])
        .from(ES_RAFT_LOG)
        .where_opt(all_of(
            [
                lower.map(|lower| col(LOG_INDEX).ge(val(lower))),
                upper.map(|upper| col(LOG_INDEX).lt(val(upper))),
            ]
            .into_iter()
            .flatten(),
        ))
        .order_by([col(LOG_INDEX).order(direction)])
        .limit_opt(limit.map(int_literal))
        .build()
}

fn e12(after: Option<i64>, up_to: Option<i64>, limit: Option<i64>) -> Statement<Turso, Rows> {
    select_events()
        .where_(
            E.col(TOPIC)
                .eq(val("topic"))
                .and(live())
                .and_opt(after.map(|after| E.col(LOG_INDEX).gt(val(after))))
                .and_opt(up_to.map(|up_to| E.col(LOG_INDEX).le(val(up_to)))),
        )
        .order_by([E.col(LOG_INDEX), E.col(PART)])
        .limit_opt(limit.map(val))
        .build()
}

fn e26(link_key: Option<&str>) -> Statement<Turso, Rows> {
    let mut columns = vec![L.col(LINK_KEY)];
    columns.extend(EVENT_COLUMNS.iter().map(|column| E.col(column)));
    columns.push(body_of_event());
    let columns: [Expr; 14] = columns.try_into().expect("14 columns");
    select(columns)
        .from(ES_LINK_EDGES.alias(L))
        .join(ES_EVENTS.alias(E), E.col(ID).eq(L.col(SOURCE_ID)))
        .left_join(ES_BUNDLES.alias(B), B.col(LOG_INDEX).eq(E.col(LOG_INDEX)))
        .where_(
            L.col(TARGET_ID)
                .eq(val("target"))
                .and_opt(link_key.map(|key| L.col(LINK_KEY).eq(val(key)))),
        )
        .order_by([E.col(LOG_INDEX), E.col(PART), L.col(LINK_KEY)])
        .build()
}

fn e48(lower: Option<(i64, i64)>) -> Statement<Turso, Rows> {
    let upper_index = param(10);
    let before = col(LOG_INDEX)
        .lt(&upper_index)
        .or(col(LOG_INDEX).eq(&upper_index).and(col(PART).lt(val(2))));
    let after = lower.map(|(index, part)| {
        let index = param(index);
        col(LOG_INDEX)
            .gt(&index)
            .or(col(LOG_INDEX).eq(&index).and(col(PART).gt(val(part))))
    });
    select([ID, LOG_INDEX, PART, HEADERS, INGESTED_AT])
        .from(ES_EVENTS)
        .where_(
            col(TOPIC)
                .eq(val("topic"))
                .and(col(DELETED_BY).is_null())
                .and(before)
                .and_opt(after),
        )
        .order_by([LOG_INDEX, PART])
        .limit(val(100))
        .build()
}

/// `RowClasses` (`projection.rs:501@d363bf9`): which rows a recalculation of the TTL reads.
#[derive(Clone, Copy)]
enum RowClasses {
    All,
    Live,
    Tombstones,
}

fn p10(classes: RowClasses, after: Option<&str>) -> Statement<Turso, Rows> {
    let table = projection_table();
    let index = param(10);
    let class = match classes {
        RowClasses::All => None,
        RowClasses::Live => Some(col(DELETED_BY).is_null()),
        RowClasses::Tombstones => Some(not(col(DELETED_BY).is_null())),
    };
    select([ID, UPSERTED_AT, DELETED_BY])
        .from(table)
        .where_(
            col(UPSERTED_LOG_INDEX)
                .lt(&index)
                .or(col(UPSERTED_LOG_INDEX)
                    .eq(&index)
                    .and(col(UPSERTED_PART).lt(val(0))))
                .and_opt(class)
                .and_opt(after.map(|after| col(ID).gt(val(after)))),
        )
        .order_by([ID])
        .limit(val(100))
        .build()
}

fn p13(after: Option<&str>, live_only: bool) -> Statement<Turso, Rows> {
    select(ROW_COLUMNS)
        .from(projection_table())
        .where_opt(all_of(
            [
                after.map(|after| col(ID).gt(val(after))),
                live_only.then(|| col(DELETED_BY).is_null()),
            ]
            .into_iter()
            .flatten(),
        ))
        .order_by([ID])
        .limit(val(100))
        .build()
}

/// A projection table has a name that is chosen at run time and that contains a dot.
fn projection_table() -> Ident {
    Ident::new(format!("{}_projections", "metrics.health")).expect("a good name")
}

fn projection_index() -> Ident {
    Ident::new(format!("{}_delete_after_id", projection_table().as_str())).expect("a good name")
}

fn event_table_columns(
    table: turso::CreateTableStart<Detached>,
    id: Column,
) -> turso::CreateTable<Detached, eaux_sql_builder::state::ddl::Columns> {
    table
        .column(id)
        .column(integer(LOG_INDEX).not_null())
        .column(integer(PART).not_null())
        .column(text(TOPIC).not_null())
        .column(text(EVENT_KIND).not_null())
        .column(blob(HEADERS).not_null())
        .column(integer(PART_START).not_null())
        .column(integer(BODY_START).not_null())
        .column(integer(PART_END).not_null())
        .column(integer(INGESTED_AT).not_null())
        .column(integer(DELETE_AFTER))
        .column(text(DELETED_BY))
}

fn bundle_table(name: Ident) -> Statement<Turso, NoRows> {
    turso::create_table(Detached, name)
        .if_not_exists()
        .column(integer(LOG_INDEX).primary_key())
        .column(blob(BYTES).not_null())
        .column(integer(UNSTORED_DELETE_AFTER))
        .column(text(UNSTORED_RANGES))
        .build()
}

fn meta_table(name: Ident) -> Statement<Turso, NoRows> {
    turso::create_table(Detached, name)
        .if_not_exists()
        .column(text(KEY).primary_key())
        .column(blob(VALUE_JSON).not_null())
        .build()
}

fn index<const N: usize>(
    name: Ident,
    table: Ident,
    columns: [Ident; N],
) -> Statement<Turso, NoRows> {
    turso::create_index(Detached, name)
        .if_not_exists()
        .on(table, columns)
        .build()
}

fn schema(cases: &mut Cases) {
    let table = |name: Ident| turso::create_table(Detached, name).if_not_exists();

    cases.schema(
        "L2",
        "log.rs:52",
        r#"CREATE TABLE IF NOT EXISTS "es_raft_log" ("log_index" INTEGER PRIMARY KEY, "meta_json" BLOB NOT NULL, "payload" BLOB)"#,
        table(ES_RAFT_LOG)
            .column(integer(LOG_INDEX).primary_key())
            .column(blob(META_JSON).not_null())
            .column(blob(PAYLOAD))
            .build(),
    );
    cases.schema(
        "L3",
        "log.rs:53",
        r#"CREATE TABLE IF NOT EXISTS "es_raft_log_meta" ("key" TEXT PRIMARY KEY, "value_json" BLOB NOT NULL)"#,
        meta_table(ES_RAFT_LOG_META),
    );
    cases.schema(
        "S1",
        "state_machine.rs:84",
        r#"CREATE TABLE IF NOT EXISTS "es_raft_state_machine_meta" ("key" TEXT PRIMARY KEY, "value_json" BLOB NOT NULL)"#,
        meta_table(ES_RAFT_STATE_MACHINE_META),
    );
    cases.schema(
        "E-DDL:86",
        "event_store.rs:86",
        r#"CREATE TABLE IF NOT EXISTS "es_bundles" ("log_index" INTEGER PRIMARY KEY, "bytes" BLOB NOT NULL, "unstored_delete_after" INTEGER, "unstored_ranges" TEXT)"#,
        bundle_table(ES_BUNDLES),
    );
    cases.schema(
        "E-DDL:92",
        "event_store.rs:92",
        r#"CREATE INDEX IF NOT EXISTS "es_bundles_unstored_delete_after" ON "es_bundles" ("unstored_delete_after", "log_index")"#,
        index(
            Ident::from_static("es_bundles_unstored_delete_after"),
            ES_BUNDLES,
            [UNSTORED_DELETE_AFTER, LOG_INDEX],
        ),
    );
    cases.schema(
        "E-DDL:94",
        "event_store.rs:94",
        r#"CREATE TABLE IF NOT EXISTS "es_events" ("id" TEXT PRIMARY KEY, "log_index" INTEGER NOT NULL, "part" INTEGER NOT NULL, "topic" TEXT NOT NULL, "event_kind" TEXT NOT NULL, "headers" BLOB NOT NULL, "part_start" INTEGER NOT NULL, "body_start" INTEGER NOT NULL, "part_end" INTEGER NOT NULL, "ingested_at" INTEGER NOT NULL, "delete_after" INTEGER, "deleted_by" TEXT)"#,
        event_table_columns(table(ES_EVENTS), text(ID).primary_key()).build(),
    );
    cases.schema(
        "E-DDL:108",
        "event_store.rs:108",
        r#"CREATE INDEX IF NOT EXISTS "es_events_topic_log_index" ON "es_events" ("topic", "log_index")"#,
        index(
            Ident::from_static("es_events_topic_log_index"),
            ES_EVENTS,
            [TOPIC, LOG_INDEX],
        ),
    );
    cases.schema(
        "E-DDL:109",
        "event_store.rs:109",
        r#"CREATE INDEX IF NOT EXISTS "es_events_delete_after_id" ON "es_events" ("delete_after", "id")"#,
        index(
            Ident::from_static("es_events_delete_after_id"),
            ES_EVENTS,
            [DELETE_AFTER, ID],
        ),
    );
    cases.schema(
        "E-DDL:110",
        "event_store.rs:110",
        r#"CREATE INDEX IF NOT EXISTS "es_events_position" ON "es_events" ("log_index", "part")"#,
        index(
            Ident::from_static("es_events_position"),
            ES_EVENTS,
            [LOG_INDEX, PART],
        ),
    );
    let event = || References::new(ES_EVENTS, ID).on_delete_cascade();
    cases.schema(
        "E-DDL:111",
        "event_store.rs:111",
        r#"CREATE TABLE IF NOT EXISTS "es_link_edges" ("link_key" TEXT NOT NULL, "target_id" TEXT NOT NULL REFERENCES "es_events" ("id") ON DELETE CASCADE, "source_id" TEXT NOT NULL REFERENCES "es_events" ("id") ON DELETE CASCADE, PRIMARY KEY ("target_id", "link_key", "source_id"))"#,
        table(ES_LINK_EDGES)
            .column(text(LINK_KEY).not_null())
            .column(text(TARGET_ID).not_null().references(event()))
            .column(text(SOURCE_ID).not_null().references(event()))
            .primary_key([TARGET_ID, LINK_KEY, SOURCE_ID])
            .build(),
    );
    cases.schema(
        "E-DDL:117",
        "event_store.rs:117",
        r#"CREATE INDEX IF NOT EXISTS "es_link_edges_source_id" ON "es_link_edges" ("source_id")"#,
        index(
            Ident::from_static("es_link_edges_source_id"),
            ES_LINK_EDGES,
            [SOURCE_ID],
        ),
    );
    cases.schema(
        "E-DDL:118",
        "event_store.rs:118",
        r#"CREATE TABLE IF NOT EXISTS "es_evict_purges" ("log_index" INTEGER NOT NULL, "part" INTEGER NOT NULL, "request_id" TEXT NOT NULL, "start_of_chain" TEXT NOT NULL, "link_key" TEXT NOT NULL, PRIMARY KEY ("log_index", "part"))"#,
        table(ES_EVICT_PURGES)
            .column(integer(LOG_INDEX).not_null())
            .column(integer(PART).not_null())
            .column(text(REQUEST_ID).not_null())
            .column(text(START_OF_CHAIN).not_null())
            .column(text(LINK_KEY).not_null())
            .primary_key([LOG_INDEX, PART])
            .build(),
    );
    cases.schema(
        "E-DDL:126",
        "event_store.rs:126",
        r#"CREATE TABLE IF NOT EXISTS "es_ttl_recalcs" ("log_index" INTEGER NOT NULL, "part" INTEGER NOT NULL, "request_id" TEXT NOT NULL, "topic" TEXT NOT NULL, "as_projection" INTEGER NOT NULL, "mode" TEXT NOT NULL, "ttl_millis" INTEGER, "tombstone_ttl_millis" INTEGER, "delete_after" INTEGER, "tombstone_purge_after" INTEGER, "cursor_log_index" INTEGER, "cursor_part" INTEGER, "cursor_id" TEXT, PRIMARY KEY ("log_index", "part"))"#,
        table(ES_TTL_RECALCS)
            .column(integer(LOG_INDEX).not_null())
            .column(integer(PART).not_null())
            .column(text(REQUEST_ID).not_null())
            .column(text(TOPIC).not_null())
            .column(integer(AS_PROJECTION).not_null())
            .column(text(MODE).not_null())
            .column(integer(TTL_MILLIS))
            .column(integer(TOMBSTONE_TTL_MILLIS))
            .column(integer(DELETE_AFTER))
            .column(integer(TOMBSTONE_PURGE_AFTER))
            .column(integer(CURSOR_LOG_INDEX))
            .column(integer(CURSOR_PART))
            .column(text(CURSOR_ID))
            .primary_key([LOG_INDEX, PART])
            .build(),
    );
    cases.schema(
        "E-DDL:142",
        "event_store.rs:142",
        r#"CREATE TABLE IF NOT EXISTS "es_group_config" ("key" TEXT PRIMARY KEY, "value" TEXT NOT NULL)"#,
        table(ES_GROUP_CONFIG)
            .column(text(KEY).primary_key())
            .column(text(VALUE).not_null())
            .build(),
    );
    cases.schema(
        "E-DDL:146",
        "event_store.rs:146",
        r#"CREATE TABLE IF NOT EXISTS "es_checkpoint_staging" ("id" TEXT NOT NULL, "log_index" INTEGER NOT NULL, "part" INTEGER NOT NULL, "topic" TEXT NOT NULL, "event_kind" TEXT NOT NULL, "headers" BLOB NOT NULL, "part_start" INTEGER NOT NULL, "body_start" INTEGER NOT NULL, "part_end" INTEGER NOT NULL, "ingested_at" INTEGER NOT NULL, "delete_after" INTEGER, "deleted_by" TEXT, PRIMARY KEY ("log_index", "part"))"#,
        event_table_columns(table(ES_CHECKPOINT_STAGING), text(ID).not_null())
            .primary_key([LOG_INDEX, PART])
            .build(),
    );
    cases.schema(
        "E-DDL:161",
        "event_store.rs:161",
        r#"CREATE TABLE IF NOT EXISTS "es_checkpoint_staging_bundles" ("log_index" INTEGER PRIMARY KEY, "bytes" BLOB NOT NULL, "unstored_delete_after" INTEGER, "unstored_ranges" TEXT)"#,
        bundle_table(ES_CHECKPOINT_STAGING_BUNDLES),
    );

    let row_columns = |table: turso::CreateTable<Detached, _>| {
        table
            .column(integer(SOURCE_INDEX).not_null())
            .column(blob(HEADERS).not_null())
            .column(blob(BODY).not_null())
            .column(integer(DELETE_AFTER))
            .column(text(DELETED_BY))
            .column(integer(UPSERTED_AT).not_null())
            .column(integer(UPSERTED_LOG_INDEX).not_null())
            .column(integer(UPSERTED_PART).not_null())
    };
    cases.schema(
        "P1",
        "projection.rs:219",
        r#"CREATE TABLE IF NOT EXISTS "metrics.health_projections" ("id" TEXT PRIMARY KEY, "source_index" INTEGER NOT NULL, "headers" BLOB NOT NULL, "body" BLOB NOT NULL, "delete_after" INTEGER, "deleted_by" TEXT, "upserted_at" INTEGER NOT NULL, "upserted_log_index" INTEGER NOT NULL, "upserted_part" INTEGER NOT NULL)"#,
        row_columns(table(projection_table()).column(text(ID).primary_key())).build(),
    );
    cases.schema(
        "P2",
        "projection.rs:230",
        r#"CREATE INDEX IF NOT EXISTS "metrics.health_projections_delete_after_id" ON "metrics.health_projections" ("delete_after", "id")"#,
        index(projection_index(), projection_table(), [DELETE_AFTER, ID]),
    );
    cases.schema(
        "P15",
        "projection.rs:725",
        r#"CREATE TABLE IF NOT EXISTS "es_checkpoint_projection_staging" ("projection_type" TEXT NOT NULL, "id" TEXT NOT NULL, "source_index" INTEGER NOT NULL, "headers" BLOB NOT NULL, "body" BLOB NOT NULL, "delete_after" INTEGER, "deleted_by" TEXT, "upserted_at" INTEGER NOT NULL, "upserted_log_index" INTEGER NOT NULL, "upserted_part" INTEGER NOT NULL, PRIMARY KEY ("projection_type", "id"))"#,
        row_columns(
            table(ES_CHECKPOINT_PROJECTION_STAGING)
                .column(text(PROJECTION_TYPE).not_null())
                .column(text(ID).not_null()),
        )
        .primary_key([PROJECTION_TYPE, ID])
        .build(),
    );
}

fn turso_db_log_and_state_machine(cases: &mut Cases) {
    cases.run(
        "T1",
        "turso_db.rs:308",
        &[],
        r#"SELECT "name" FROM "sqlite_schema" WHERE "type" = 'table'"#,
        select([NAME])
            .from(SQLITE_SCHEMA)
            .where_(col(TYPE).eq(text_literal("table")))
            .build(),
    );
    cases.probe(
        "L1",
        "log.rs:49",
        r#"SELECT "log_index", "meta_json", "payload" FROM "es_raft_log" LIMIT 0"#,
        select([LOG_INDEX, META_JSON, PAYLOAD])
            .from(ES_RAFT_LOG)
            .limit(int_literal(0))
            .build(),
    );
    cases.shape(
        "L4",
        "log.rs:109",
        "no bounds, ASC",
        &[],
        r#"SELECT "log_index", "meta_json", "payload" FROM "es_raft_log" ORDER BY "log_index" ASC"#,
        l4(None, None, Direction::Asc, None),
    );
    cases.shape(
        "L4",
        "log.rs:109",
        "lower bound",
        &[Int],
        r#"SELECT "log_index", "meta_json", "payload" FROM "es_raft_log" WHERE "log_index" >= ?1 ORDER BY "log_index" ASC"#,
        l4(Some(1), None, Direction::Asc, None),
    );
    cases.shape(
        "L4",
        "log.rs:109",
        "upper bound",
        &[Int],
        r#"SELECT "log_index", "meta_json", "payload" FROM "es_raft_log" WHERE "log_index" < ?1 ORDER BY "log_index" ASC"#,
        l4(None, Some(9), Direction::Asc, None),
    );
    cases.shape(
        "L4",
        "log.rs:109",
        "both bounds",
        &[Int, Int],
        r#"SELECT "log_index", "meta_json", "payload" FROM "es_raft_log" WHERE "log_index" >= ?1 AND "log_index" < ?2 ORDER BY "log_index" ASC"#,
        l4(Some(1), Some(9), Direction::Asc, None),
    );
    cases.shape(
        "L4",
        "log.rs:109",
        "DESC LIMIT 1",
        &[],
        r#"SELECT "log_index", "meta_json", "payload" FROM "es_raft_log" ORDER BY "log_index" DESC LIMIT 1"#,
        l4(None, None, Direction::Desc, Some(1)),
    );
    cases.run(
        "L5",
        "log.rs:233",
        &[Int],
        r#"DELETE FROM "es_raft_log" WHERE "log_index" >= ?1"#,
        delete_from(ES_RAFT_LOG)
            .where_(col(LOG_INDEX).ge(val(5)))
            .build(),
    );
    cases.run(
        "L6",
        "log.rs:245",
        &[Int],
        r#"DELETE FROM "es_raft_log" WHERE "log_index" <= ?1"#,
        delete_from(ES_RAFT_LOG)
            .where_(col(LOG_INDEX).le(val(5)))
            .build(),
    );
    cases.run(
        "L7",
        "log.rs:281",
        &[Int, Blob, BlobOrNull],
        r#"INSERT OR REPLACE INTO "es_raft_log" ("log_index", "meta_json", "payload") VALUES (?1, ?2, ?3)"#,
        insert_into(ES_RAFT_LOG)
            .or_replace()
            .columns([LOG_INDEX, META_JSON, PAYLOAD])
            .values([val(1), val(b"{}".to_vec()), val(None::<Vec<u8>>)])
            .build(),
    );
    cases.run(
        "L8",
        "log.rs:313",
        &[Text, Blob],
        r#"INSERT OR REPLACE INTO "es_raft_log_meta" ("key", "value_json") VALUES (?1, ?2)"#,
        insert_into(ES_RAFT_LOG_META)
            .or_replace()
            .columns([KEY, VALUE_JSON])
            .values([val("vote"), val(b"{}".to_vec())])
            .build(),
    );
    cases.run(
        "L9",
        "log.rs:331",
        &[Text],
        r#"SELECT "value_json" FROM "es_raft_log_meta" WHERE "key" = ?1"#,
        select([VALUE_JSON])
            .from(ES_RAFT_LOG_META)
            .where_(col(KEY).eq(val("vote")))
            .build(),
    );
    cases.run(
        "S2",
        "state_machine.rs:533",
        &[Text, Blob],
        r#"INSERT OR REPLACE INTO "es_raft_state_machine_meta" ("key", "value_json") VALUES (?1, ?2)"#,
        insert_into(ES_RAFT_STATE_MACHINE_META)
            .or_replace()
            .columns([KEY, VALUE_JSON])
            .values([val("applied"), val(b"{}".to_vec())])
            .build(),
    );
    cases.run(
        "S3",
        "state_machine.rs:553",
        &[Text],
        r#"SELECT "value_json" FROM "es_raft_state_machine_meta" WHERE "key" = ?1"#,
        select([VALUE_JSON])
            .from(ES_RAFT_STATE_MACHINE_META)
            .where_(col(KEY).eq(val("applied")))
            .build(),
    );
    cases.run(
        "S4",
        "state_machine.rs:622",
        &[Text],
        r#"DELETE FROM "es_raft_state_machine_meta" WHERE "key" = ?1"#,
        delete_from(ES_RAFT_STATE_MACHINE_META)
            .where_(col(KEY).eq(val("applied")))
            .build(),
    );
}

fn event_store_probes_to_e25(cases: &mut Cases) {
    cases.probe(
        "E-P1",
        "event_store.rs:173",
        r#"SELECT "log_index", "bytes", "unstored_delete_after", "unstored_ranges" FROM "es_bundles" LIMIT 0"#,
        select(BUNDLE_COLUMNS)
            .from(ES_BUNDLES)
            .limit(int_literal(0))
            .build(),
    );
    cases.probe(
        "E-P2",
        "event_store.rs:174",
        r#"SELECT "id", "log_index", "part", "topic", "event_kind", "headers", "part_start", "body_start", "part_end", "ingested_at", "delete_after", "deleted_by" FROM "es_events" LIMIT 0"#,
        select(EVENT_COLUMNS)
            .from(ES_EVENTS)
            .limit(int_literal(0))
            .build(),
    );
    cases.probe(
        "E-P3",
        "event_store.rs:176",
        r#"SELECT "log_index", "bytes", "unstored_delete_after", "unstored_ranges" FROM "es_checkpoint_staging_bundles" LIMIT 0"#,
        select(BUNDLE_COLUMNS)
            .from(ES_CHECKPOINT_STAGING_BUNDLES)
            .limit(int_literal(0))
            .build(),
    );
    cases.probe(
        "E-P4",
        "event_store.rs:178",
        r#"SELECT "id", "log_index", "part", "topic", "event_kind", "headers", "part_start", "body_start", "part_end", "ingested_at", "delete_after", "deleted_by" FROM "es_checkpoint_staging" LIMIT 0"#,
        select(EVENT_COLUMNS)
            .from(ES_CHECKPOINT_STAGING)
            .limit(int_literal(0))
            .build(),
    );
    cases.run(
        "E1",
        "event_store.rs:384",
        &[Text],
        r#"SELECT 1 FROM "es_events" WHERE "id" = ?1 LIMIT 1"#,
        select([int_literal(1)])
            .from(ES_EVENTS)
            .where_(col(ID).eq(val("id")))
            .limit(int_literal(1))
            .build(),
    );
    cases.run(
        "E2",
        "event_store.rs:392",
        &[Text],
        r#"SELECT 1 FROM "es_events" WHERE "id" = ?1 AND "deleted_by" IS NULL LIMIT 1"#,
        select([int_literal(1)])
            .from(ES_EVENTS)
            .where_(col(ID).eq(val("id")).and(col(DELETED_BY).is_null()))
            .limit(int_literal(1))
            .build(),
    );
    cases.run(
        "E3",
        "event_store.rs:416",
        &EVENT_BINDS,
        r#"INSERT INTO "es_events" ("id", "log_index", "part", "topic", "event_kind", "headers", "part_start", "body_start", "part_end", "ingested_at", "delete_after", "deleted_by") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) ON CONFLICT ("id") DO NOTHING"#,
        insert_into(ES_EVENTS)
            .columns(EVENT_COLUMNS)
            .values(event_values())
            .on_conflict([ID])
            .do_nothing()
            .build(),
    );
    for (shape, table, expected_e4, expected_e5) in [
        (
            "es_bundles",
            ES_BUNDLES,
            r#"INSERT OR REPLACE INTO "es_bundles" ("log_index", "bytes", "unstored_delete_after", "unstored_ranges") VALUES (?1, ?2, ?3, ?4)"#,
            r#"SELECT "log_index", "bytes", "unstored_delete_after", "unstored_ranges" FROM "es_bundles" WHERE "log_index" >= ?1 ORDER BY "log_index" LIMIT ?2"#,
        ),
        (
            "es_checkpoint_staging_bundles",
            ES_CHECKPOINT_STAGING_BUNDLES,
            r#"INSERT OR REPLACE INTO "es_checkpoint_staging_bundles" ("log_index", "bytes", "unstored_delete_after", "unstored_ranges") VALUES (?1, ?2, ?3, ?4)"#,
            r#"SELECT "log_index", "bytes", "unstored_delete_after", "unstored_ranges" FROM "es_checkpoint_staging_bundles" WHERE "log_index" >= ?1 ORDER BY "log_index" LIMIT ?2"#,
        ),
    ] {
        cases.shape(
            "E4",
            "event_store.rs:474",
            shape,
            &[Int, Blob, IntOrNull, TextOrNull],
            expected_e4,
            insert_into(&table)
                .or_replace()
                .columns(BUNDLE_COLUMNS)
                .values([val(1), val(vec![0u8; 4]), val(Some(5)), val(None::<&str>)])
                .build(),
        );
        cases.shape(
            "E5",
            "event_store.rs:529",
            shape,
            &[Int, Int],
            expected_e5,
            select(BUNDLE_COLUMNS)
                .from(&table)
                .where_(col(LOG_INDEX).ge(val(0)))
                .order_by([LOG_INDEX])
                .limit(val(10))
                .build(),
        );
    }
    cases.run(
        "E6",
        "event_store.rs:570",
        &[Blob, Int],
        r#"UPDATE "es_bundles" SET "bytes" = ?1 WHERE "log_index" = ?2"#,
        update(ES_BUNDLES)
            .set(BYTES, val(vec![0u8; 4]))
            .where_(col(LOG_INDEX).eq(val(1)))
            .build(),
    );
    cases.run(
        "E7",
        "event_store.rs:597",
        &[Int],
        r#"SELECT "part_start", "part_end" FROM "es_events" WHERE "log_index" = ?1"#,
        select([PART_START, PART_END])
            .from(ES_EVENTS)
            .where_(col(LOG_INDEX).eq(val(1)))
            .build(),
    );
    let log_index = param(1);
    cases.run(
        "E8",
        "event_store.rs:618",
        &[Int, Int],
        r#"DELETE FROM "es_bundles" WHERE "log_index" = ?1 AND ("unstored_delete_after" IS NULL OR "unstored_delete_after" < ?2) AND NOT EXISTS (SELECT 1 FROM "es_events" WHERE "log_index" = ?1)"#,
        delete_from(ES_BUNDLES)
            .where_(
                col(LOG_INDEX)
                    .eq(&log_index)
                    .and(
                        col(UNSTORED_DELETE_AFTER)
                            .is_null()
                            .or(col(UNSTORED_DELETE_AFTER).lt(val(100))),
                    )
                    .and(not_exists(
                        select([int_literal(1)])
                            .from(ES_EVENTS)
                            .where_(col(LOG_INDEX).eq(&log_index)),
                    )),
            )
            .build(),
    );
    cases.run(
        "E9",
        "event_store.rs:675",
        &[],
        r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."deleted_by" IS NULL ORDER BY "e"."log_index", "e"."part""#,
        select_events()
            .where_(live())
            .order_by([E.col(LOG_INDEX), E.col(PART)])
            .build(),
    );
    cases.run(
        "E10",
        "event_store.rs:691",
        &[Text, Text],
        r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."id" = ?1 AND "e"."topic" = ?2 AND "e"."deleted_by" IS NULL"#,
        select_events()
            .where_(
                E.col(ID)
                    .eq(val("id"))
                    .and(E.col(TOPIC).eq(val("topic")))
                    .and(live()),
            )
            .build(),
    );
    cases.run(
        "E11",
        "event_store.rs:708",
        &[Text],
        r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."id" = ?1 AND "e"."deleted_by" IS NULL"#,
        select_events()
            .where_(E.col(ID).eq(val("id")).and(live()))
            .build(),
    );
    cases.shape(
        "E12",
        "event_store.rs:760",
        "topic only",
        &[Text],
        r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."topic" = ?1 AND "e"."deleted_by" IS NULL ORDER BY "e"."log_index", "e"."part""#,
        e12(None, None, None),
    );
    cases.shape(
        "E12",
        "event_store.rs:760",
        "after",
        &[Text, Int],
        r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."topic" = ?1 AND "e"."deleted_by" IS NULL AND "e"."log_index" > ?2 ORDER BY "e"."log_index", "e"."part""#,
        e12(Some(1), None, None),
    );
    cases.shape(
        "E12",
        "event_store.rs:760",
        "after, up to, limit",
        &[Text, Int, Int, Int],
        r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."topic" = ?1 AND "e"."deleted_by" IS NULL AND "e"."log_index" > ?2 AND "e"."log_index" <= ?3 ORDER BY "e"."log_index", "e"."part" LIMIT ?4"#,
        e12(Some(1), Some(9), Some(100)),
    );
    for (shape, table, expected_e13) in [
        (
            "projection table",
            projection_table(),
            r#"SELECT count(*) FROM "metrics.health_projections""#,
        ),
        (
            "staging table",
            ES_CHECKPOINT_PROJECTION_STAGING,
            r#"SELECT count(*) FROM "es_checkpoint_projection_staging""#,
        ),
    ] {
        cases.shape(
            "E13",
            "event_store.rs:872",
            shape,
            &[],
            expected_e13,
            select([count_all()]).from(table).build(),
        );
    }
    for (shape, table, expected_e14) in [
        (
            "es_events",
            ES_EVENTS,
            r#"SELECT "id", "log_index", "part", "topic", "event_kind", "headers", "part_start", "body_start", "part_end", "ingested_at", "delete_after", "deleted_by" FROM "es_events" WHERE "log_index" >= ?1 AND ("log_index" > ?1 OR "part" > ?2) ORDER BY "log_index", "part" LIMIT ?3"#,
        ),
        (
            "es_checkpoint_staging",
            ES_CHECKPOINT_STAGING,
            r#"SELECT "id", "log_index", "part", "topic", "event_kind", "headers", "part_start", "body_start", "part_end", "ingested_at", "delete_after", "deleted_by" FROM "es_checkpoint_staging" WHERE "log_index" >= ?1 AND ("log_index" > ?1 OR "part" > ?2) ORDER BY "log_index", "part" LIMIT ?3"#,
        ),
    ] {
        let log_index = param(-1);
        cases.shape(
            "E14",
            "event_store.rs:898",
            shape,
            &[Int, Int, Int],
            expected_e14,
            select(EVENT_COLUMNS)
                .from(table)
                .where_(
                    col(LOG_INDEX)
                        .ge(&log_index)
                        .and(col(LOG_INDEX).gt(&log_index).or(col(PART).gt(val(-1)))),
                )
                .order_by([LOG_INDEX, PART])
                .limit(val(100))
                .build(),
        );
    }
    cases.run(
        "E15",
        "event_store.rs:921",
        &[Int, Int],
        r#"SELECT "id", "log_index", "part", "topic", "event_kind", "headers", "part_start", "body_start", "part_end", "ingested_at", "delete_after", "deleted_by" FROM "es_events" WHERE "log_index" = ?1 AND "part" > ?2 ORDER BY "part""#,
        select(EVENT_COLUMNS)
            .from(ES_EVENTS)
            .where_(col(LOG_INDEX).eq(val(1)).and(col(PART).gt(val(-1))))
            .order_by([PART])
            .build(),
    );
    // The original numbers the limit `?3` and the topic `?4`, and writes the topic first. The
    // builder numbers by first appearance, so with a topic the topic is `?3` and the limit `?4`.
    for (shape, topic, binds, values, expected_e16, expected_e17) in [
        (
            "any topic",
            None,
            &[Int, Int, Int][..],
            vec![int_value(5), int_value(-1), int_value(100)],
            r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."log_index" >= ?1 AND ("e"."log_index" > ?1 OR "e"."part" > ?2) AND "e"."deleted_by" IS NULL ORDER BY "e"."log_index", "e"."part" LIMIT ?3"#,
            r#"SELECT count(*) FROM (SELECT 1 FROM "es_events" AS "e" WHERE "e"."log_index" >= ?1 AND ("e"."log_index" > ?1 OR "e"."part" > ?2) AND "e"."deleted_by" IS NULL ORDER BY "e"."log_index", "e"."part" LIMIT ?3)"#,
        ),
        (
            "one topic",
            Some("topic"),
            &[Int, Int, Text, Int][..],
            vec![
                int_value(5),
                int_value(-1),
                text_value("topic"),
                int_value(100),
            ],
            r#"SELECT "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_events" AS "e" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "e"."log_index" >= ?1 AND ("e"."log_index" > ?1 OR "e"."part" > ?2) AND "e"."deleted_by" IS NULL AND "e"."topic" = ?3 ORDER BY "e"."log_index", "e"."part" LIMIT ?4"#,
            r#"SELECT count(*) FROM (SELECT 1 FROM "es_events" AS "e" WHERE "e"."log_index" >= ?1 AND ("e"."log_index" > ?1 OR "e"."part" > ?2) AND "e"."deleted_by" IS NULL AND "e"."topic" = ?3 ORDER BY "e"."log_index", "e"."part" LIMIT ?4)"#,
        ),
    ] {
        cases
            .shape(
                "E16",
                "event_store.rs:945",
                shape,
                binds,
                expected_e16,
                after(select_events(), topic).build(),
            )
            .values(values.clone());
        cases
            .shape(
                "E17",
                "event_store.rs:964",
                shape,
                binds,
                expected_e17,
                select([count_all()])
                    .from(after(
                        select([int_literal(1)]).from(ES_EVENTS.alias(E)),
                        topic,
                    ))
                    .build(),
            )
            .values(values);
    }
    cases.run(
        "E18",
        "event_store.rs:1010",
        &EVENT_BINDS,
        r#"INSERT INTO "es_checkpoint_staging" ("id", "log_index", "part", "topic", "event_kind", "headers", "part_start", "body_start", "part_end", "ingested_at", "delete_after", "deleted_by") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"#,
        insert_into(ES_CHECKPOINT_STAGING)
            .columns(EVENT_COLUMNS)
            .values(event_values())
            .build(),
    );
    for (id, cite, table, expected) in [
        (
            "E19",
            "event_store.rs:1022",
            ES_CHECKPOINT_STAGING,
            r#"DELETE FROM "es_checkpoint_staging""#,
        ),
        (
            "E20",
            "event_store.rs:1023",
            ES_CHECKPOINT_STAGING_BUNDLES,
            r#"DELETE FROM "es_checkpoint_staging_bundles""#,
        ),
        (
            "E21",
            "event_store.rs:1037",
            ES_LINK_EDGES,
            r#"DELETE FROM "es_link_edges""#,
        ),
        (
            "E22",
            "event_store.rs:1038",
            ES_EVENTS,
            r#"DELETE FROM "es_events""#,
        ),
        (
            "E23",
            "event_store.rs:1039",
            ES_BUNDLES,
            r#"DELETE FROM "es_bundles""#,
        ),
    ] {
        cases.run(id, cite, &[], expected, delete_from(table).build());
    }
    cases.run(
        "E24",
        "event_store.rs:1041",
        &[],
        r#"INSERT INTO "es_bundles" ("log_index", "bytes", "unstored_delete_after", "unstored_ranges") SELECT "log_index", "bytes", "unstored_delete_after", "unstored_ranges" FROM "es_checkpoint_staging_bundles""#,
        insert_into(ES_BUNDLES)
            .columns(BUNDLE_COLUMNS)
            .select(select(BUNDLE_COLUMNS).from(ES_CHECKPOINT_STAGING_BUNDLES))
            .build(),
    );
    cases.run(
        "E25",
        "event_store.rs:1101",
        &[Text, Text, Text],
        r#"INSERT INTO "es_link_edges" ("link_key", "target_id", "source_id") SELECT ?1, "id", ?2 FROM "es_events" WHERE "id" = ?3 AND "deleted_by" IS NULL"#,
        insert_into(ES_LINK_EDGES)
            .columns([LINK_KEY, TARGET_ID, SOURCE_ID])
            .select(
                select([val("physical"), col(ID), val("source")])
                    .from(ES_EVENTS)
                    .where_(col(ID).eq(val("target")).and(col(DELETED_BY).is_null())),
            )
            .build(),
    );
}

fn event_store_e26_to_e56(cases: &mut Cases) {
    cases.shape(
        "E26",
        "event_store.rs:1127",
        "any link key",
        &[Text],
        r#"SELECT "l"."link_key", "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_link_edges" AS "l" JOIN "es_events" AS "e" ON "e"."id" = "l"."source_id" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "l"."target_id" = ?1 ORDER BY "e"."log_index", "e"."part", "l"."link_key""#,
        e26(None),
    );
    cases.shape(
        "E26",
        "event_store.rs:1127",
        "one link key",
        &[Text, Text],
        r#"SELECT "l"."link_key", "e"."id", "e"."log_index", "e"."part", "e"."topic", "e"."event_kind", "e"."headers", "e"."part_start", "e"."body_start", "e"."part_end", "e"."ingested_at", "e"."delete_after", "e"."deleted_by", substr("b"."bytes", "e"."body_start" + 1, "e"."part_end" - "e"."body_start") FROM "es_link_edges" AS "l" JOIN "es_events" AS "e" ON "e"."id" = "l"."source_id" LEFT JOIN "es_bundles" AS "b" ON "b"."log_index" = "e"."log_index" WHERE "l"."target_id" = ?1 AND "l"."link_key" = ?2 ORDER BY "e"."log_index", "e"."part", "l"."link_key""#,
        e26(Some("physical")),
    );
    cases.run(
        "E27",
        "event_store.rs:1156",
        &[Text],
        r#"SELECT 1 FROM "sqlite_master" WHERE "type" = 'table' AND "name" = ?1 LIMIT 1"#,
        select([int_literal(1)])
            .from(SQLITE_MASTER)
            .where_(
                col(TYPE)
                    .eq(text_literal("table"))
                    .and(col(NAME).eq(val("es_events\"; DROP TABLE es_events--"))),
            )
            .limit(int_literal(1))
            .build(),
    );
    cases.run(
        "E28",
        "event_store.rs:1229",
        &[],
        r#"SELECT "id", "topic", "deleted_by" IS NULL, "log_index", "part_start", "part_end" FROM "es_events" WHERE "id" IN (SELECT "id" FROM "es_events" WHERE "delete_after" < 1700000000000 ORDER BY "delete_after", "id" LIMIT 500)"#,
        select([
            col(ID),
            col(TOPIC),
            col(DELETED_BY).is_null(),
            col(LOG_INDEX),
            col(PART_START),
            col(PART_END),
        ])
        .from(ES_EVENTS)
        .where_(col(ID).in_(doomed_ids(&ES_EVENTS, 1_700_000_000_000, 500)))
        .build(),
    );
    cases.run(
        "E29",
        "event_store.rs:1276",
        &[Text],
        r#"DELETE FROM "es_events" WHERE "id" = ?1"#,
        delete_from(ES_EVENTS).where_(col(ID).eq(val("id"))).build(),
    );
    cases.run(
        "E30",
        "event_store.rs:1296",
        &[Blob, Int, Text, Text],
        r#"UPDATE "es_events" SET "headers" = ?1, "delete_after" = ?2, "deleted_by" = ?3 WHERE "id" = ?4"#,
        update(ES_EVENTS)
            .set(HEADERS, val(b"[]".to_vec()))
            .set(DELETE_AFTER, val(100))
            .set(DELETED_BY, val("request"))
            .where_(col(ID).eq(val("id")))
            .build(),
    );
    for (shape, column, expected_e31) in [
        (
            "source_id",
            SOURCE_ID,
            r#"DELETE FROM "es_link_edges" WHERE "source_id" = ?1"#,
        ),
        (
            "target_id",
            TARGET_ID,
            r#"DELETE FROM "es_link_edges" WHERE "target_id" = ?1"#,
        ),
    ] {
        cases.shape(
            "E31",
            "event_store.rs:1309",
            shape,
            &[Text],
            expected_e31,
            delete_from(ES_LINK_EDGES)
                .where_(col(column).eq(val("id")))
                .build(),
        );
    }
    cases.run(
        "E32",
        "event_store.rs:1320",
        &[Int, Int],
        r#"SELECT "log_index", "bytes", "unstored_delete_after", "unstored_ranges" FROM "es_bundles" WHERE "unstored_delete_after" < ?1 ORDER BY "unstored_delete_after", "log_index" LIMIT ?2"#,
        select(BUNDLE_COLUMNS)
            .from(ES_BUNDLES)
            .where_(col(UNSTORED_DELETE_AFTER).lt(val(100)))
            .order_by([UNSTORED_DELETE_AFTER, LOG_INDEX])
            .limit(val(10))
            .build(),
    );
    cases.run(
        "E33",
        "event_store.rs:1338",
        &[Blob, Int],
        r#"UPDATE "es_bundles" SET "bytes" = ?1, "unstored_delete_after" = NULL, "unstored_ranges" = NULL WHERE "log_index" = ?2"#,
        update(ES_BUNDLES)
            .set(BYTES, val(vec![0u8; 4]))
            .set(UNSTORED_DELETE_AFTER, null())
            .set(UNSTORED_RANGES, null())
            .where_(col(LOG_INDEX).eq(val(1)))
            .build(),
    );
    for (shape, table, expected_e34) in [
        (
            "es_events",
            ES_EVENTS,
            r#"SELECT 1 FROM "es_events" WHERE "delete_after" < 1700000000000 LIMIT 1"#,
        ),
        (
            "projection table",
            projection_table(),
            r#"SELECT 1 FROM "metrics.health_projections" WHERE "delete_after" < 1700000000000 LIMIT 1"#,
        ),
    ] {
        cases.shape(
            "E34",
            "event_store.rs:1387",
            shape,
            &[],
            expected_e34,
            select([int_literal(1)])
                .from(table)
                .where_(col(DELETE_AFTER).lt(int_literal(1_700_000_000_000)))
                .limit(int_literal(1))
                .build(),
        );
    }
    cases.run(
        "E35",
        "event_store.rs:1396",
        &[],
        r#"SELECT 1 FROM "es_bundles" WHERE "unstored_delete_after" < 1700000000000 LIMIT 1"#,
        select([int_literal(1)])
            .from(ES_BUNDLES)
            .where_(col(UNSTORED_DELETE_AFTER).lt(int_literal(1_700_000_000_000)))
            .limit(int_literal(1))
            .build(),
    );
    cases.run(
        "E36",
        "event_store.rs:1444",
        &[Int, Int, Text, Text, Text],
        r#"INSERT INTO "es_evict_purges" ("log_index", "part", "request_id", "start_of_chain", "link_key") VALUES (?1, ?2, ?3, ?4, ?5)"#,
        insert_into(ES_EVICT_PURGES)
            .columns(PURGE_COLUMNS)
            .values([
                val(1),
                val(0),
                val("request"),
                val("start"),
                val("physical"),
            ])
            .build(),
    );
    cases.run(
        "E37",
        "event_store.rs:1476",
        &[],
        r#"SELECT "log_index", "part", "request_id", "start_of_chain", "link_key" FROM "es_evict_purges" ORDER BY "log_index", "part""#,
        select(PURGE_COLUMNS)
            .from(ES_EVICT_PURGES)
            .order_by([LOG_INDEX, PART])
            .build(),
    );
    cases.run(
        "E38",
        "event_store.rs:1487",
        &[],
        r#"SELECT "log_index", "part", "request_id", "start_of_chain", "link_key" FROM "es_evict_purges" ORDER BY "log_index", "part" LIMIT 1"#,
        select(PURGE_COLUMNS)
            .from(ES_EVICT_PURGES)
            .order_by([LOG_INDEX, PART])
            .limit(int_literal(1))
            .build(),
    );
    cases.run(
        "E39",
        "event_store.rs:1506",
        &[Text],
        r#"SELECT "log_index", "part", "request_id", "start_of_chain", "link_key" FROM "es_evict_purges" WHERE "request_id" = ?1 ORDER BY "log_index", "part" LIMIT 1"#,
        select(PURGE_COLUMNS)
            .from(ES_EVICT_PURGES)
            .where_(col(REQUEST_ID).eq(val("request")))
            .order_by([LOG_INDEX, PART])
            .limit(int_literal(1))
            .build(),
    );
    cases.run(
        "E40",
        "event_store.rs:1517",
        &[Int, Int],
        r#"DELETE FROM "es_evict_purges" WHERE "log_index" = ?1 AND "part" = ?2"#,
        delete_from(ES_EVICT_PURGES)
            .where_(col(LOG_INDEX).eq(val(1)).and(col(PART).eq(val(0))))
            .build(),
    );
    cases.run(
        "E41",
        "event_store.rs:1526",
        &[],
        r#"DELETE FROM "es_evict_purges""#,
        delete_from(ES_EVICT_PURGES).build(),
    );
    cases.run(
        "E42",
        "event_store.rs:1659",
        &[
            Int, Int, Text, Text, Int, Text, IntOrNull, IntOrNull, IntOrNull, IntOrNull, IntOrNull,
            IntOrNull, TextOrNull,
        ],
        r#"INSERT INTO "es_ttl_recalcs" ("log_index", "part", "request_id", "topic", "as_projection", "mode", "ttl_millis", "tombstone_ttl_millis", "delete_after", "tombstone_purge_after", "cursor_log_index", "cursor_part", "cursor_id") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"#,
        insert_into(ES_TTL_RECALCS)
            .columns(RECALC_COLUMNS)
            .values([
                val(1),
                val(0),
                val("request"),
                val("topic"),
                val(true),
                val("relative"),
                val(Some(1000)),
                val(None::<i64>),
                val(None::<i64>),
                val(None::<i64>),
                val(Some(5)),
                val(Some(0)),
                val(None::<&str>),
            ])
            .build(),
    );
    let recalcs = || select(RECALC_COLUMNS).from(ES_TTL_RECALCS);
    cases.shape(
        "E43",
        "event_store.rs:1720",
        "all, in order",
        &[],
        r#"SELECT "log_index", "part", "request_id", "topic", "as_projection", "mode", "ttl_millis", "tombstone_ttl_millis", "delete_after", "tombstone_purge_after", "cursor_log_index", "cursor_part", "cursor_id" FROM "es_ttl_recalcs" ORDER BY "log_index", "part""#,
        recalcs().order_by([LOG_INDEX, PART]).build(),
    );
    cases.shape(
        "E43",
        "event_store.rs:1725",
        "first",
        &[],
        r#"SELECT "log_index", "part", "request_id", "topic", "as_projection", "mode", "ttl_millis", "tombstone_ttl_millis", "delete_after", "tombstone_purge_after", "cursor_log_index", "cursor_part", "cursor_id" FROM "es_ttl_recalcs" ORDER BY "log_index", "part" LIMIT 1"#,
        recalcs()
            .order_by([LOG_INDEX, PART])
            .limit(int_literal(1))
            .build(),
    );
    cases.shape(
        "E43",
        "event_store.rs:1730",
        "by key",
        &[Int, Int],
        r#"SELECT "log_index", "part", "request_id", "topic", "as_projection", "mode", "ttl_millis", "tombstone_ttl_millis", "delete_after", "tombstone_purge_after", "cursor_log_index", "cursor_part", "cursor_id" FROM "es_ttl_recalcs" WHERE "log_index" = ?1 AND "part" = ?2"#,
        recalcs()
            .where_(col(LOG_INDEX).eq(val(1)).and(col(PART).eq(val(0))))
            .build(),
    );
    let recalc = |as_projection: i64| {
        col(LOG_INDEX)
            .eq(val(1))
            .and(col(PART).eq(val(0)))
            .and(col(AS_PROJECTION).eq(int_literal(as_projection)))
    };
    cases.run(
        "E44",
        "event_store.rs:1740",
        &[Int, Int, Int, Int],
        r#"UPDATE "es_ttl_recalcs" SET "cursor_log_index" = ?1, "cursor_part" = ?2 WHERE "log_index" = ?3 AND "part" = ?4 AND "as_projection" = 0"#,
        update(ES_TTL_RECALCS)
            .set(CURSOR_LOG_INDEX, val(5))
            .set(CURSOR_PART, val(0))
            .where_(recalc(0))
            .build(),
    );
    cases.run(
        "E45",
        "event_store.rs:1758",
        &[Text, Int, Int],
        r#"UPDATE "es_ttl_recalcs" SET "cursor_id" = ?1 WHERE "log_index" = ?2 AND "part" = ?3 AND "as_projection" = 1"#,
        update(ES_TTL_RECALCS)
            .set(CURSOR_ID, val("id"))
            .where_(recalc(1))
            .build(),
    );
    cases.run(
        "E46",
        "event_store.rs:1770",
        &[Int, Int],
        r#"DELETE FROM "es_ttl_recalcs" WHERE "log_index" = ?1 AND "part" = ?2"#,
        delete_from(ES_TTL_RECALCS)
            .where_(col(LOG_INDEX).eq(val(1)).and(col(PART).eq(val(0))))
            .build(),
    );
    cases.run(
        "E47",
        "event_store.rs:1779",
        &[],
        r#"DELETE FROM "es_ttl_recalcs""#,
        delete_from(ES_TTL_RECALCS).build(),
    );
    // The original numbers the limit `?4` and the two values of the lower bound `?5` and `?6`.
    // The builder numbers by first appearance, so the limit gets the last number. Every bind
    // after the topic is an integer, so the types alone cannot tell the two orders apart.
    cases.shape(
        "E48",
        "event_store.rs:1816",
        "no lower bound",
        &[Text, Int, Int, Int],
        r#"SELECT "id", "log_index", "part", "headers", "ingested_at" FROM "es_events" WHERE "topic" = ?1 AND "deleted_by" IS NULL AND ("log_index" < ?2 OR ("log_index" = ?2 AND "part" < ?3)) ORDER BY "log_index", "part" LIMIT ?4"#,
        e48(None),
    )
    .values([text_value("topic"), int_value(10), int_value(2), int_value(100)]);
    cases.shape(
        "E48",
        "event_store.rs:1816",
        "lower bound",
        &[Text, Int, Int, Int, Int, Int],
        r#"SELECT "id", "log_index", "part", "headers", "ingested_at" FROM "es_events" WHERE "topic" = ?1 AND "deleted_by" IS NULL AND ("log_index" < ?2 OR ("log_index" = ?2 AND "part" < ?3)) AND ("log_index" > ?4 OR ("log_index" = ?4 AND "part" > ?5)) ORDER BY "log_index", "part" LIMIT ?6"#,
        e48(Some((4, 5))),
    )
    .values([text_value("topic"), int_value(10), int_value(2), int_value(4), int_value(5), int_value(100)]);
    cases.run(
        "E49",
        "event_store.rs:1852",
        &[IntOrNull, Text],
        r#"UPDATE "es_events" SET "delete_after" = ?1 WHERE "id" = ?2"#,
        update(ES_EVENTS)
            .set(DELETE_AFTER, val(None::<i64>))
            .where_(col(ID).eq(val("id")))
            .build(),
    );
    cases.run(
        "E50",
        "event_store.rs:1862",
        &[Text, Text],
        r#"INSERT OR REPLACE INTO "es_group_config" ("key", "value") VALUES (?1, ?2)"#,
        insert_into(ES_GROUP_CONFIG)
            .or_replace()
            .columns([KEY, VALUE])
            .values([val("key"), val("value")])
            .build(),
    );
    cases.run(
        "E51",
        "event_store.rs:1871",
        &[Text],
        r#"SELECT "value" FROM "es_group_config" WHERE "key" = ?1"#,
        select([VALUE])
            .from(ES_GROUP_CONFIG)
            .where_(col(KEY).eq(val("key")))
            .build(),
    );
    cases.run(
        "E52",
        "event_store.rs:1883",
        &[],
        r#"SELECT "key", "value" FROM "es_group_config""#,
        select([KEY, VALUE]).from(ES_GROUP_CONFIG).build(),
    );
    cases.run(
        "E53",
        "event_store.rs:1894",
        &[],
        r#"DELETE FROM "es_group_config""#,
        delete_from(ES_GROUP_CONFIG).build(),
    );
    cases.run(
        "E54",
        "event_store.rs:1919",
        &[Text, Text],
        r#"WITH RECURSIVE "chain"("id") AS (SELECT ?1 UNION SELECT "e"."source_id" FROM "es_link_edges" AS "e" JOIN "chain" AS "c" ON "e"."target_id" = "c"."id" WHERE "e"."link_key" = ?2) SELECT count(*) FROM "es_events" WHERE "id" IN (SELECT "id" FROM "chain") AND "deleted_by" IS NULL"#,
        turso::with_recursive(Detached, chain())
            .select([count_all()])
            .from(ES_EVENTS)
            .where_(in_chain())
            .build(),
    );
    // One CTE value and one subselect value go into both statements, as `CHAIN_CTE` and
    // `DOOMED` do in the original.
    let chain = chain();
    let doomed = doomed_in_chain();
    cases.run(
        "E55",
        "event_store.rs:1964",
        &[Text, Text, Int],
        r#"WITH RECURSIVE "chain"("id") AS (SELECT ?1 UNION SELECT "e"."source_id" FROM "es_link_edges" AS "e" JOIN "chain" AS "c" ON "e"."target_id" = "c"."id" WHERE "e"."link_key" = ?2) SELECT "log_index", "part_start", "part_end" FROM "es_events" WHERE "id" IN (SELECT "id" FROM "es_events" WHERE "id" IN (SELECT "id" FROM "chain") AND "deleted_by" IS NULL ORDER BY "log_index" DESC, "part" DESC LIMIT ?3)"#,
        turso::with_recursive(Detached, chain.clone())
            .select([LOG_INDEX, PART_START, PART_END])
            .from(ES_EVENTS)
            .where_(col(ID).in_(doomed.clone()))
            .build(),
    );
    cases.run(
        "E56",
        "event_store.rs:1972",
        &[Text, Text, Int],
        r#"WITH RECURSIVE "chain"("id") AS (SELECT ?1 UNION SELECT "e"."source_id" FROM "es_link_edges" AS "e" JOIN "chain" AS "c" ON "e"."target_id" = "c"."id" WHERE "e"."link_key" = ?2) DELETE FROM "es_events" WHERE "id" IN (SELECT "id" FROM "es_events" WHERE "id" IN (SELECT "id" FROM "chain") AND "deleted_by" IS NULL ORDER BY "log_index" DESC, "part" DESC LIMIT ?3)"#,
        turso::with_recursive(Detached, chain)
            .delete()
            .from(ES_EVENTS)
            .where_(col(ID).in_(doomed))
            .build(),
    );
}

fn projection(cases: &mut Cases) {
    let table = projection_table();
    cases.add(
        How::RunLast,
        "P3",
        "projection.rs:242",
        "",
        &[],
        r#"DROP TABLE IF EXISTS "metrics.health_projections""#,
        turso::drop_table(Detached, &table).if_exists().build(),
    );
    cases.run(
        "P4",
        "projection.rs:262",
        &ROW_BINDS,
        r#"INSERT OR REPLACE INTO "metrics.health_projections" ("id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"#,
        insert_into(&table)
            .or_replace()
            .columns(ROW_COLUMNS)
            .values(row_values())
            .build(),
    );
    // `set_every_column` (`projection.rs:279@d363bf9`): the `SET` list is every row column
    // except `id`, so it is built from the column list at run time.
    let mut upsert = insert_into(&table)
        .columns(ROW_COLUMNS)
        .values(row_values())
        .on_conflict([ID])
        .do_update_set(SOURCE_INDEX, excluded(SOURCE_INDEX));
    for column in &ROW_COLUMNS[2..] {
        upsert = upsert.set(column, excluded(column));
    }
    cases.run(
        "P5",
        "projection.rs:327",
        &ROW_BINDS,
        r#"INSERT INTO "metrics.health_projections" ("id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) ON CONFLICT ("id") DO UPDATE SET "source_index" = excluded."source_index", "headers" = excluded."headers", "body" = excluded."body", "delete_after" = excluded."delete_after", "deleted_by" = excluded."deleted_by", "upserted_at" = excluded."upserted_at", "upserted_log_index" = excluded."upserted_log_index", "upserted_part" = excluded."upserted_part" WHERE excluded."source_index" > "metrics.health_projections"."source_index" RETURNING "id""#,
        upsert
            .where_(excluded(SOURCE_INDEX).gt(table.col(SOURCE_INDEX)))
            .returning([ID])
            .build(),
    );
    cases.run(
        "P6",
        "projection.rs:362",
        &[Text, Int],
        r#"DELETE FROM "metrics.health_projections" WHERE "id" = ?1 AND "source_index" < ?2"#,
        delete_from(&table)
            .where_(col(ID).eq(val("id")).and(col(SOURCE_INDEX).lt(val(7))))
            .build(),
    );
    cases.run(
        "P7",
        "projection.rs:368",
        &[Text],
        r#"SELECT 1 FROM "metrics.health_projections" WHERE "id" = ?1"#,
        select([int_literal(1)])
            .from(&table)
            .where_(col(ID).eq(val("id")))
            .build(),
    );
    let doomed = doomed_ids(&table, 1_700_000_000_000, 500);
    cases.run(
        "P8",
        "projection.rs:445",
        &[],
        r#"SELECT "id", "source_index" FROM "metrics.health_projections" WHERE "id" IN (SELECT "id" FROM "metrics.health_projections" WHERE "delete_after" < 1700000000000 ORDER BY "delete_after", "id" LIMIT 500) AND "deleted_by" IS NULL ORDER BY "delete_after", "id""#,
        select([ID, SOURCE_INDEX])
            .from(&table)
            .where_(col(ID).in_(doomed.clone()).and(col(DELETED_BY).is_null()))
            .order_by([DELETE_AFTER, ID])
            .build(),
    );
    for (shape, keeps_tombstones, expected_p9) in [
        (
            "every doomed row",
            false,
            r#"DELETE FROM "metrics.health_projections" WHERE "id" IN (SELECT "id" FROM "metrics.health_projections" WHERE "delete_after" < 1700000000000 ORDER BY "delete_after", "id" LIMIT 500)"#,
        ),
        (
            "tombstones only",
            true,
            r#"DELETE FROM "metrics.health_projections" WHERE "id" IN (SELECT "id" FROM "metrics.health_projections" WHERE "delete_after" < 1700000000000 ORDER BY "delete_after", "id" LIMIT 500) AND NOT ("deleted_by" IS NULL)"#,
        ),
    ] {
        cases.shape(
            "P9",
            "projection.rs:461",
            shape,
            &[],
            expected_p9,
            delete_from(&table)
                .where_(
                    col(ID)
                        .in_(doomed.clone())
                        .and_opt(keeps_tombstones.then(|| not(col(DELETED_BY).is_null()))),
                )
                .build(),
        );
    }
    // The original numbers the limit `?1`, although it comes last in the text, and the id `?4`.
    // The original numbers the limit `?1`. The builder numbers by first appearance: the two
    // position values, then the id if there is one, then the limit.
    //
    // With all rows and no id the `OR` is the whole condition, so the builder writes it without
    // the outer parentheses that the original has.
    cases.shape(
        "P10",
        "projection.rs:533",
        "all rows",
        &[Int, Int, Int],
        r#"SELECT "id", "upserted_at", "deleted_by" FROM "metrics.health_projections" WHERE "upserted_log_index" < ?1 OR ("upserted_log_index" = ?1 AND "upserted_part" < ?2) ORDER BY "id" LIMIT ?3"#,
        p10(RowClasses::All, None),
    )
    .values([int_value(10), int_value(0), int_value(100)]);
    cases.shape(
        "P10",
        "projection.rs:533",
        "all rows, after an id",
        &[Int, Int, Text, Int],
        r#"SELECT "id", "upserted_at", "deleted_by" FROM "metrics.health_projections" WHERE ("upserted_log_index" < ?1 OR ("upserted_log_index" = ?1 AND "upserted_part" < ?2)) AND "id" > ?3 ORDER BY "id" LIMIT ?4"#,
        p10(RowClasses::All, Some("id")),
    )
    .values([int_value(10), int_value(0), text_value("id"), int_value(100)]);
    cases.shape(
        "P10",
        "projection.rs:533",
        "live rows",
        &[Int, Int, Int],
        r#"SELECT "id", "upserted_at", "deleted_by" FROM "metrics.health_projections" WHERE ("upserted_log_index" < ?1 OR ("upserted_log_index" = ?1 AND "upserted_part" < ?2)) AND "deleted_by" IS NULL ORDER BY "id" LIMIT ?3"#,
        p10(RowClasses::Live, None),
    )
    .values([int_value(10), int_value(0), int_value(100)]);
    cases.shape(
        "P10",
        "projection.rs:533",
        "tombstones, after an id",
        &[Int, Int, Text, Int],
        r#"SELECT "id", "upserted_at", "deleted_by" FROM "metrics.health_projections" WHERE ("upserted_log_index" < ?1 OR ("upserted_log_index" = ?1 AND "upserted_part" < ?2)) AND NOT ("deleted_by" IS NULL) AND "id" > ?3 ORDER BY "id" LIMIT ?4"#,
        p10(RowClasses::Tombstones, Some("id")),
    )
    .values([int_value(10), int_value(0), text_value("id"), int_value(100)]);
    cases.run(
        "P11",
        "projection.rs:573",
        &[IntOrNull, Text],
        r#"UPDATE "metrics.health_projections" SET "delete_after" = ?1 WHERE "id" = ?2"#,
        update(&table)
            .set(DELETE_AFTER, val(Some(100)))
            .where_(col(ID).eq(val("id")))
            .build(),
    );
    cases.run(
        "P12",
        "projection.rs:635",
        &[Text],
        r#"SELECT "id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part" FROM "metrics.health_projections" WHERE "id" = ?1 AND "deleted_by" IS NULL"#,
        select(ROW_COLUMNS)
            .from(&table)
            .where_(col(ID).eq(val("id")).and(col(DELETED_BY).is_null()))
            .build(),
    );
    // The original numbers the limit `?1` and the id `?2`. In the builder's order the id, if
    // there is one, comes before the limit.
    cases.shape(
        "P13",
        "projection.rs:685",
        "no WHERE",
        &[Int],
        r#"SELECT "id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part" FROM "metrics.health_projections" ORDER BY "id" LIMIT ?1"#,
        p13(None, false),
    )
    .values([int_value(100)]);
    cases.shape(
        "P13",
        "projection.rs:685",
        "after an id",
        &[Text, Int],
        r#"SELECT "id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part" FROM "metrics.health_projections" WHERE "id" > ?1 ORDER BY "id" LIMIT ?2"#,
        p13(Some("id"), false),
    )
    .values([text_value("id"), int_value(100)]);
    cases.shape(
        "P13",
        "projection.rs:685",
        "live rows",
        &[Int],
        r#"SELECT "id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part" FROM "metrics.health_projections" WHERE "deleted_by" IS NULL ORDER BY "id" LIMIT ?1"#,
        p13(None, true),
    )
    .values([int_value(100)]);
    cases.shape(
        "P13",
        "projection.rs:685",
        "live rows after an id",
        &[Text, Int],
        r#"SELECT "id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part" FROM "metrics.health_projections" WHERE "id" > ?1 AND "deleted_by" IS NULL ORDER BY "id" LIMIT ?2"#,
        p13(Some("id"), true),
    )
    .values([text_value("id"), int_value(100)]);
    cases.run(
        "P14",
        "projection.rs:706",
        &[],
        r#"SELECT count(*) FROM "metrics.health_projections" WHERE "deleted_by" IS NULL"#,
        select([count_all()])
            .from(&table)
            .where_(col(DELETED_BY).is_null())
            .build(),
    );
    let mut staged_binds = vec![Text];
    staged_binds.extend(ROW_BINDS);
    let mut staged_columns = vec![PROJECTION_TYPE];
    staged_columns.extend(ROW_COLUMNS);
    let staged_columns: [Ident; 10] = staged_columns.try_into().expect("10 columns");
    let mut staged_values = vec![val("metrics.health")];
    staged_values.extend(row_values());
    let staged_values: [Expr; 10] = staged_values.try_into().expect("10 values");
    cases.run(
        "P16",
        "projection.rs:750",
        &staged_binds,
        r#"INSERT OR REPLACE INTO "es_checkpoint_projection_staging" ("projection_type", "id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"#,
        insert_into(ES_CHECKPOINT_PROJECTION_STAGING)
            .or_replace()
            .columns(staged_columns)
            .values(staged_values)
            .build(),
    );
    cases.run(
        "P17",
        "projection.rs:777",
        &[],
        r#"DELETE FROM "es_checkpoint_projection_staging""#,
        delete_from(ES_CHECKPOINT_PROJECTION_STAGING).build(),
    );
    cases.run(
        "P18",
        "projection.rs:787",
        &[],
        r#"DELETE FROM "metrics.health_projections""#,
        delete_from(&table).build(),
    );
    cases.run(
        "P19",
        "projection.rs:792",
        &[Text],
        r#"INSERT INTO "metrics.health_projections" ("id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part") SELECT "id", "source_index", "headers", "body", "delete_after", "deleted_by", "upserted_at", "upserted_log_index", "upserted_part" FROM "es_checkpoint_projection_staging" WHERE "projection_type" = ?1"#,
        insert_into(&table)
            .columns(ROW_COLUMNS)
            .select(
                select(ROW_COLUMNS)
                    .from(ES_CHECKPOINT_PROJECTION_STAGING)
                    .where_(col(PROJECTION_TYPE).eq(val("metrics.health"))),
            )
            .build(),
    );
}

fn cases() -> Vec<Case> {
    let mut cases = Cases::default();
    schema(&mut cases);
    turso_db_log_and_state_machine(&mut cases);
    event_store_probes_to_e25(&mut cases);
    event_store_e26_to_e56(&mut cases);
    projection(&mut cases);
    cases.0
}

#[test]
fn the_cases_cover_the_106_statements_of_the_inventory() {
    let expected: BTreeSet<&str> = INVENTORY.into_iter().collect();
    assert_eq!(expected.len(), 106, "an id is listed twice in INVENTORY");
    let built: BTreeSet<&str> = cases().iter().map(|case| case.id).collect();
    assert_eq!(built, expected);
    assert_eq!(
        cases()
            .iter()
            .filter(|case| case.how == How::Schema)
            .count(),
        19,
        "the schema is the 19 DDL statements"
    );
}

/// The words that a statement of the builder can start with. None of them starts transaction
/// control.
const FIRST_WORDS: [&str; 7] = [
    "SELECT", "WITH", "INSERT", "UPDATE", "DELETE", "CREATE", "DROP",
];

#[test]
fn every_statement_renders_its_expected_text_and_prepares_on_turso_with_its_binds() {
    let conn = Conn::open_in_memory();
    let mut cases = cases();
    // A stable sort: the schema first and the `DROP TABLE` last.
    cases.sort_by_key(|case| match case.how {
        How::Schema => 0,
        How::PrepareOnly | How::Run => 1,
        How::RunLast => 2,
    });

    for case in cases {
        let label = format!("{} ({}) {}", case.id, case.cite, case.shape);
        let sql = case.built.sql().to_owned();

        assert_eq!(sql, case.expected, "{label}: the rendered text");

        let first_word = sql.split(' ').next().unwrap_or_default();
        assert!(
            FIRST_WORDS.contains(&first_word),
            "{label}: the statement starts with {first_word:?}\n{sql}"
        );
        assert!(!sql.contains(';'), "{label}: the text has a `;`\n{sql}");

        let params = case.built.params();
        assert!(
            case.binds.len() == params.len()
                && case
                    .binds
                    .iter()
                    .zip(params)
                    .all(|(ty, value)| ty.accepts(value)),
            "{label}: the binds are {:?} in the builder's order, the statement carries {params:?}\n{sql}",
            case.binds,
        );
        if let Some(values) = &case.values {
            assert_eq!(
                params, values,
                "{label}: the values of the parameters\n{sql}"
            );
        }

        let run = case.how != How::PrepareOnly;
        let outcome = match case.built {
            Built::Rows(statement) => placeholders(statement.clone(), &conn).and_then(|()| {
                if run {
                    statement.prepare(&conn)?.query(|_row| Ok(()))
                } else {
                    Ok(())
                }
            }),
            Built::NoRows(statement) => placeholders(statement.clone(), &conn).and_then(|()| {
                if run {
                    statement.prepare(&conn)?.execute()
                } else {
                    Ok(())
                }
            }),
        };
        if let Err(e) = outcome {
            panic!("{label} failed on turso: {e}\n{sql}");
        }
    }
}

/// Prepares the statement and checks that turso finds as many parameters in its text as the
/// statement carries values.
fn placeholders<R: RowMode>(statement: Statement<Turso, R>, conn: &Conn) -> Result<(), LimboError> {
    let (prepared, params) = statement.prepare(conn)?.into_parts();
    assert_eq!(prepared.parameters_count(), params.len());
    Ok(())
}

/// event-sorcerer prepares a `SELECT ... LIMIT 0` to find out whether a table has the columns
/// of the current layout, so the statement must fail to prepare on a db with an older layout.
/// The builder quotes every name, and turso by default reads a quoted name that matches no
/// column as a string, so such a statement prepares even when a column is missing. The host
/// has to switch that reading off on its connection, as `Conn::open_in_memory` does.
#[test]
fn a_probe_for_a_missing_column_fails_only_with_double_quoted_strings_off() {
    let conn = Conn::open_in_memory();
    turso::create_table(&conn, ES_RAFT_LOG)
        .column(integer(LOG_INDEX).primary_key())
        .column(blob(Ident::from_static("entry_json")).not_null())
        .execute()
        .expect("create the older layout");
    let probe = || {
        select([LOG_INDEX, META_JSON, PAYLOAD])
            .from(ES_RAFT_LOG)
            .limit(int_literal(0))
            .build()
    };

    assert!(probe().prepare(&conn).is_err());

    conn.double_quoted_strings(true);
    assert!(probe().prepare(&conn).is_ok());
}
