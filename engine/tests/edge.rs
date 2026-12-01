use parth_db::exec::{execute, QueryResult};
use parth_db::table::Database;
use parth_db::value::Value;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pd_edge_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn q(db: &Database, sql: &str) -> QueryResult {
    execute(db, sql).unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn count(db: &Database, table: &str) -> usize {
    q(db, &format!("SELECT * FROM {table}")).rows.len()
}

#[test]
fn rows_survive_reopen_in_key_order() {
    let dir = temp_dir("reopen");
    {
        let db = Database::open(&dir).unwrap();
        q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
        for id in (0..300).rev() {
            q(&db, &format!("INSERT INTO t VALUES ({id}, 'row {id}')"));
        }
    }
    let db = Database::open(&dir).unwrap();
    let result = q(&db, "SELECT id FROM t");
    assert_eq!(result.rows.len(), 300);
    let ids: Vec<i64> = result
        .rows
        .iter()
        .map(|r| match r[0] {
            Value::Int(n) => n,
            ref other => panic!("not an int: {other:?}"),
        })
        .collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn duplicate_primary_key_is_rejected_and_keeps_old_row() {
    let dir = temp_dir("dup");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'first')");
    assert!(execute(&db, "INSERT INTO t VALUES (1, 'second')").is_err());
    let result = q(&db, "SELECT label FROM t WHERE id = 1");
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0][0], Value::Text("first".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn null_primary_key_is_rejected() {
    let dir = temp_dir("nullpk");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
    assert!(execute(&db, "INSERT INTO t VALUES (NULL, 'x')").is_err());
    assert_eq!(count(&db, "t"), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn oversized_row_is_rejected_without_changing_table() {
    let dir = temp_dir("big");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'small')");
    let big = "x".repeat(2000000);
    assert!(execute(&db, &format!("INSERT INTO t VALUES (2, '{big}')")).is_err());
    assert_eq!(count(&db, "t"), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_statements_return_errors_and_change_nothing() {
    let dir = temp_dir("bad");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'a')");
    assert!(execute(&db, "SELEC * FROM t").is_err());
    assert!(execute(&db, "SELECT * FROM missing").is_err());
    assert!(execute(&db, "INSERT INTO t VALUES (2)").is_err());
    assert!(execute(&db, "CREATE TABLE t (id INT PRIMARY KEY)").is_err());
    assert!(execute(&db, "CREATE TABLE u (a INT, b INT)").is_err());
    assert!(execute(&db, "").is_err());
    assert_eq!(count(&db, "t"), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dropped_table_can_be_recreated_empty() {
    let dir = temp_dir("drop");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'a'), (2, 'b')");
    q(&db, "DROP TABLE t");
    assert!(execute(&db, "SELECT * FROM t").is_err());
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
    assert_eq!(count(&db, "t"), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_then_reopen_keeps_only_survivors() {
    let dir = temp_dir("delete");
    {
        let db = Database::open(&dir).unwrap();
        q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
        for id in 0..100 {
            q(&db, &format!("INSERT INTO t VALUES ({id}, 'v')"));
        }
        q(&db, "DELETE FROM t WHERE id >= 10");
    }
    let db = Database::open(&dir).unwrap();
    assert_eq!(count(&db, "t"), 10);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quotes_and_unicode_text_round_trip() {
    let dir = temp_dir("text");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, label TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'it''s')");
    q(&db, "INSERT INTO t VALUES (2, 'नमस्ते')");
    let result = q(&db, "SELECT label FROM t ORDER BY id");
    assert_eq!(result.rows[0][0], Value::Text("it's".to_string()));
    assert_eq!(result.rows[1][0], Value::Text("नमस्ते".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn create_table_rejects_bad_definitions() {
    let dir = temp_dir("badddl");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, v TEXT)");
    assert!(execute(&db, "CREATE TABLE t (id INT PRIMARY KEY)").is_err());
    assert!(execute(&db, "CREATE TABLE d (a INT PRIMARY KEY, a TEXT)").is_err());
    assert!(execute(&db, "CREATE TABLE p (a INT PRIMARY KEY, b INT PRIMARY KEY)").is_err());
    assert!(execute(&db, "CREATE TABLE z ()").is_err());
    q(&db, "INSERT INTO t VALUES (1, 'x')");
    assert_eq!(q(&db, "SELECT * FROM t").rows.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn bad_inserts_leave_table_unchanged() {
    let dir = temp_dir("badins");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, v TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'a')");
    assert!(execute(&db, "INSERT INTO t VALUES (1, 'dup')").is_err());
    assert!(execute(&db, "INSERT INTO t VALUES (NULL, 'nopk')").is_err());
    assert!(execute(&db, "INSERT INTO t VALUES (2)").is_err());
    assert!(execute(&db, "INSERT INTO t VALUES (3, 'a', 'extra')").is_err());
    assert!(execute(&db, "INSERT INTO t VALUES (4, 'ok'), (1, 'dup')").is_err());
    let result = q(&db, "SELECT id, v FROM t");
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0][1], Value::Text("a".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn bad_updates_and_deletes_change_nothing() {
    let dir = temp_dir("badupd");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT, v TEXT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, 10, 'a'), (2, 20, 'b'), (3, 30, 'c')",
    );
    assert!(execute(&db, "UPDATE t SET nope = 1").is_err());
    assert!(execute(&db, "UPDATE t SET n = 'text'").is_err());
    assert!(execute(&db, "UPDATE t SET id = 1 WHERE id = 2").is_err());
    assert!(execute(&db, "DELETE FROM t WHERE nope = 1").is_err());
    assert!(execute(&db, "DELETE FROM missing").is_err());
    let result = q(&db, "SELECT SUM(n) FROM t");
    assert_eq!(result.rows[0][0], Value::Int(60));
    q(&db, "UPDATE t SET n = 0 WHERE id = 99");
    q(&db, "DELETE FROM t WHERE id = 99");
    assert_eq!(q(&db, "SELECT * FROM t").rows.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn limit_and_offset_edges() {
    let dir = temp_dir("limedge");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, v TEXT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, 'a'), (2, 'b'), (3, 'c'), (4, 'd')",
    );
    assert_eq!(q(&db, "SELECT id FROM t ORDER BY id LIMIT 0").rows.len(), 0);
    assert_eq!(
        q(&db, "SELECT id FROM t ORDER BY id LIMIT 100").rows.len(),
        4
    );
    assert_eq!(
        q(&db, "SELECT id FROM t ORDER BY id LIMIT 2 OFFSET 3")
            .rows
            .len(),
        1
    );
    assert_eq!(
        q(&db, "SELECT id FROM t ORDER BY id LIMIT 2 OFFSET 4")
            .rows
            .len(),
        0
    );
    assert_eq!(
        q(&db, "SELECT id FROM t ORDER BY id LIMIT 2 OFFSET 99")
            .rows
            .len(),
        0
    );
    let result = q(&db, "SELECT id FROM t ORDER BY id DESC LIMIT 1 OFFSET 1");
    assert_eq!(result.rows[0][0], Value::Int(3));
    assert!(execute(&db, "SELECT id FROM t LIMIT -1").is_err());
    assert!(execute(&db, "SELECT id FROM t LIMIT 'x'").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn aggregates_on_empty_and_all_null_tables() {
    let dir = temp_dir("aggempty");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    let result = q(
        &db,
        "SELECT COUNT(*), COUNT(n), SUM(n), MIN(n), MAX(n) FROM t",
    );
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0][0], Value::Int(0));
    assert_eq!(result.rows[0][1], Value::Int(0));
    assert_eq!(result.rows[0][2], Value::Null);
    assert_eq!(result.rows[0][3], Value::Null);
    assert_eq!(result.rows[0][4], Value::Null);
    q(&db, "INSERT INTO t VALUES (1, NULL), (2, NULL)");
    let result = q(&db, "SELECT COUNT(*), COUNT(n), SUM(n), MAX(n) FROM t");
    assert_eq!(result.rows[0][0], Value::Int(2));
    assert_eq!(result.rows[0][1], Value::Int(0));
    assert_eq!(result.rows[0][2], Value::Null);
    assert_eq!(result.rows[0][3], Value::Null);
    assert_eq!(q(&db, "SELECT n, COUNT(*) FROM t GROUP BY n").rows.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn empty_string_is_not_null_and_text_compares_bytewise() {
    let dir = temp_dir("emptystr");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, s TEXT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, ''), (2, NULL), (3, 'a'), (4, 'B'), (5, 'b')",
    );
    assert_eq!(q(&db, "SELECT id FROM t WHERE s IS NULL").rows.len(), 1);
    assert_eq!(q(&db, "SELECT id FROM t WHERE s IS NOT NULL").rows.len(), 4);
    assert_eq!(q(&db, "SELECT id FROM t WHERE s = ''").rows.len(), 1);
    assert_eq!(q(&db, "SELECT id FROM t WHERE s < 'a'").rows.len(), 2);
    assert_eq!(q(&db, "SELECT id FROM t WHERE s = 'b'").rows.len(), 1);
    let result = q(&db, "SELECT id FROM t WHERE s IS NOT NULL ORDER BY s");
    let ids: Vec<Value> = result.rows.iter().map(|r| r[0].clone()).collect();
    assert_eq!(
        ids,
        vec![Value::Int(1), Value::Int(4), Value::Int(3), Value::Int(5)]
    );
    assert_eq!(q(&db, "SELECT COUNT(s) FROM t").rows[0][0], Value::Int(4));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn in_and_between_with_nulls_and_reversed_bounds() {
    let dir = temp_dir("inbetw");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, 5), (2, NULL), (3, 10), (4, 15)",
    );
    assert_eq!(q(&db, "SELECT id FROM t WHERE n IN (5, 10)").rows.len(), 2);
    assert_eq!(
        q(&db, "SELECT id FROM t WHERE n IN (5, NULL)").rows.len(),
        1
    );
    assert_eq!(
        q(&db, "SELECT id FROM t WHERE n NOT IN (5, 10)").rows.len(),
        1
    );
    assert_eq!(
        q(&db, "SELECT id FROM t WHERE n NOT IN (5, NULL)")
            .rows
            .len(),
        0
    );
    assert_eq!(
        q(&db, "SELECT id FROM t WHERE n BETWEEN 5 AND 10")
            .rows
            .len(),
        2
    );
    assert_eq!(
        q(&db, "SELECT id FROM t WHERE n BETWEEN 10 AND 5")
            .rows
            .len(),
        0
    );
    assert_eq!(
        q(&db, "SELECT id FROM t WHERE n NOT BETWEEN 5 AND 10")
            .rows
            .len(),
        1
    );
    assert_eq!(q(&db, "SELECT id FROM t WHERE n != 5").rows.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn trailing_semicolon_and_case_insensitive_keywords() {
    let dir = temp_dir("semicase");
    let db = Database::open(&dir).unwrap();
    q(&db, "create table t (id int primary key, v text);");
    q(&db, "insert into t values (1, 'x');");
    assert_eq!(q(&db, "select * from t where id = 1;").rows.len(), 1);
    assert_eq!(q(&db, "SeLeCt Count(*) FrOm t").rows[0][0], Value::Int(1));
    assert!(execute(&db, "SELECT * FROM t;;").is_err());
    assert!(execute(&db, "").is_err());
    assert!(execute(&db, "   ;").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn delete_all_then_reinsert_same_keys() {
    let dir = temp_dir("delreins");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, v TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'a'), (2, 'b'), (3, 'c')");
    q(&db, "DELETE FROM t");
    assert_eq!(q(&db, "SELECT COUNT(*) FROM t").rows[0][0], Value::Int(0));
    q(&db, "INSERT INTO t VALUES (1, 'z'), (2, 'y')");
    let result = q(&db, "SELECT id, v FROM t ORDER BY id");
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0][1], Value::Text("z".to_string()));
    drop(db);
    let db = Database::open(&dir).unwrap();
    let result = q(&db, "SELECT id, v FROM t ORDER BY id");
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[1][1], Value::Text("y".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn group_by_two_columns_with_null() {
    let dir = temp_dir("grp2null");
    let db = Database::open(&dir).unwrap();
    q(
        &db,
        "CREATE TABLE t (id INT PRIMARY KEY, a TEXT, b TEXT, n INT)",
    );
    q(&db, "INSERT INTO t VALUES (1, 'x', 'p', 1), (2, 'x', 'p', 2), (3, 'x', NULL, 3), (4, 'x', NULL, 4), (5, NULL, 'p', 5)");
    let result = q(&db, "SELECT a, b, COUNT(*), SUM(n) FROM t GROUP BY a, b");
    assert_eq!(result.rows.len(), 3);
    let mut sums: Vec<Value> = result.rows.iter().map(|r| r[3].clone()).collect();
    sums.sort_by_key(|v| match v {
        Value::Int(i) => *i,
        _ => 0,
    });
    assert_eq!(sums, vec![Value::Int(3), Value::Int(5), Value::Int(7)]);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn like_underscore_matches_one_unicode_character() {
    let dir = temp_dir("likeuni");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, s TEXT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, 'hello'), (2, 'h\u{e9}llo'), (3, 'h\u{1f600}llo'), (4, 'hllo')",
    );
    let result = q(&db, "SELECT id FROM t WHERE s LIKE 'h_llo' ORDER BY id");
    assert_eq!(result.rows.len(), 3);
    assert_eq!(result.rows[2][0], Value::Int(3));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn comparing_int_column_to_text_literal_is_rejected() {
    let dir = temp_dir("cmptype");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, s TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'a'), (2, 'b')");
    assert!(execute(&db, "SELECT id FROM t WHERE id = 'a'").is_err());
    assert!(execute(&db, "SELECT id FROM t WHERE s = 1").is_err());
    assert_eq!(q(&db, "SELECT COUNT(*) FROM t").rows[0][0], Value::Int(2));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn having_on_aggregate_missing_from_select_list() {
    let dir = temp_dir("havingmiss");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, g TEXT, n INT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, 'a', 1), (2, 'a', 5), (3, 'b', 2), (4, 'c', NULL)",
    );
    let result = q(
        &db,
        "SELECT g FROM t GROUP BY g HAVING SUM(n) > 2 ORDER BY g",
    );
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0][0], Value::Text("a".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn distinct_on_two_columns_treats_nulls_as_equal() {
    let dir = temp_dir("distnull");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, a TEXT, b TEXT)");
    q(&db, "INSERT INTO t VALUES (1, 'x', NULL), (2, 'x', NULL), (3, NULL, NULL), (4, NULL, NULL), (5, 'x', 'y')");
    let result = q(&db, "SELECT DISTINCT a, b FROM t");
    assert_eq!(result.rows.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn order_by_places_nulls_consistently_in_both_directions() {
    let dir = temp_dir("ordnull");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, 5), (2, NULL), (3, 1), (4, NULL)",
    );
    let asc = q(&db, "SELECT n FROM t ORDER BY n ASC");
    let desc = q(&db, "SELECT n FROM t ORDER BY n DESC");
    assert_eq!(asc.rows.len(), 4);
    assert_eq!(desc.rows.len(), 4);
    assert_eq!(asc.rows[0][0], Value::Null);
    assert_eq!(asc.rows[1][0], Value::Null);
    assert_eq!(asc.rows[2][0], Value::Int(1));
    assert_eq!(asc.rows[3][0], Value::Int(5));
    assert_eq!(desc.rows[0][0], Value::Int(5));
    assert_eq!(desc.rows[2][0], Value::Null);
    assert_eq!(desc.rows[3][0], Value::Null);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn update_arithmetic_keeps_null_and_survives_reopen() {
    let dir = temp_dir("updnull");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    q(&db, "INSERT INTO t VALUES (1, 10), (2, NULL)");
    q(&db, "UPDATE t SET n = n + 1");
    let result = q(&db, "SELECT id, n FROM t ORDER BY id");
    assert_eq!(result.rows[0][1], Value::Int(11));
    assert_eq!(result.rows[1][1], Value::Null);
    drop(db);
    let db = Database::open(&dir).unwrap();
    let result = q(&db, "SELECT id, n FROM t ORDER BY id");
    assert_eq!(result.rows[0][1], Value::Int(11));
    assert_eq!(result.rows[1][1], Value::Null);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn delete_by_non_key_predicate_survives_reopen() {
    let dir = temp_dir("delpred");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, tag TEXT)");
    q(
        &db,
        "INSERT INTO t VALUES (1, 'keep'), (2, 'drop'), (3, 'keep'), (4, 'drop')",
    );
    q(&db, "DELETE FROM t WHERE tag = 'drop'");
    drop(db);
    let db = Database::open(&dir).unwrap();
    let result = q(&db, "SELECT id FROM t ORDER BY id");
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0][0], Value::Int(1));
    assert_eq!(result.rows[1][0], Value::Int(3));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn column_alias_is_rejected() {
    let dir = temp_dir("alias");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    q(&db, "INSERT INTO t VALUES (1, 30), (2, 10), (3, 20)");
    assert!(execute(&db, "SELECT n AS amount FROM t").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn limit_zero_and_offset_past_end_return_no_rows() {
    let dir = temp_dir("limitzero");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    q(&db, "INSERT INTO t VALUES (1, 10), (2, 20), (3, 30)");
    let zero = q(&db, "SELECT id FROM t ORDER BY id LIMIT 0");
    assert!(zero.rows.is_empty());
    let past = q(&db, "SELECT id FROM t ORDER BY id LIMIT 5 OFFSET 10");
    assert!(past.rows.is_empty());
    let tail = q(&db, "SELECT id FROM t ORDER BY id LIMIT 5 OFFSET 2");
    assert_eq!(tail.rows.len(), 1);
    assert_eq!(tail.rows[0][0], Value::Int(3));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reopen_keeps_empty_table_usable() {
    let dir = temp_dir("emptyreopen");
    {
        let db = Database::open(&dir).unwrap();
        q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    }
    let db = Database::open(&dir).unwrap();
    assert!(q(&db, "SELECT id FROM t").rows.is_empty());
    q(&db, "INSERT INTO t VALUES (1, 5)");
    assert_eq!(q(&db, "SELECT id FROM t").rows.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_then_reinsert_same_key() {
    let dir = temp_dir("delreinsert");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    q(&db, "INSERT INTO t VALUES (1, 10)");
    q(&db, "DELETE FROM t WHERE id = 1");
    assert!(q(&db, "SELECT id FROM t").rows.is_empty());
    q(&db, "INSERT INTO t VALUES (1, 20)");
    let r = q(&db, "SELECT n FROM t WHERE id = 1");
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.rows[0][0], Value::Int(20));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn insert_duplicate_primary_key_is_rejected_and_keeps_old_row() {
    let dir = temp_dir("duppk");
    let db = Database::open(&dir).unwrap();
    q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)");
    q(&db, "INSERT INTO t VALUES (1, 10)");
    assert!(execute(&db, "INSERT INTO t VALUES (1, 99)").is_err());
    let r = q(&db, "SELECT n FROM t WHERE id = 1");
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.rows[0][0], Value::Int(10));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn select_missing_key_returns_no_rows_and_update_is_noop() { let dir = temp_dir("missingkey"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); assert!(q(&db, "SELECT n FROM t WHERE id = 7").rows.is_empty()); q(&db, "DELETE FROM t WHERE id = 7"); let r = q(&db, "SELECT n FROM t WHERE id = 1"); assert_eq!(r.rows.len(), 1); assert_eq!(r.rows[0][0], Value::Int(10)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn count_star_on_empty_table_is_zero() { let dir = temp_dir("countempty"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); let r = q(&db, "SELECT COUNT(*) FROM t"); assert_eq!(r.rows.len(), 1); assert_eq!(r.rows[0][0], Value::Int(0)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn limit_one_returns_lowest_key_first() { let dir = temp_dir("limitone"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (3, 30), (1, 10), (2, 20)"); let r = q(&db, "SELECT id FROM t ORDER BY id LIMIT 1"); assert_eq!(r.rows.len(), 1); assert_eq!(r.rows[0][0], Value::Int(1)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn update_changes_value_in_place() { let dir = temp_dir("updinplace"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "UPDATE t SET n = 20 WHERE id = 1"); let r = q(&db, "SELECT n FROM t WHERE id = 1"); assert_eq!(r.rows.len(), 1); assert_eq!(r.rows[0][0], Value::Int(20)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn delete_all_rows_leaves_empty_select() { let dir = temp_dir("delall"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "DELETE FROM t WHERE id = 1"); q(&db, "DELETE FROM t WHERE id = 2"); assert!(q(&db, "SELECT n FROM t").rows.is_empty()); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn where_greater_than_filters_non_key_column() { let dir = temp_dir("wheregt"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "INSERT INTO t VALUES (3, 30)"); let r = q(&db, "SELECT id FROM t WHERE n > 15"); assert_eq!(r.rows.len(), 2); assert_eq!(r.rows[0][0], Value::Int(2)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn sum_over_updated_rows_uses_new_values() { let dir = temp_dir("sumupd"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "UPDATE t SET n = 25 WHERE id = 2"); let r = q(&db, "SELECT SUM(n) FROM t"); assert_eq!(r.rows[0][0], Value::Int(35)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn count_star_drops_after_delete() { let dir = temp_dir("cntdel"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "DELETE FROM t WHERE id = 1"); let r = q(&db, "SELECT COUNT(*) FROM t"); assert_eq!(r.rows[0][0], Value::Int(1)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn where_equals_on_non_key_finds_single_row() { let dir = temp_dir("wheneq"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); let r = q(&db, "SELECT id FROM t WHERE n = 20"); assert_eq!(r.rows.len(), 1); assert_eq!(r.rows[0][0], Value::Int(2)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn update_missing_key_changes_nothing() { let dir = temp_dir("updmiss"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "UPDATE t SET n = 99 WHERE id = 5"); let r = q(&db, "SELECT n FROM t WHERE id = 1"); assert_eq!(r.rows[0][0], Value::Int(10)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn two_tables_do_not_share_rows() { let dir = temp_dir("twotab"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE a (id INT PRIMARY KEY, n INT)"); q(&db, "CREATE TABLE b (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO a VALUES (1, 10)"); assert!(q(&db, "SELECT n FROM b").rows.is_empty()); assert_eq!(q(&db, "SELECT n FROM a").rows.len(), 1); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn sum_on_empty_table_does_not_panic() { let dir = temp_dir("sumempty"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); let _ = execute(&db, "SELECT SUM(n) FROM t"); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn where_less_than_filters_rows() { let dir = temp_dir("wherelt"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "INSERT INTO t VALUES (3, 30)"); let r = q(&db, "SELECT id FROM t WHERE n < 25"); assert_eq!(r.rows.len(), 2); assert_eq!(r.rows[1][0], Value::Int(2)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn reinsert_after_update_of_same_key_is_rejected() { let dir = temp_dir("reinsupd"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "UPDATE t SET n = 11 WHERE id = 1"); assert!(execute(&db, "INSERT INTO t VALUES (1, 12)").is_err()); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn many_rows_count_matches_inserts() { let dir = temp_dir("manycnt"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); for i in 0..50 { q(&db, &format!("INSERT INTO t VALUES ({}, {})", i, i * 2)); } let r = q(&db, "SELECT COUNT(*) FROM t"); assert_eq!(r.rows[0][0], Value::Int(50)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn many_rows_survive_reopen() { let dir = temp_dir("manyreopen"); { let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); for i in 0..30 { q(&db, &format!("INSERT INTO t VALUES ({}, {})", i, i)); } } let db = Database::open(&dir).unwrap(); assert_eq!(q(&db, "SELECT COUNT(*) FROM t").rows[0][0], Value::Int(30)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn delete_by_non_key_filter_removes_matching_rows() { let dir = temp_dir("delnk"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "INSERT INTO t VALUES (3, 20)"); q(&db, "DELETE FROM t WHERE n = 20"); let r = q(&db, "SELECT id FROM t"); assert_eq!(r.rows.len(), 1); assert_eq!(r.rows[0][0], Value::Int(1)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn update_by_non_key_filter_changes_all_matches() { let dir = temp_dir("updnk"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 5)"); q(&db, "INSERT INTO t VALUES (3, 7)"); q(&db, "UPDATE t SET n = 6 WHERE n = 5"); let r = q(&db, "SELECT COUNT(*) FROM t WHERE n = 6"); assert_eq!(r.rows[0][0], Value::Int(2)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn negative_numbers_round_trip() { let dir = temp_dir("negnum"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, -42)"); let r = q(&db, "SELECT n FROM t WHERE id = 1"); assert_eq!(r.rows[0][0], Value::Int(-42)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn drop_and_recreate_table_starts_empty() { let dir = temp_dir("droprec"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "DROP TABLE t"); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); assert!(q(&db, "SELECT n FROM t").rows.is_empty()); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn zero_value_is_stored_and_filterable() { let dir = temp_dir("zeroval"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 0)"); q(&db, "INSERT INTO t VALUES (2, 3)"); let r = q(&db, "SELECT id FROM t WHERE n = 0"); assert_eq!(r.rows.len(), 1); assert_eq!(r.rows[0][0], Value::Int(1)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn negative_primary_key_sorts_first() { let dir = temp_dir("negpk"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (3, 1)"); q(&db, "INSERT INTO t VALUES (-5, 2)"); q(&db, "INSERT INTO t VALUES (0, 3)"); let r = q(&db, "SELECT id FROM t"); assert_eq!(r.rows[0][0], Value::Int(-5)); assert_eq!(r.rows[2][0], Value::Int(3)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn update_then_reopen_keeps_new_value() { let dir = temp_dir("updreopen"); { let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "UPDATE t SET n = 77 WHERE id = 1"); } let db = Database::open(&dir).unwrap(); assert_eq!(q(&db, "SELECT n FROM t WHERE id = 1").rows[0][0], Value::Int(77)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn drop_table_then_select_is_error() { let dir = temp_dir("dropsel"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "DROP TABLE t"); assert!(execute(&db, "SELECT n FROM t").is_err()); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn insert_many_then_delete_half_leaves_half() { let dir = temp_dir("delhalf"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); for i in 0..20 { q(&db, &format!("INSERT INTO t VALUES ({}, {})", i, i)); } for i in 0..10 { q(&db, &format!("DELETE FROM t WHERE id = {}", i)); } assert_eq!(q(&db, "SELECT COUNT(*) FROM t").rows[0][0], Value::Int(10)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn limit_zero_or_larger_than_table_is_safe() { let dir = temp_dir("limitbig"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 1)"); let r = q(&db, "SELECT id FROM t LIMIT 100"); assert_eq!(r.rows.len(), 1); let _ = std::fs::remove_dir_all(&dir); }

#[test]

fn select_after_reopen_with_no_rows_is_empty() { let dir = temp_dir("emptyreopenonce"); { let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); } let db = Database::open(&dir).unwrap(); assert!(q(&db, "SELECT n FROM t").rows.is_empty()); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn sum_of_negative_and_positive_values_nets_out() { let dir = temp_dir("sumneg"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, -10)"); q(&db, "INSERT INTO t VALUES (2, 25)"); assert_eq!(q(&db, "SELECT SUM(n) FROM t").rows[0][0], Value::Int(15)); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn delete_missing_table_is_error() { let dir = temp_dir("delnotab"); let db = Database::open(&dir).unwrap(); assert!(execute(&db, "DELETE FROM nope WHERE id = 1").is_err()); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn insert_into_missing_table_is_error() { let dir = temp_dir("insnotab"); let db = Database::open(&dir).unwrap(); assert!(execute(&db, "INSERT INTO nope VALUES (1, 1)").is_err()); let _ = std::fs::remove_dir_all(&dir); }

#[test]
fn create_duplicate_table_is_error() { let dir = temp_dir("dupcreate"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); assert!(execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)").is_err()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn reopen_preserves_rows() { let dir = temp_dir("reopenrows"); { let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); } let db = Database::open(&dir).unwrap(); assert_eq!(q(&db, "SELECT n FROM t").rows.len(), 2); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn drop_then_recreate_table_works() { let dir = temp_dir("droprecreate"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "DROP TABLE t"); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); assert_eq!(q(&db, "SELECT n FROM t").rows.len(), 1); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn update_missing_table_is_error() { let dir = temp_dir("updnotab"); let db = Database::open(&dir).unwrap(); assert!(execute(&db, "UPDATE t SET n = 1 WHERE id = 1").is_err()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn delete_from_missing_table_is_error() { let dir = temp_dir("delmissingtab"); let db = Database::open(&dir).unwrap(); assert!(execute(&db, "DELETE FROM t WHERE id = 1").is_err()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn select_where_no_match_is_empty() { let dir = temp_dir("wherenomatch"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); assert!(q(&db, "SELECT n FROM t WHERE id = 999").rows.is_empty()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn insert_then_delete_all_leaves_zero_rows() { let dir = temp_dir("deleteallrows"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "DELETE FROM t WHERE id = 1"); assert!(q(&db, "SELECT n FROM t").rows.is_empty()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn reopen_after_drop_table_is_gone() { let dir = temp_dir("dropreopen"); { let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "DROP TABLE t"); } let db = Database::open(&dir).unwrap(); assert!(execute(&db, "SELECT n FROM t").is_err()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn multiple_tables_survive_reopen() { let dir = temp_dir("multitabreopen"); { let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t1 (id INT PRIMARY KEY, n INT)"); q(&db, "CREATE TABLE t2 (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t1 VALUES (1, 10)"); q(&db, "INSERT INTO t2 VALUES (2, 20)"); } let db = Database::open(&dir).unwrap(); assert_eq!(q(&db, "SELECT n FROM t1").rows.len(), 1); assert_eq!(q(&db, "SELECT n FROM t2").rows.len(), 1); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn update_changes_value() { let dir = temp_dir("updateval"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "UPDATE t SET n = 25 WHERE id = 1"); assert_eq!(q(&db, "SELECT n FROM t WHERE n = 25").rows.len(), 1); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn primary_key_duplicate_insert_is_error() { let dir = temp_dir("duppkx"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); assert!(execute(&db, "INSERT INTO t VALUES (1, 20)").is_err()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn where_filters_rows() { let dir = temp_dir("wherefilter"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "INSERT INTO t VALUES (3, 30)"); assert_eq!(q(&db, "SELECT n FROM t WHERE n > 15").rows.len(), 2); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn drop_missing_table_is_error() { let dir = temp_dir("dropnotab"); let db = Database::open(&dir).unwrap(); assert!(execute(&db, "DROP TABLE t").is_err()); let _ = std::fs::remove_dir_all(&dir); }
#[test]
fn count_empty_table_returns_zero() { let dir = temp_dir("countemptyx"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); assert_eq!(q(&db, "SELECT COUNT(*) FROM t").rows[0][0], Value::Int(0)); }
#[test]
fn count_star_counts_all_rows() { let dir = temp_dir("countrows"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "INSERT INTO t VALUES (3, 30)"); assert_eq!(q(&db, "SELECT COUNT(*) FROM t").rows[0][0], Value::Int(3)); }
#[test]
fn order_by_desc_sorts_rows() { let dir = temp_dir("orderbydesc"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 3)"); assert_eq!(q(&db, "SELECT n FROM t ORDER BY n DESC").rows[0][0], Value::Int(5)); }
#[test]
fn limit_restricts_returned_rows() { let dir = temp_dir("limitrows"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "INSERT INTO t VALUES (3, 30)"); assert_eq!(q(&db, "SELECT n FROM t LIMIT 2").rows.len(), 2); }
#[test]
fn insert_many_rows_all_returned() { let dir = temp_dir("manyrowsx"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); for i in 0..10 { q(&db, &format!("INSERT INTO t VALUES ({}, {})", i, i * 2)); } assert_eq!(q(&db, "SELECT n FROM t").rows.len(), 10); }
#[test]
fn where_greater_than_filters_rows() { let dir = temp_dir("wheregtx"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 15)"); let rows = q(&db, "SELECT n FROM t WHERE n > 10").rows; assert_eq!(rows.len(), 1); assert_eq!(rows[0][0], Value::Int(15)); }
#[test]
fn where_lt_keeps_smaller_rows() { let dir = temp_dir("whereltx"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 15)"); let rows = q(&db, "SELECT n FROM t WHERE n < 10").rows; assert_eq!(rows.len(), 1); assert_eq!(rows[0][0], Value::Int(5)); }
#[test]
fn update_without_where_changes_all_rows() { let dir = temp_dir("updall"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 7)"); execute(&db, "UPDATE t SET n = 0").unwrap(); assert_eq!(q(&db, "SELECT n FROM t WHERE n = 0").rows.len(), 2); }
#[test]
fn insert_after_delete_same_key_works() { let dir = temp_dir("reinsafter"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); execute(&db, "DELETE FROM t WHERE id = 1").unwrap(); q(&db, "INSERT INTO t VALUES (1, 30)"); assert_eq!(q(&db, "SELECT n FROM t").rows[0][0], Value::Int(30)); }
#[test]
fn count_after_delete_is_lower() { let dir = temp_dir("countdel"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); q(&db, "INSERT INTO t VALUES (3, 30)"); execute(&db, "DELETE FROM t WHERE id = 2").unwrap(); assert_eq!(q(&db, "SELECT COUNT(*) FROM t").rows[0][0], Value::Int(2)); }
#[test]
fn select_star_returns_all_columns() { let dir = temp_dir("starcols"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, a INT, b INT)"); q(&db, "INSERT INTO t VALUES (1, 2, 3)"); assert_eq!(q(&db, "SELECT * FROM t").rows[0].len(), 3); }

#[test]
fn update_where_no_match_changes_nothing() { let dir = temp_dir("updnomatch"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 3)"); execute(&db, "UPDATE t SET n = 9 WHERE id = 99").unwrap(); assert_eq!(q(&db, "SELECT n FROM t").rows[0][0], Value::Int(3)); }
#[test]
fn delete_where_removes_only_match() { let dir = temp_dir("delonematch"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); execute(&db, "DELETE FROM t WHERE id = 1").unwrap(); let rows = q(&db, "SELECT n FROM t").rows; assert_eq!(rows.len(), 1); assert_eq!(rows[0][0], Value::Int(20)); }
#[test]
fn insert_negative_int_roundtrips() { let dir = temp_dir("negint"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, -5)"); assert_eq!(q(&db, "SELECT n FROM t").rows[0][0], Value::Int(-5)); }
#[test]
fn select_distinct_removes_duplicates() { let dir = temp_dir("distinctdup"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 5)"); assert_eq!(q(&db, "SELECT DISTINCT n FROM t").rows.len(), 1); }
#[test]
fn reopen_preserves_updated_value() { let dir = temp_dir("reopenupd"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); execute(&db, "UPDATE t SET n = 9 WHERE id = 1").unwrap(); drop(db); let db2 = Database::open(&dir).unwrap(); assert_eq!(q(&db2, "SELECT n FROM t").rows[0][0], Value::Int(9)); }
#[test]
fn delete_all_then_reopen_is_empty() { let dir = temp_dir("delallreopen"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 6)"); execute(&db, "DELETE FROM t").unwrap(); drop(db); let db2 = Database::open(&dir).unwrap(); assert!(q(&db2, "SELECT n FROM t").rows.is_empty()); }
#[test]
fn count_with_where_counts_matches() { let dir = temp_dir("countwhere"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 25)"); assert_eq!(q(&db, "SELECT COUNT(*) FROM t WHERE n > 15").rows[0][0], Value::Int(1)); }
#[test]
fn order_by_asc_sorts_rows() { let dir = temp_dir("orderbyasc"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 9)"); q(&db, "INSERT INTO t VALUES (2, 4)"); assert_eq!(q(&db, "SELECT n FROM t ORDER BY n ASC").rows[0][0], Value::Int(4)); }
#[test]
fn sum_adds_all_values() { let dir = temp_dir("sumvals"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); assert_eq!(q(&db, "SELECT SUM(n) FROM t").rows[0][0], Value::Int(30)); }
#[test]
fn insert_zero_value_roundtrips() { let dir = temp_dir("zerovalx"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (0, 0)"); assert_eq!(q(&db, "SELECT n FROM t").rows[0][0], Value::Int(0)); }
#[test]
fn max_returns_largest_value() { let dir = temp_dir("maxval"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 10)"); q(&db, "INSERT INTO t VALUES (2, 20)"); assert_eq!(q(&db, "SELECT MAX(n) FROM t").rows[0][0], Value::Int(20)); }
#[test]
fn two_tables_are_independent() { let dir = temp_dir("twotables"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE a (id INT PRIMARY KEY, n INT)"); q(&db, "CREATE TABLE b (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO a VALUES (1, 10)"); assert!(q(&db, "SELECT n FROM b").rows.is_empty()); }
#[test]
fn drop_one_table_keeps_other() { let dir = temp_dir("dropone"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE a (id INT PRIMARY KEY, n INT)"); q(&db, "CREATE TABLE b (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO b VALUES (1, 7)"); execute(&db, "DROP TABLE a").unwrap(); assert_eq!(q(&db, "SELECT n FROM b").rows[0][0], Value::Int(7)); }
#[test]
fn update_twice_keeps_latest_value() { let dir = temp_dir("updtwice"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 1)"); execute(&db, "UPDATE t SET n = 5 WHERE id = 1").unwrap(); execute(&db, "UPDATE t SET n = 7 WHERE id = 1").unwrap(); assert_eq!(q(&db, "SELECT n FROM t").rows[0][0], Value::Int(7)); }
#[test]
fn order_by_desc_limit_returns_top() { let dir = temp_dir("ordlimit"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 3)"); q(&db, "INSERT INTO t VALUES (2, 9)"); q(&db, "INSERT INTO t VALUES (3, 6)"); let rows = q(&db, "SELECT n FROM t ORDER BY n DESC LIMIT 1").rows; assert_eq!(rows.len(), 1); assert_eq!(rows[0][0], Value::Int(9)); }
#[test]
fn count_distinct_ignores_duplicates() { let dir = temp_dir("countdistinct"); let db = Database::open(&dir).unwrap(); q(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT)"); q(&db, "INSERT INTO t VALUES (1, 5)"); q(&db, "INSERT INTO t VALUES (2, 5)"); q(&db, "INSERT INTO t VALUES (3, 7)"); assert_eq!(q(&db, "SELECT COUNT(DISTINCT n) FROM t").rows[0][0], Value::Int(2)); }
