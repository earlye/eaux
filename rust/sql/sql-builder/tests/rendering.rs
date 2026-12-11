//! The rules of rendering that the README documents, and the ownership of parameters. These
//! tests need no database.

use eaux_sql_builder::{
    Column, ColumnType, Detached, Error, Ident, Query, References, Value, all_of, any_of, col,
    common, exists, ident, int_literal, not, not_exists, null, param, text_literal, turso, val,
};

const T: Ident = Ident::from_static("t");
const A: Ident = Ident::from_static("a");
const B: Ident = Ident::from_static("b");

fn where_sql(condition: eaux_sql_builder::Expr) -> String {
    let statement = common::select(Detached, [A])
        .from(T)
        .where_(condition)
        .build();
    statement
        .sql()
        .as_str()
        .strip_prefix("SELECT \"a\" FROM \"t\" WHERE ")
        .expect("the head of the select")
        .to_owned()
}

#[test]
fn an_identifier_is_quoted_and_its_quotes_are_doubled() {
    let odd = Ident::new("we\"ird; DROP TABLE t; --").unwrap();
    let statement = common::select(Detached, [&odd]).from(&odd).build();
    assert_eq!(
        statement.sql().as_str(),
        "SELECT \"we\"\"ird; DROP TABLE t; --\" FROM \"we\"\"ird; DROP TABLE t; --\""
    );
}

#[test]
fn a_dot_does_not_split_an_identifier() {
    let table = Ident::new("metrics.health_projections").unwrap();
    let statement = common::select(Detached, [table.col(A)])
        .from(&table)
        .build();
    assert_eq!(
        statement.sql().as_str(),
        "SELECT \"metrics.health_projections\".\"a\" FROM \"metrics.health_projections\""
    );
}

#[test]
fn only_the_empty_name_and_a_name_with_nul_are_refused() {
    assert_eq!(Ident::new(""), Err(Error::EmptyIdentifier));
    assert_eq!(Ident::new("a\0b"), Err(Error::NulInIdentifier));
    for name in ["select", "a b", "ünïcode", "a;b", "a'b", " ", "1"] {
        assert_eq!(Ident::new(name).unwrap().as_str(), name);
    }
    assert_eq!(ident!("es_events"), Ident::new("es_events").unwrap());
}

#[test]
fn a_text_literal_is_quoted_and_its_quotes_are_doubled() {
    assert_eq!(
        where_sql(col(A).eq(text_literal("it's; COMMIT; --"))),
        "\"a\" = 'it''s; COMMIT; --'"
    );
}

#[test]
fn literals_are_written_into_the_text_and_values_are_not() {
    let statement = common::select(Detached, [A])
        .from(T)
        .where_(col(A).eq(int_literal(-5)).and(col(B).eq(val("x"))))
        .limit(int_literal(1))
        .build();
    assert_eq!(
        statement.sql().as_str(),
        "SELECT \"a\" FROM \"t\" WHERE \"a\" = -5 AND \"b\" = ?1 LIMIT 1"
    );
    assert_eq!(statement.params(), [Value::Text("x".into())]);
}

#[test]
fn parentheses_follow_the_structure_of_the_expression() {
    let a = || col(A).eq(int_literal(1));
    let b = || col(B).eq(int_literal(2));
    assert_eq!(
        where_sql(a().and(b()).and(a())),
        "\"a\" = 1 AND \"b\" = 2 AND \"a\" = 1"
    );
    assert_eq!(
        where_sql(a().or(b()).and(a())),
        "(\"a\" = 1 OR \"b\" = 2) AND \"a\" = 1"
    );
    assert_eq!(
        where_sql(a().or(b().and(a()))),
        "\"a\" = 1 OR (\"b\" = 2 AND \"a\" = 1)"
    );
    assert_eq!(where_sql(not(a().or(b()))), "NOT (\"a\" = 1 OR \"b\" = 2)");
    assert_eq!(
        where_sql(a().and(not(b()))),
        "\"a\" = 1 AND NOT (\"b\" = 2)"
    );
    assert_eq!(
        where_sql(
            col(A)
                .minus(col(B).minus(int_literal(1)))
                .lt(col(A).plus(int_literal(1)))
        ),
        "\"a\" - (\"b\" - 1) < \"a\" + 1"
    );
    assert_eq!(where_sql(a().eq(b())), "(\"a\" = 1) = (\"b\" = 2)");
    assert_eq!(where_sql(a().is_null()), "(\"a\" = 1) IS NULL");
    assert_eq!(
        where_sql(exists(common::select(Detached, [int_literal(1)]).from(T))),
        "EXISTS (SELECT 1 FROM \"t\")"
    );
}

fn one_from_t() -> Query {
    common::select(Detached, [int_literal(1)]).from(T).into()
}

