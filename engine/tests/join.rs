use parth_db::exec::execute;
use parth_db::Database;


fn seeded(tag: &str) -> Database {
    let dir = std::env::temp_dir().join(format!("parth_join_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = Database::open(&dir).unwrap();
    execute(&db, "CREATE TABLE users (id INT PRIMARY KEY, name TEXT)").unwrap();
    execute(&db, "CREATE TABLE orders (id INT PRIMARY KEY, user_id INT, item TEXT)").unwrap();
    execute(&db, "INSERT INTO users VALUES (1, 'ann'), (2, 'bob'), (3, 'cy')").unwrap();
    execute(&db, "INSERT INTO orders VALUES (10, 1, 'pen'), (11, 1, 'ink'), (12, 2, 'cap'), (13, 9, 'lost')").unwrap();
    db
}


#[test]
fn inner_join_matches_on_equal_keys() {
    let db = seeded("basic");
    let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id").unwrap();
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
    for tail in ["WHERE users.id = 1", "ORDER BY users.id", "LIMIT 1", "GROUP BY users.id"] {
        let sql = format!("SELECT * FROM users JOIN orders {on} {tail}");
        assert!(execute(&db, &sql).is_err(), "{sql}");
    }
    let bad = [
        "SELECT COUNT(*) FROM users JOIN orders ON users.id = orders.user_id",
        "SELECT DISTINCT users.name FROM users JOIN orders ON users.id = orders.user_id",
        "SELECT * FROM users JOIN orders ON users.id = users.name",
        "SELECT users.nope FROM users JOIN orders ON users.id = orders.user_id",
        "SELECT * FROM users JOIN missing ON users.id = missing.x",
    ];
    for sql in bad {
        assert!(execute(&db, sql).is_err(), "{sql}");
    }
}