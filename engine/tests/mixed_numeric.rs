use parth_db::exec::execute;
use parth_db::table::Database;

fn open(name: &str) -> Database {
    let dir = std::env::temp_dir().join(format!("pdb_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Database::open(&dir).unwrap()
}

fn count(db: &Database, sql: &str) -> usize {
    execute(db, sql).unwrap().rows.len()
}

#[test]
fn int_and_real_literals_compare_by_value() {
    let db = open("mixed_numeric");
    execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, n INT, r REAL)").unwrap();
    execute(
        &db,
        "INSERT INTO t VALUES (1, 1, 1.0), (2, 2, 2.5), (3, 3, 3.0)",
    )
    .unwrap();
    assert_eq!(count(&db, "SELECT id FROM t WHERE n = 1.0"), 1);
    assert_eq!(count(&db, "SELECT id FROM t WHERE r = 3"), 1);
    assert_eq!(count(&db, "SELECT id FROM t WHERE n < 2.5"), 2);
    assert_eq!(count(&db, "SELECT id FROM t WHERE r >= 3"), 1);
    assert_eq!(count(&db, "SELECT id FROM t WHERE n = 2.5"), 0);
}

#[test]
fn integer_literal_in_real_column_dedups_with_real_value() {
    let db = open("mixed_distinct");
    execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, r REAL)").unwrap();
    execute(&db, "INSERT INTO t VALUES (1, 1.0), (2, 1), (3, 2.5)").unwrap();
    assert_eq!(count(&db, "SELECT DISTINCT r FROM t"), 2);
    assert_eq!(count(&db, "SELECT id FROM t WHERE r = 1"), 2);
    assert_eq!(count(&db, "SELECT id FROM t ORDER BY r DESC LIMIT 2"), 2);
    let top = execute(&db, "SELECT r FROM t ORDER BY r DESC LIMIT 2").unwrap();
    let top: Vec<String> = top.rows.iter().map(|row| format!("{:?}", row[0])).collect();
    assert_eq!(top, vec!["Real(2.5)", "Real(1.0)"]);
}

#[test]
fn integer_literals_beyond_i64_range_are_rejected() {
    let db = open("mixed_lit_range");
    execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, v INT)").unwrap();
    let ins = execute(&db, "INSERT INTO t VALUES (1, 9223372036854775808)");
    assert!(ins.is_err());
    let neg = execute(&db, "INSERT INTO t VALUES (2, -9223372036854775809)");
    assert!(neg.is_err());
    execute(&db, "INSERT INTO t VALUES (1, 5)").unwrap();
    let upd = execute(&db, "UPDATE t SET v = 9223372036854775808 WHERE id = 1");
    assert!(upd.is_err());
}

#[test]
fn where_clauses_compare_integers_exactly_against_reals_beyond_2_pow_53() {
    let db = open("mixed_where_big");
    execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, v INT)").unwrap();
    execute(
        &db,
        "INSERT INTO t VALUES (1, 9007199254740993), (2, 9007199254740992)",
    )
    .unwrap();
    assert_eq!(
        count(&db, "SELECT id FROM t WHERE v > 9007199254740992.0"),
        1
    );
    assert_eq!(
        count(&db, "SELECT id FROM t WHERE v = 9007199254740992.0"),
        1
    );
    assert_eq!(
        count(&db, "SELECT id FROM t WHERE v >= 9007199254740994.0"),
        0
    );
    assert_eq!(
        count(&db, "SELECT id FROM t WHERE v < 9007199254740994.0"),
        2
    );
}

#[test]
fn between_in_and_equality_stay_exact_for_integers_beyond_2_pow_53() {
    let db = open("mixed_between_big");
    execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, v INT)").unwrap();
    execute(
        &db,
        "INSERT INTO t VALUES (1, 9007199254740993), (2, 9007199254740992), (3, 9007199254740994)",
    )
    .unwrap();
    assert_eq!(
        count(
            &db,
            "SELECT id FROM t WHERE v BETWEEN 9007199254740993 AND 9007199254740994"
        ),
        2
    );
    assert_eq!(count(&db, "SELECT id FROM t WHERE v = 9007199254740993"), 1);
    assert_eq!(
        count(
            &db,
            "SELECT id FROM t WHERE v IN (9007199254740993, 9007199254740994)"
        ),
        2
    );
    assert_eq!(
        count(
            &db,
            "SELECT id FROM t WHERE v NOT BETWEEN 9007199254740993 AND 9007199254740994"
        ),
        1
    );
}

#[test]
fn update_and_delete_match_big_integers_exactly() {
    let db = open("mixed_mutate_big");
    execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, v INT)").unwrap();
    execute(
        &db,
        "INSERT INTO t VALUES (1, 9007199254740993), (2, 9007199254740992), (3, 9007199254740994)",
    )
    .unwrap();
    execute(&db, "UPDATE t SET v = 5 WHERE v = 9007199254740993").unwrap();
    assert_eq!(count(&db, "SELECT id FROM t WHERE v = 5"), 1);
    assert_eq!(count(&db, "SELECT id FROM t WHERE v = 9007199254740992"), 1);
    execute(&db, "DELETE FROM t WHERE v = 9007199254740994.0").unwrap();
    assert_eq!(count(&db, "SELECT id FROM t"), 2);
    assert_eq!(count(&db, "SELECT id FROM t WHERE v = 9007199254740992"), 1);
}
