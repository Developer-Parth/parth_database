use parth_db::exec::execute;
use parth_db::{value::Value, Database};
fn seeded(tag: &str) -> Database {
    let dir = std::env::temp_dir().join(format!("parth_jo_{}_{}", tag, std::process::id()));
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

fn items(db: &Database, tail: &str) -> Vec<Value> {
    let sql = format!(
        "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id {}",
        tail
    );
    execute(db, &sql)
        .unwrap()
        .rows
        .into_iter()
        .map(|r| r[1].clone())
        .collect()
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

#[test]
fn join_order_by_ascending_sorts_rows() {
    let db = seeded("asc");
    assert_eq!(
        items(&db, "ORDER BY item"),
        vec![text("cap"), text("ink"), text("pen")]
    );
}

#[test]
fn join_order_by_desc_reverses_rows() {
    let db = seeded("desc");
    assert_eq!(
        items(&db, "ORDER BY item DESC"),
        vec![text("pen"), text("ink"), text("cap")]
    );
}

#[test]
fn join_order_by_applies_before_limit() {
    let db = seeded("limit");
    assert_eq!(
        items(&db, "ORDER BY item DESC LIMIT 2"),
        vec![text("pen"), text("ink")]
    );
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
    assert_eq!(
        items(&db, "ORDER BY orders.item"),
        vec![text("cap"), text("ink"), text("pen")]
    );
}
#[test]
fn join_order_by_shared_column_name_is_rejected() {
    let db = seeded("shared");
    assert!(execute(&db, "SELECT users.name, orders.item FROM users JOIN orders ON users.id = orders.user_id ORDER BY id").is_err());
}
#[test]
fn join_offset_skips_rows_after_order() {
    let db = seeded("offset");
    assert_eq!(
        items(&db, "ORDER BY orders.item LIMIT 2 OFFSET 1"),
        vec![text("ink"), text("pen")]
    );
    assert_eq!(
        items(&db, "ORDER BY orders.item OFFSET 2"),
        vec![text("pen")]
    );
    assert!(items(&db, "ORDER BY orders.item OFFSET 5").is_empty());
}
#[test]
fn join_offset_applies_after_where() {
    let db = seeded("offsetwhere");
    assert_eq!(
        items(
            &db,
            "WHERE orders.item > 'cap' ORDER BY orders.item OFFSET 1"
        ),
        vec![text("pen")]
    );
}
#[test]
fn join_group_by_is_rejected() {
    let db = seeded("joingroup");
    assert!(execute(
        &db,
        "SELECT users.name FROM users JOIN orders ON users.id = orders.user_id GROUP BY users.name"
    )
    .is_err());
}
#[test]
fn join_limit_zero_returns_no_rows() {
    let db = seeded("limitzero");
    assert!(items(&db, "ORDER BY orders.item LIMIT 0").is_empty());
}
#[test]
fn join_matches_equal_integer_and_real_keys() {
    let db = seeded("numericjoin");
    execute(
        &db,
        "CREATE TABLE weights (id INT PRIMARY KEY, user_id REAL)",
    )
    .unwrap();
    execute(
        &db,
        "INSERT INTO weights VALUES (1, 1.0), (2, 2.0), (3, 9.0)",
    )
    .unwrap();
    let result = execute(&db, "SELECT users.name FROM users JOIN weights ON users.id = weights.user_id ORDER BY users.name").unwrap();
    assert_eq!(result.rows, vec![vec![text("ann")], vec![text("bob")]]);
    let reverse = execute(&db, "SELECT users.name FROM weights JOIN users ON weights.user_id = users.id ORDER BY users.name").unwrap();
    assert_eq!(reverse.rows, vec![vec![text("ann")], vec![text("bob")]]);
}

#[test]
fn join_does_not_merge_large_integer_keys() {
    let db = seeded("largejoin");
    execute(&db, "CREATE TABLE big_left (id INT PRIMARY KEY)").unwrap();
    execute(&db, "CREATE TABLE big_right (id INT PRIMARY KEY)").unwrap();
    execute(
        &db,
        "INSERT INTO big_left VALUES (9007199254740992), (9007199254740993)",
    )
    .unwrap();
    execute(
        &db,
        "INSERT INTO big_right VALUES (9007199254740992), (9007199254740993)",
    )
    .unwrap();
    let result = execute(&db, "SELECT big_left.id FROM big_left JOIN big_right ON big_left.id = big_right.id ORDER BY big_left.id").unwrap();
    assert_eq!(
        result.rows,
        vec![
            vec![Value::Int(9007199254740992)],
            vec![Value::Int(9007199254740993)]
        ]
    );
}

#[test]
fn join_matches_signed_zero_in_both_directions() {
    let db = seeded("signedzerojoin");
    execute(&db, "CREATE TABLE zero_int (id INT PRIMARY KEY)").unwrap();
    execute(&db, "CREATE TABLE zero_real (id INT PRIMARY KEY, v REAL)").unwrap();
    execute(&db, "INSERT INTO zero_int VALUES (0)").unwrap();
    execute(&db, "INSERT INTO zero_real VALUES (1, -0.0), (2, 0.0)").unwrap();
    let forward = execute(&db, "SELECT zero_real.id FROM zero_int JOIN zero_real ON zero_int.id = zero_real.v ORDER BY zero_real.id").unwrap();
    assert_eq!(forward.rows, vec![vec![Value::Int(1)], vec![Value::Int(2)]]);
    let reverse = execute(&db, "SELECT zero_real.id FROM zero_real JOIN zero_int ON zero_real.v = zero_int.id ORDER BY zero_real.id").unwrap();
    assert_eq!(reverse.rows, forward.rows);
}

#[test]
fn distinct_and_group_by_treat_signed_zero_as_one_value() {
    let db = seeded("signedzerogroup");
    execute(&db, "CREATE TABLE zero_vals (id INT PRIMARY KEY, v REAL)").unwrap();
    execute(&db, "INSERT INTO zero_vals VALUES (1, 0.0), (2, -0.0)").unwrap();
    let distinct = execute(&db, "SELECT DISTINCT v FROM zero_vals").unwrap();
    assert_eq!(distinct.rows.len(), 1);
    let grouped = execute(&db, "SELECT v, COUNT(*) FROM zero_vals GROUP BY v").unwrap();
    assert_eq!(grouped.rows.len(), 1);
    assert_eq!(grouped.rows[0][1], Value::Int(2));
}

#[test]
fn filters_treat_signed_zero_as_equal_to_integer_zero() {
    let db = seeded("signedzerofilter");
    execute(&db, "CREATE TABLE zero_filter (id INT PRIMARY KEY, v REAL)").unwrap();
    execute(
        &db,
        "INSERT INTO zero_filter VALUES (1, -0.0), (2, 0.0), (3, 1.5)",
    )
    .unwrap();
    let expected = vec![vec![Value::Int(1)], vec![Value::Int(2)]];
    let equal = execute(&db, "SELECT id FROM zero_filter WHERE v = 0 ORDER BY id").unwrap();
    assert_eq!(equal.rows, expected);
    let member = execute(&db, "SELECT id FROM zero_filter WHERE v IN (0) ORDER BY id").unwrap();
    assert_eq!(member.rows, expected);
    let between = execute(
        &db,
        "SELECT id FROM zero_filter WHERE v BETWEEN 0 AND 0 ORDER BY id",
    )
    .unwrap();
    assert_eq!(between.rows, expected);
}

#[test]
fn large_integers_compare_exactly_against_reals() {
    let db = seeded("largemixed");
    execute(&db, "CREATE TABLE big_mixed (id INT PRIMARY KEY, v REAL)").unwrap();
    execute(
        &db,
        "INSERT INTO big_mixed VALUES (9007199254740993, 9007199254740992.0)",
    )
    .unwrap();
    let greater = execute(&db, "SELECT id FROM big_mixed WHERE id > v").unwrap();
    assert_eq!(greater.rows, vec![vec![Value::Int(9007199254740993)]]);
    let equal = execute(&db, "SELECT id FROM big_mixed WHERE id = v").unwrap();
    assert!(equal.rows.is_empty());
}

#[test]
fn negative_large_integers_compare_exactly_against_reals() {
    let db = seeded("negmixed");
    execute(&db, "CREATE TABLE neg_mixed (id INT PRIMARY KEY, v REAL)").unwrap();
    execute(
        &db,
        "INSERT INTO neg_mixed VALUES (-9007199254740993, -9007199254740992.0)",
    )
    .unwrap();
    let less = execute(&db, "SELECT id FROM neg_mixed WHERE id < v").unwrap();
    assert_eq!(less.rows, vec![vec![Value::Int(-9007199254740993)]]);
    let equal = execute(&db, "SELECT id FROM neg_mixed WHERE id = v").unwrap();
    assert!(equal.rows.is_empty());
}
