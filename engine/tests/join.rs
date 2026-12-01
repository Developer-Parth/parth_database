use parth_db::exec::execute;
use parth_db::Database;

fn seeded(tag: &str) -> Database {
    let dir = std::env::temp_dir().join(format!("parth_join_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = Database::open(&dir).unwrap();
    execute(&db, "CREATE TABLE users (id INT PRIMARY KEY, name TEXT)").unwrap();
    execute(
        &db,
        "CREATE TABLE orders (id INT PRIMARY KEY, user_id INT, item TEXT)",
    )
    .unwrap();
    execute(
        &db,
        "INSERT INTO users VALUES (1, 'ann'), (2, 'bob'), (3, 'cy')",
    )
    .unwrap();
    execute(
        &db,
        "INSERT INTO orders VALUES (10, 1, 'pen'), (11, 1, 'ink'), (12, 2, 'cap'), (13, 9, 'lost')",
    )
    .unwrap();
    db
}

#[test]
fn inner_join_matches_on_equal_keys() {
    let db = seeded("basic");
    let r = execute(
        &db,
        "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id",
    )
    .unwrap();
    assert_eq!(r.columns, vec!["name".to_string(), "item".to_string()]);
    let rows: Vec<String> = r.rows.iter().map(|x| format!("{:?}", x)).collect();
    let mut sorted = rows.clone();
    sorted.sort();
    assert_eq!(sorted.len(), 3);
    assert!(sorted[0].contains("ann") && sorted[0].contains("ink"));
    assert!(sorted[1].contains("ann") && sorted[1].contains("pen"));
    assert!(sorted[2].contains("bob") && sorted[2].contains("cap"));
}

#[test]
fn unsupported_join_forms_are_rejected() {
    let db = seeded("reject");
    let on = "ON users.id = orders.user_id";
    for tail in ["GROUP BY users.id"] {
        let sql = format!("SELECT * FROM users JOIN orders {on} {tail}");
        assert!(execute(&db, &sql).is_err(), "{sql}");
    }
    let bad = [
        "SELECT COUNT(*) FROM users JOIN orders ON users.id = orders.user_id",
        "SELECT DISTINCT users.name FROM users JOIN orders ON users.id = orders.user_id",
        "SELECT * FROM users JOIN orders ON users.id = users.name",
        "SELECT users.nope FROM users JOIN orders ON users.id = orders.user_id",
        "SELECT * FROM users JOIN orders ON users.id = orders.user_id WHERE item = 'pen'",
        "SELECT * FROM users JOIN missing ON users.id = missing.x",
        "SELECT * FROM users JOIN orders ON users.id = orders.user_id WHERE orders.zzz = 1",
    ];
    for sql in bad {
        assert!(execute(&db, sql).is_err(), "{sql}");
    }
}

#[test]
fn join_where_filters_on_both_tables() {
    let db = seeded("where");
    let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id WHERE orders.item = 'pen'").unwrap();
    assert_eq!(r.rows.len(), 1);
    let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id WHERE users.name = 'ann' AND orders.item = 'ink'").unwrap();
    assert_eq!(r.rows.len(), 1);
    let r = execute(&db, "SELECT users.name FROM users JOIN orders ON users.id = orders.user_id WHERE orders.item = 'nothing'").unwrap();
    assert_eq!(r.rows.len(), 0);
}
#[test]
fn null_join_keys_never_match() {
    let db = seeded("nulls");
    execute(
        &db,
        "INSERT INTO orders VALUES (14, NULL, 'void'), (15, NULL, 'blank')",
    )
    .unwrap();
    let r = execute(
        &db,
        "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id",
    )
    .unwrap();
    assert_eq!(r.rows.len(), 3);
    let r = execute(
        &db,
        "SELECT orders.item, users.name FROM orders JOIN users ON orders.user_id = users.id",
    )
    .unwrap();
    assert_eq!(r.rows.len(), 3);
    let r = execute(&db, "SELECT users.name FROM users JOIN orders ON users.id = orders.user_id WHERE orders.item = 'void'").unwrap();
    assert_eq!(r.rows.len(), 0);
    execute(&db, "UPDATE orders SET user_id = NULL WHERE item = 'pen'").unwrap();
    let r = execute(
        &db,
        "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id",
    )
    .unwrap();
    assert_eq!(r.rows.len(), 2);
}