/// `NOT` binds more weakly than `IS NULL`, a comparison and `+`. Without the parentheses a
/// database reads `NOT EXISTS (...) IS NULL` as `NOT (EXISTS (...) IS NULL)`.
#[test]
fn a_negated_exists_is_put_in_parentheses_as_an_operand() {
    assert_eq!(
        where_sql(not_exists(one_from_t()).is_null()),
        "(NOT EXISTS (SELECT 1 FROM \"t\")) IS NULL"
    );
    assert_eq!(
        where_sql(col(A).eq(not_exists(one_from_t()))),
        "\"a\" = (NOT EXISTS (SELECT 1 FROM \"t\"))"
    );
    assert_eq!(
        where_sql(not_exists(one_from_t()).eq(col(A))),
        "(NOT EXISTS (SELECT 1 FROM \"t\")) = \"a\""
    );
    assert_eq!(
        where_sql(not_exists(one_from_t()).plus(int_literal(1)).gt(col(A))),
        "(NOT EXISTS (SELECT 1 FROM \"t\")) + 1 > \"a\""
    );
    assert_eq!(
        where_sql(col(A).in_(one_from_t()).and(not_exists(one_from_t()))),
        "\"a\" IN (SELECT 1 FROM \"t\") AND NOT EXISTS (SELECT 1 FROM \"t\")"
    );
    assert_eq!(
        where_sql(col(A).is_null().or(not_exists(one_from_t()))),
        "\"a\" IS NULL OR NOT EXISTS (SELECT 1 FROM \"t\")"
    );
    assert_eq!(
        where_sql(exists(one_from_t()).is_null()),
        "EXISTS (SELECT 1 FROM \"t\") IS NULL"
    );
}

#[test]
fn not_is_put_in_parentheses_as_an_operand() {
    let b = || col(B).eq(int_literal(2));
    assert_eq!(where_sql(col(A).eq(not(b()))), "\"a\" = (NOT (\"b\" = 2))");
    assert_eq!(where_sql(not(b()).eq(col(A))), "(NOT (\"b\" = 2)) = \"a\"");
    assert_eq!(
        where_sql(col(A).plus(not(b())).gt(int_literal(0))),
        "\"a\" + (NOT (\"b\" = 2)) > 0"
    );
    assert_eq!(where_sql(not(b()).is_null()), "(NOT (\"b\" = 2)) IS NULL");
    assert_eq!(where_sql(not(not(b()))), "NOT (NOT (\"b\" = 2))");
}

#[test]
fn is_null_and_in_are_put_in_parentheses_as_operands() {
    assert_eq!(
        where_sql(col(A).eq(col(B).is_null())),
        "\"a\" = (\"b\" IS NULL)"
    );
    assert_eq!(
        where_sql(col(B).is_null().eq(col(A))),
        "(\"b\" IS NULL) = \"a\""
    );
    assert_eq!(
        where_sql(col(A).plus(col(B).is_null()).gt(int_literal(0))),
        "\"a\" + (\"b\" IS NULL) > 0"
    );
    assert_eq!(
        where_sql(col(B).is_null().is_null()),
        "(\"b\" IS NULL) IS NULL"
    );
    assert_eq!(where_sql(not(col(B).is_null())), "NOT (\"b\" IS NULL)");
    assert_eq!(
        where_sql(col(A).lt(col(B)).is_null()),
        "(\"a\" < \"b\") IS NULL"
    );
    assert_eq!(
        where_sql(col(A).in_(one_from_t()).is_null()),
        "(\"a\" IN (SELECT 1 FROM \"t\")) IS NULL"
    );
    assert_eq!(
        where_sql(col(B).eq(col(A).in_(one_from_t()))),
        "\"b\" = (\"a\" IN (SELECT 1 FROM \"t\"))"
    );
    assert_eq!(
        where_sql(not(col(A).in_(one_from_t()))),
        "NOT (\"a\" IN (SELECT 1 FROM \"t\"))"
    );
}

#[test]
fn optional_conditions_combine_at_run_time() {
    assert!(all_of([]).is_none());
    assert!(any_of([]).is_none());
    let none: Option<eaux_sql_builder::Expr> = None;
    assert_eq!(where_sql(col(A).is_null().and_opt(none)), "\"a\" IS NULL");
    assert_eq!(
        where_sql(col(A).is_null().and_opt(Some(col(B).is_null()))),
        "\"a\" IS NULL AND \"b\" IS NULL"
    );
    let no_where = common::select(Detached, [A])
        .from(T)
        .where_opt(all_of([]))
        .limit_opt(None::<eaux_sql_builder::Expr>)
        .build();
    assert_eq!(no_where.sql().as_str(), "SELECT \"a\" FROM \"t\"");
}

