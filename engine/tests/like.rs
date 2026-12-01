use parth_db::exec::execute;
use parth_db::table::Database;

fn count(db: &Database, sql: &str) -> usize {
    execute(db, sql).unwrap().rows.len()
}

#[test]
fn like_matches_text_with_wildcards() {
    let dir = std::env::temp_dir().join(format!("pd_like_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = Database::open(&dir).unwrap();
    execute(&db, "CREATE TABLE u (id INT PRIMARY KEY, s TEXT)").unwrap();
    execute(
        &db,
        "INSERT INTO u VALUES (1, 'abc'), (2, 'abd'), (3, 'xbc'), (4, NULL), (5, '')",
    )
    .unwrap();
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE 'a%'"), 2);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE '%bc'"), 2);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE 'a_c'"), 1);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE '%'"), 4);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE 'abc'"), 1);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE 'z%'"), 0);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE 'a__'"), 2);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE '_'"), 0);
    assert_eq!(count(&db, "SELECT * FROM u WHERE NOT s LIKE 'a%'"), 2);
    assert!(execute(&db, "SELECT * FROM u WHERE id LIKE '1'").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn like_escape_makes_wildcards_literal() {
    let dir = std::env::temp_dir().join(format!("pd_like_esc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = Database::open(&dir).unwrap();
    execute(&db, "CREATE TABLE e (id INT PRIMARY KEY, s TEXT)").unwrap();
    execute(&db, "INSERT INTO e VALUES (1, '50%'), (2, '500'), (3, 'a_b'), (4, 'axb'), (5, 'a!b'), (6, 'ünï'), (7, NULL)").unwrap();
    assert_eq!(
        count(&db, "SELECT * FROM e WHERE s LIKE '50!%' ESCAPE '!'"),
        1
    );
    assert_eq!(count(&db, "SELECT * FROM e WHERE s LIKE '50%'"), 2);
    assert_eq!(
        count(&db, "SELECT * FROM e WHERE s LIKE 'a!_b' ESCAPE '!'"),
        1
    );
    assert_eq!(count(&db, "SELECT * FROM e WHERE s LIKE 'a_b'"), 3);
    assert_eq!(
        count(&db, "SELECT * FROM e WHERE s LIKE 'a!!b' ESCAPE '!'"),
        1
    );
    assert_eq!(
        count(&db, "SELECT * FROM e WHERE s LIKE 'a\\_b' ESCAPE '\\'"),
        1
    );
    assert_eq!(
        count(&db, "SELECT * FROM e WHERE s LIKE 'ü_ï' ESCAPE '!'"),
        1
    );
    assert_eq!(count(&db, "SELECT * FROM e WHERE s LIKE '%' ESCAPE '!'"), 6);
    assert_eq!(
        count(&db, "SELECT * FROM e WHERE NOT s LIKE '50!%' ESCAPE '!'"),
        5
    );
    assert!(execute(&db, "SELECT * FROM e WHERE s LIKE 'a!' ESCAPE '!'")
        .unwrap_err()
        .to_string()
        .contains("ends with the ESCAPE character"));
    assert!(execute(&db, "SELECT * FROM e WHERE s LIKE 'a' ESCAPE '!!'")
        .unwrap_err()
        .to_string()
        .contains("ESCAPE needs a single character string"));
    assert!(execute(&db, "SELECT * FROM e WHERE s LIKE 'a' ESCAPE 5")
        .unwrap_err()
        .to_string()
        .contains("ESCAPE needs a single character string"));
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn like_filters_update_delete_and_aggregates() {
    let dir = std::env::temp_dir().join(format!("pd_like2_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = Database::open(&dir).unwrap();
    execute(&db, "CREATE TABLE u (id INT PRIMARY KEY, s TEXT)").unwrap();
    execute(
        &db,
        "INSERT INTO u VALUES (1, 'abc'), (2, 'abd'), (3, 'xbc'), (4, NULL)",
    )
    .unwrap();
    execute(&db, "UPDATE u SET s = 'zzz' WHERE s LIKE 'a%'").unwrap();
    assert_eq!(count(&db, "SELECT * FROM u WHERE s = 'zzz'"), 2);
    assert_eq!(count(&db, "SELECT * FROM u WHERE s LIKE '%bc'"), 1);
    execute(&db, "DELETE FROM u WHERE s LIKE 'z_z'").unwrap();
    assert_eq!(count(&db, "SELECT * FROM u"), 2);
    let rows = execute(&db, "SELECT COUNT(*) FROM u WHERE s LIKE '%c'")
        .unwrap()
        .rows;
    assert_eq!(rows[0][0], parth_db::value::Value::Int(1));
    let _ = std::fs::remove_dir_all(&dir);
}
