use parth_db::exec::execute;
use parth_db::Database;
fn seeded(tag: &str) -> Database {
    let dir = std::env::temp_dir().join(format!("parth_jl_{}_{}", tag, std::process::id()));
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
fn join_limit_caps_the_row_count() {
    let db = seeded("cap");
    let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id LIMIT 2").unwrap();
    assert_eq!(r.rows.len(), 2);
}

#[test]
fn join_limit_zero_returns_no_rows() {
    let db = seeded("zero");
    let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id LIMIT 0").unwrap();
    assert_eq!(r.rows.len(), 0);
}

#[test]
fn join_limit_above_the_total_returns_every_match() {
    let db = seeded("above");
    let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id LIMIT 10").unwrap();
    assert_eq!(r.rows.len(), 3);
}

#[test]
fn join_limit_applies_after_where() {
    let db = seeded("where");
    let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id WHERE users.name = 'ann' LIMIT 5").unwrap();
    assert_eq!(r.rows.len(), 2);
    let one = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id WHERE users.name = 'ann' LIMIT 1").unwrap();
    assert_eq!(one.rows.len(), 1);
}

#[test]
fn join_limit_rejects_a_negative_value() {
    let db = seeded("negative");
    assert!(execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id LIMIT -1").is_err());
}