#[test]
fn placeholders_are_numbered_in_the_order_of_first_appearance() {
    let twice = param(7);
    let statement = common::select(Detached, [A])
        .from(T)
        .where_(
            col(A)
                .eq(val("first"))
                .and(col(B).gt(&twice))
                .and(col(A).lt(&twice))
                .and(col(B).eq(val(None::<i64>))),
        )
        .build();
    assert_eq!(
        statement.sql().as_str(),
        "SELECT \"a\" FROM \"t\" WHERE \"a\" = ?1 AND \"b\" > ?2 AND \"a\" < ?2 AND \"b\" = ?3"
    );
    assert_eq!(
        statement.params(),
        [Value::Text("first".into()), Value::Integer(7), Value::Null]
    );
}

#[test]
fn a_fragment_that_is_used_twice_keeps_its_parameter_in_each_statement() {
    let limit = param(10);
    let picked = common::select(Detached, [A])
        .from(T)
        .where_(col(B).lt(val(5)))
        .limit(&limit);
    let read = common::select(Detached, [A, B])
        .from(T)
        .where_(col(A).in_(picked.clone()))
        .build();
    let remove = common::delete(Detached)
        .from(T)
        .where_(col(A).in_(picked))
        .build();
    assert!(read.sql().as_str().ends_with("WHERE \"b\" < ?1 LIMIT ?2)"));
    assert!(
        remove
            .sql()
            .as_str()
            .ends_with("WHERE \"b\" < ?1 LIMIT ?2)")
    );
    let expected = [Value::Integer(5), Value::Integer(10)];
    assert_eq!(read.params(), expected);
    assert_eq!(remove.params(), expected);
}

#[test]
fn a_bound_blob_keeps_its_allocation() {
    let blob = vec![7u8; 1024];
    let allocation = blob.as_ptr();
    let statement = common::insert_into(Detached, T)
        .columns([A, B])
        .values([val(1), val(blob)])
        .build();
    let Value::Blob(bound) = &statement.params()[1] else {
        panic!("the blob should bind as a blob");
    };
    assert_eq!(bound.as_ptr(), allocation);
}

#[test]
fn plain_rust_values_convert() {
    assert_eq!(Value::from(true), Value::Integer(1));
    assert_eq!(Value::from(false), Value::Integer(0));
    assert_eq!(Value::from(3u32), Value::Integer(3));
    assert_eq!(Value::from(1.5), Value::Real(1.5));
    assert_eq!(Value::from("s"), Value::Text("s".into()));
    assert_eq!(Value::from(&b"b"[..]), Value::Blob(vec![b'b']));
    assert_eq!(Value::from(None::<String>), Value::Null);
    assert_eq!(Value::from(Some(2i64)), Value::Integer(2));
}

#[test]
fn each_kind_of_statement_renders_in_its_documented_form() {
    let insert = turso::insert_into(Detached, T)
        .or_replace()
        .columns([A, B])
        .values([val(1), null()])
        .build();
    assert_eq!(
        insert.sql().as_str(),
        "INSERT OR REPLACE INTO \"t\" (\"a\", \"b\") VALUES (?1, NULL)"
    );

    let update = common::update(Detached, T)
        .set(A, val(1))
        .set(B, null())
        .where_(col(A).eq(val(2)))
        .returning([A])
        .build();
    assert_eq!(
        update.sql().as_str(),
        "UPDATE \"t\" SET \"a\" = ?1, \"b\" = NULL WHERE \"a\" = ?2 RETURNING \"a\""
    );

    let index = common::create_index(Detached, ident!("t_a"))
        .on(T, [A, B])
        .build();
    assert_eq!(
        index.sql().as_str(),
        "CREATE INDEX \"t_a\" ON \"t\" (\"a\", \"b\")"
    );

    // Each `references` call adds a clause. The clauses keep the order of the calls, and they
    // come after `NOT NULL` whatever the order of the calls.
    let table = common::create_table(Detached, T)
        .column(
            Column::new(A, ColumnType::Integer)
                .references(References::new(ident!("p"), ident!("id")))
                .references(References::new(ident!("q"), ident!("id")).on_delete_cascade())
                .not_null(),
        )
        .build();
    assert_eq!(
        table.sql().as_str(),
        "CREATE TABLE \"t\" (\"a\" INTEGER NOT NULL REFERENCES \"p\" (\"id\") REFERENCES \"q\" (\"id\") ON DELETE CASCADE)"
    );

    let drop = common::drop_table(Detached, T).build();
    assert_eq!(drop.sql().as_str(), "DROP TABLE \"t\"");

    let ordered = common::select(Detached, [A])
        .from(T.alias(ident!("x")))
        .order_by([col(A).asc(), col(B).desc()])
        .build();
    assert_eq!(
        ordered.sql().as_str(),
        "SELECT \"a\" FROM \"t\" AS \"x\" ORDER BY \"a\" ASC, \"b\" DESC"
    );
}
