use parth_db::exec::execute;
use parth_db::{Database, value::Value};
fn seeded(tag: &str) -> Database {
let dir = std::env::temp_dir().join(format!("parth_jo_{}_{}", tag, std::process::id()));
let _ = std::fs::remove_dir_all(&dir);
let db = Database::open(&dir).unwrap();
execute(&db, "CREATE TABLE users (id INT PRIMARY KEY, name TEXT)").unwrap();
execute(&db, "CREATE TABLE orders (id INT PRIMARY KEY, user_id INT, item TEXT)").unwrap();
execute(&db, "INSERT INTO users VALUES (1, 'ann'), (2, 'bob'), (3, 'cy')").unwrap();
execute(&db, "INSERT INTO orders VALUES (10, 1, 'pen'), (11, 1, 'ink'), (12, 2, 'cap'), (13, 9, 'lost')").unwrap();
db
}


fn items(db: &Database, tail: &str) -> Vec<Value> {
let sql = format!("SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id {}", tail);
execute(db, &sql).unwrap().rows.into_iter().map(|r| r[1].clone()).collect()
}


fn text(s: &str) -> Value {
Value::Text(s.into())
}


#[test]
fn join_order_by_ascending_sorts_rows() {
let db = seeded("asc");
assert_eq!(items(&db, "ORDER BY item"), vec![text("cap"), text("ink"), text("pen")]);
}


#[test]
fn join_order_by_desc_reverses_rows() {
let db = seeded("desc");
assert_eq!(items(&db, "ORDER BY item DESC"), vec![text("pen"), text("ink"), text("cap")]);
}


#[test]
fn join_order_by_applies_before_limit() {
let db = seeded("limit");
assert_eq!(items(&db, "ORDER BY item DESC LIMIT 2"), vec![text("pen"), text("ink")]);
}


#[test]
fn join_order_by_two_columns_breaks_ties() {
let db = seeded("two");
let r = execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id ORDER BY name DESC, item").unwrap();
let names: Vec<Value> = r.rows.iter().map(|row| row[0].clone()).collect();
assert_eq!(names, vec![text("bob"), text("ann"), text("ann")]);
assert_eq!(r.rows[1][1], text("ink"));
assert_eq!(r.rows[2][1], text("pen"));
}


#[test]
fn join_order_by_unknown_column_is_rejected() {
let db = seeded("unknown");
assert!(execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id ORDER BY missing").is_err());
}
#[test]
fn join_order_by_qualified_column_sorts_rows() {
let db = seeded("qualified");
assert_eq!(items(&db, "ORDER BY orders.item"), vec![text("cap"), text("ink"), text("pen")]);
}
#[test]
fn join_order_by_shared_column_name_is_rejected() {
let db = seeded("shared");
assert!(execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id ORDER BY id").is_err());
}
#[test]
fn join_offset_skips_rows_after_order() {
let db = seeded("offset");
assert_eq!(items(&db, "ORDER BY orders.item LIMIT 2 OFFSET 1"), vec![text("ink"), text("pen")]);
assert_eq!(items(&db, "ORDER BY orders.item OFFSET 2"), vec![text("pen")]);
assert!(items(&db, "ORDER BY orders.item OFFSET 5").is_empty());
}
#[test]
fn join_offset_applies_after_where() {
let db = seeded("offsetwhere");
assert_eq!(items(&db, "WHERE orders.item > 'cap' ORDER BY orders.item OFFSET 1"), vec![text("pen")]);
}
#[test]
fn join_group_by_is_rejected() {
let db = seeded("joingroup");
assert!(execute(&db, "SELECT users.name FROM users JOIN orders ON users.id = orders.user_id GROUP BY users.name").is_err());
}