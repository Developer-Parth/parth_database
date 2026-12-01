use parth_db::exec::execute;
use parth_db::table::Database;

fn open(name: &str) -> Database {
    let dir = std::env::temp_dir().join(format!("pd_oerr_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Database::open(&dir).unwrap()
}
fn err(db: &Database, sql: &str) -> String {
    execute(db, sql).unwrap_err().to_string()
}
fn seeded(name: &str) -> Database {
    let db = open(name);
    execute(&db, "CREATE TABLE t (id INT PRIMARY KEY, a INT, b INT)").unwrap();
    execute(&db, "INSERT INTO t VALUES (1, 1, 5), (2, 2, 3)").unwrap();
    db
}
#[test]
fn group_by_rejects_two_order_keys() {
    let db = seeded("g2");
    assert!(
        err(&db, "SELECT a, COUNT(*) FROM t GROUP BY a ORDER BY a, b")
            .contains("ORDER BY with GROUP BY takes one column")
    );
}
#[test]
fn group_by_rejects_non_grouping_order_column() {
    let db = seeded("g3");
    assert!(err(&db, "SELECT a, COUNT(*) FROM t GROUP BY a ORDER BY b")
        .contains("ORDER BY with GROUP BY must name a grouping column"));
}
#[test]
fn group_by_rejects_order_column_outside_select_list() {
    let db = seeded("g4");
    assert!(err(&db, "SELECT COUNT(*) FROM t GROUP BY a ORDER BY a")
        .contains("ORDER BY column must be in the select list"));
}
#[test]
fn distinct_rejects_two_order_keys() {
    let db = seeded("d2");
    assert!(err(&db, "SELECT DISTINCT a, b FROM t ORDER BY a, b")
        .contains("SELECT DISTINCT takes one ORDER BY column"));
}
#[test]
fn aggregate_without_group_by_rejects_order_by() {
    let db = seeded("a1");
    assert!(err(&db, "SELECT COUNT(*) FROM t ORDER BY a")
        .contains("ORDER BY is not supported with aggregates"));
}
