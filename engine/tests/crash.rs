use parth_db::json::{parse, Json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const TOKEN: &str = "test-token-0123456789abcdef";

struct Server {
    child: Child,
    addr: SocketAddr,
    _out: BufReader<ChildStdout>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn datadir(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("parth_crash_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn start(dir: &PathBuf) -> Server {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr: SocketAddr = format!("127.0.0.1:{}", port).parse().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_parth_db"))
        .env("PARTH_DB_DIR", dir)
        .env("PARTH_DB_ADDR", addr.to_string())
        .env("PARTH_DB_TOKEN", TOKEN)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("listening"));
    Server {
        child,
        addr,
        _out: out,
    }
}

fn try_sql(addr: SocketAddr, statement: &str) -> Option<(u16, String)> {
    let mut stream = TcpStream::connect(addr).ok()?;
    let body = Json::Object(
        [("sql".to_string(), Json::String(statement.into()))]
            .into_iter()
            .collect(),
    )
    .to_string_compact();
    let request = format!(
        "POST /api/sql HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{}",
        TOKEN,
        body.len(),
        body
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let (head, rest) = raw.split_once("\r\n\r\n")?;
    let status = head.split(' ').nth(1)?.parse().ok()?;
    Some((status, rest.to_string()))
}

fn rows(addr: SocketAddr, statement: &str) -> Vec<Vec<f64>> {
    let (status, text) = try_sql(addr, statement).unwrap();
    assert_eq!(status, 200);
    let parsed = parse(&text).unwrap();
    match parsed.get("rows") {
        Some(Json::Array(all)) => all
            .iter()
            .map(|row| match row {
                Json::Array(cells) => cells
                    .iter()
                    .map(|c| match c {
                        Json::Number(n) => *n,
                        _ => panic!("not a number"),
                    })
                    .collect(),
                _ => panic!("row is not an array"),
            })
            .collect(),
        _ => panic!("no rows"),
    }
}

fn kill_when_acked(server: &mut Server, acked: &Arc<AtomicUsize>, at_least: usize) {
    while acked.load(Ordering::SeqCst) < at_least {
        thread::sleep(Duration::from_millis(5));
    }
    server.child.kill().unwrap();
    server.child.wait().unwrap();
}

#[test]
fn acknowledged_inserts_survive_hard_kill() {
    let dir = datadir("insert");
    let mut server = start(&dir);
    let addr = server.addr;
    assert_eq!(
        try_sql(addr, "CREATE TABLE t (id INT PRIMARY KEY, v INT)")
            .unwrap()
            .0,
        200
    );
    let acked = Arc::new(AtomicUsize::new(0));
    let counter = acked.clone();
    let writer = thread::spawn(move || {
        for id in 1..100000usize {
            match try_sql(addr, &format!("INSERT INTO t VALUES ({}, {})", id, id * 2)) {
                Some((200, _)) => counter.store(id, Ordering::SeqCst),
                _ => break,
            }
        }
    });
    kill_when_acked(&mut server, &acked, 40);
    writer.join().unwrap();
    let confirmed = acked.load(Ordering::SeqCst);

    let second = start(&dir);
    let found = rows(second.addr, "SELECT id, v FROM t ORDER BY id");
    assert!(found.len() >= confirmed);
    assert!(found.len() <= confirmed + 1);
    for (i, row) in found.iter().enumerate() {
        assert_eq!(row[0], (i + 1) as f64);
        assert_eq!(row[1], ((i + 1) * 2) as f64);
    }
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multi_row_update_is_all_or_nothing_after_hard_kill() {
    let dir = datadir("update");
    let mut server = start(&dir);
    let addr = server.addr;
    assert_eq!(
        try_sql(addr, "CREATE TABLE t (id INT PRIMARY KEY, v INT)")
            .unwrap()
            .0,
        200
    );
    for id in 1..=100 {
        assert_eq!(
            try_sql(addr, &format!("INSERT INTO t VALUES ({}, 0)", id))
                .unwrap()
                .0,
            200
        );
    }
    let acked = Arc::new(AtomicUsize::new(0));
    let counter = acked.clone();
    let writer = thread::spawn(move || {
        for k in 1..100000usize {
            match try_sql(addr, &format!("UPDATE t SET v = {}", k)) {
                Some((200, _)) => counter.store(k, Ordering::SeqCst),
                _ => break,
            }
        }
    });
    kill_when_acked(&mut server, &acked, 30);
    writer.join().unwrap();
    let confirmed = acked.load(Ordering::SeqCst) as f64;

    let second = start(&dir);
    let found = rows(second.addr, "SELECT id, v FROM t ORDER BY id");
    assert_eq!(found.len(), 100);
    let value = found[0][1];
    assert!(value == confirmed || value == confirmed + 1.0);
    for row in &found {
        assert_eq!(row[1], value);
    }
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn transaction_commit_is_all_or_nothing_after_hard_kill() {
    let dir = datadir("txn");
    let mut server = start(&dir);
    let addr = server.addr;
    assert_eq!(
        try_sql(addr, "CREATE TABLE a (id INT PRIMARY KEY, v INT)")
            .unwrap()
            .0,
        200
    );
    assert_eq!(
        try_sql(addr, "CREATE TABLE b (id INT PRIMARY KEY, v INT)")
            .unwrap()
            .0,
        200
    );
    for id in 1..50 {
        assert_eq!(
            try_sql(addr, &format!("INSERT INTO a VALUES ({}, 0)", id))
                .unwrap()
                .0,
            200
        );
        assert_eq!(
            try_sql(addr, &format!("INSERT INTO b VALUES ({}, 0)", id))
                .unwrap()
                .0,
            200
        );
    }
    let acked = Arc::new(AtomicUsize::new(0));
    let counter = acked.clone();
    let writer = thread::spawn(move || {
        for k in 1..100000usize {
            let script = format!(
                "BEGIN; UPDATE a SET v = {}; UPDATE b SET v = {}; COMMIT;",
                k, k
            );
            match try_sql(addr, &script) {
                Some((200, _)) => counter.store(k, Ordering::SeqCst),
                _ => break,
            }
        }
    });
    kill_when_acked(&mut server, &acked, 30);
    writer.join().unwrap();
    let confirmed = acked.load(Ordering::SeqCst) as f64;

    let second = start(&dir);
    let a = rows(second.addr, "SELECT id, v FROM a ORDER BY id");
    let b = rows(second.addr, "SELECT id, v FROM b ORDER BY id");
    assert_eq!(a.len(), 49);
    assert_eq!(b.len(), 49);
    let value = a[0][1];
    assert!(value == confirmed || value == confirmed + 1.0);
    for row in a.iter().chain(b.iter()) {
        assert_eq!(row[1], value);
    }
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aggregates_over_transaction_pairs_are_consistent_after_hard_kill() {
    let dir = datadir("aggpairs");
    let mut server = start(&dir);
    let addr = server.addr;
    assert_eq!(
        try_sql(addr, "CREATE TABLE p (id INT PRIMARY KEY, k INT, side INT)")
            .unwrap()
            .0,
        200
    );
    let acked = Arc::new(AtomicUsize::new(0));
    let counter = acked.clone();
    let writer = thread::spawn(move || {
        for k in 1..100000usize {
            let script = format!("BEGIN; INSERT INTO p VALUES ({}, {}, 0); INSERT INTO p VALUES ({}, {}, 1); COMMIT;", k, k, k + 1000000, k);
            match try_sql(addr, &script) {
                Some((200, _)) => counter.store(k, Ordering::SeqCst),
                _ => break,
            }
        }
    });
    kill_when_acked(&mut server, &acked, 30);
    writer.join().unwrap();
    let confirmed = acked.load(Ordering::SeqCst) as f64;
    let second = start(&dir);
    let sides = rows(
        second.addr,
        "SELECT side, COUNT(*) FROM p GROUP BY side ORDER BY side",
    );
    assert_eq!(sides.len(), 2);
    assert_eq!(sides[0][1], sides[1][1]);
    assert!(sides[0][1] >= confirmed);
    let lone = rows(
        second.addr,
        "SELECT k FROM p GROUP BY k HAVING COUNT(*) = 1",
    );
    assert_eq!(lone.len(), 0);
    let distinct = rows(second.addr, "SELECT COUNT(DISTINCT k) FROM p");
    assert_eq!(distinct[0][0], sides[0][1]);
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}

fn big_body(k: usize) -> String {
    let mut s = format!("body{}_", k);
    while s.len() < 1500 {
        s.push('x');
    }
    s
}

#[test]
fn large_value_transaction_pairs_are_all_or_nothing_after_hard_kill() {
    let dir = datadir("bigpair");
    let mut server = start(&dir);
    let addr = server.addr;
    assert_eq!(
        try_sql(addr, "CREATE TABLE a (id INT PRIMARY KEY, body TEXT)")
            .unwrap()
            .0,
        200
    );
    assert_eq!(
        try_sql(addr, "CREATE TABLE b (id INT PRIMARY KEY, body TEXT)")
            .unwrap()
            .0,
        200
    );
    let acked = Arc::new(AtomicUsize::new(0));
    let counter = acked.clone();
    let writer = thread::spawn(move || {
        for k in 1..100000usize {
            let body = big_body(k);
            let script = format!(
                "BEGIN; INSERT INTO a VALUES ({}, '{}'); INSERT INTO b VALUES ({}, '{}'); COMMIT;",
                k, body, k, body
            );
            match try_sql(addr, &script) {
                Some((200, _)) => counter.store(k, Ordering::SeqCst),
                _ => break,
            }
        }
    });
    kill_when_acked(&mut server, &acked, 20);
    writer.join().unwrap();
    let confirmed = acked.load(Ordering::SeqCst);

    let second = start(&dir);
    let a = rows(second.addr, "SELECT id FROM a ORDER BY id");
    let b = rows(second.addr, "SELECT id FROM b ORDER BY id");
    assert_eq!(a.len(), b.len());
    assert!(a.len() >= confirmed && a.len() <= confirmed + 1);
    for k in 1..=a.len() {
        for table in ["a", "b"] {
            let sql = format!(
                "SELECT COUNT(*) FROM {} WHERE id = {} AND body = '{}'",
                table,
                k,
                big_body(k)
            );
            let found = rows(second.addr, &sql);
            assert_eq!(found[0][0], 1.0);
        }
    }
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn large_value_update_pairs_are_all_or_nothing_after_hard_kill() {
    let dir = datadir("bigupd");
    let mut server = start(&dir);
    let addr = server.addr;
    assert_eq!(
        try_sql(addr, "CREATE TABLE a (id INT PRIMARY KEY, body TEXT)")
            .unwrap()
            .0,
        200
    );
    assert_eq!(
        try_sql(addr, "CREATE TABLE b (id INT PRIMARY KEY, body TEXT)")
            .unwrap()
            .0,
        200
    );
    let seed = format!(
        "BEGIN; INSERT INTO a VALUES (1, '{}'); INSERT INTO b VALUES (1, '{}'); COMMIT;",
        big_body(0),
        big_body(0)
    );
    assert_eq!(try_sql(addr, &seed).unwrap().0, 200);
    let acked = Arc::new(AtomicUsize::new(0));
    let counter = acked.clone();
    let writer = thread::spawn(move || {
        for r in 1..100000usize {
            let body = big_body(r);
            let script = format!("BEGIN; UPDATE a SET body = '{}' WHERE id = 1; UPDATE b SET body = '{}' WHERE id = 1; COMMIT;", body, body);
            match try_sql(addr, &script) {
                Some((200, _)) => counter.store(r, Ordering::SeqCst),
                _ => break,
            }
        }
    });
    kill_when_acked(&mut server, &acked, 20);
    writer.join().unwrap();
    let confirmed = acked.load(Ordering::SeqCst);
    let second = start(&dir);
    let holds = |t: &str, r: usize| {
        let sql = format!(
            "SELECT COUNT(*) FROM {} WHERE id = 1 AND body = '{}'",
            t,
            big_body(r)
        );
        rows(second.addr, &sql)[0][0] == 1.0
    };
    let in_a = [confirmed, confirmed + 1]
        .iter()
        .copied()
        .find(|r| holds("a", *r));
    assert!(in_a.is_some());
    assert!(holds("b", in_a.unwrap()));
    assert_eq!(rows(second.addr, "SELECT id FROM a").len(), 1);
    assert_eq!(rows(second.addr, "SELECT id FROM b").len(), 1);
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn large_value_delete_pairs_are_all_or_nothing_after_hard_kill() {
    let dir = datadir("bigdel");
    let mut server = start(&dir);
    let addr = server.addr;
    assert_eq!(
        try_sql(addr, "CREATE TABLE a (id INT PRIMARY KEY, body TEXT)")
            .unwrap()
            .0,
        200
    );
    assert_eq!(
        try_sql(addr, "CREATE TABLE b (id INT PRIMARY KEY, body TEXT)")
            .unwrap()
            .0,
        200
    );
    let total = 100usize;
    let mut seed = String::from("BEGIN;");
    for k in 1..=total {
        let body = big_body(k);
        seed.push_str(&format!(
            " INSERT INTO a VALUES ({}, '{}'); INSERT INTO b VALUES ({}, '{}');",
            k, body, k, body
        ));
    }
    seed.push_str(" COMMIT;");
    assert_eq!(try_sql(addr, &seed).unwrap().0, 200);
    let acked = Arc::new(AtomicUsize::new(0));
    let counter = acked.clone();
    let writer = thread::spawn(move || {
        for k in 1..=total {
            let script = format!(
                "BEGIN; DELETE FROM a WHERE id = {}; DELETE FROM b WHERE id = {}; COMMIT;",
                k, k
            );
            match try_sql(addr, &script) {
                Some((200, _)) => counter.store(k, Ordering::SeqCst),
                _ => break,
            }
        }
    });
    kill_when_acked(&mut server, &acked, 20);
    writer.join().unwrap();
    let confirmed = acked.load(Ordering::SeqCst);
    let second = start(&dir);
    let a = rows(second.addr, "SELECT id FROM a ORDER BY id");
    let b = rows(second.addr, "SELECT id FROM b ORDER BY id");
    assert_eq!(a.len(), b.len());
    assert!(a.len() <= total - confirmed && a.len() + 1 >= total - confirmed);
    for i in 0..a.len() {
        assert_eq!(a[i][0], b[i][0]);
        let id = a[i][0] as usize;
        assert!(id > confirmed);
        for table in ["a", "b"] {
            let sql = format!(
                "SELECT COUNT(*) FROM {} WHERE id = {} AND body = '{}'",
                table,
                id,
                big_body(id)
            );
            assert_eq!(rows(second.addr, &sql)[0][0], 1.0);
        }
    }
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn crash_keeps_committed_rows() {
    let dir = datadir("keeps");
    let mut first = start(&dir);
    let (code, _) = try_sql(
        first.addr,
        "BEGIN; CREATE TABLE kv (k INTEGER PRIMARY KEY, v TEXT); INSERT INTO kv VALUES (1, 'crash_a'); COMMIT;",
    )
    .unwrap();
    assert_eq!(code, 200);
    first.child.kill().unwrap();
    first.child.wait().unwrap();
    let second = start(&dir);
    let (_, body) = try_sql(second.addr, "SELECT k, v FROM kv").unwrap();
    assert!(body.contains("crash_a"), "committed row missing: {body}");
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn crash_drops_uncommitted_rows() {
    let dir = datadir("drops");
    let mut first = start(&dir);
    let (code, _) = try_sql(first.addr, "CREATE TABLE kv (k INTEGER PRIMARY KEY, v TEXT)").unwrap();
    assert_eq!(code, 200);
    let _ = try_sql(first.addr, "BEGIN; INSERT INTO kv VALUES (1, 'crash_b');");
    first.child.kill().unwrap();
    first.child.wait().unwrap();
    let second = start(&dir);
    let (_, body) = try_sql(second.addr, "SELECT k, v FROM kv").unwrap();
    assert!(!body.contains("crash_b"), "uncommitted row present: {body}");
    drop(second);
    let _ = std::fs::remove_dir_all(&dir);
}
