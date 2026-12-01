use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const TOKEN: &str = "crash-test-token-1";

fn data_dir(tag: &str) -> std::path::PathBuf {
let dir = std::env::temp_dir().join(format!("parth_db_crash_{tag}"));
let _ = fs::remove_dir_all(&dir);
fs::create_dir_all(&dir).unwrap();
dir
}

fn spawn_server(dir: &Path, port: u16) -> Child {
Command::new(env!("CARGO_BIN_EXE_parth_db"))
.env("PARTH_DB_DIR", dir)
.env("PARTH_DB_ADDR", format!("127.0.0.1:{port}"))
.env("PARTH_DB_TOKEN", TOKEN)
.stdout(Stdio::null())
.stderr(Stdio::null())
.spawn()
.expect("spawn parth_db server")
}

fn wait_ready(port: u16) {
let deadline = Instant::now() + Duration::from_secs(20);
while Instant::now() < deadline {
if TcpStream::connect(("127.0.0.1", port)).is_ok() {
return;
}
sleep(Duration::from_millis(100));
}
panic!("server on port {port} did not start");
}

fn run_script(port: u16, script: &str) -> String {
let body = format!("{{\"sql\":{script:?}}}");
let request = format!(
"POST /api/sql HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {}\r\n\r\n{body}",
body.len()
);
let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
stream.write_all(request.as_bytes()).unwrap();
let mut raw = String::new();
stream.read_to_string(&mut raw).unwrap();
let (_, text) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
text.to_string()}

#[test]
fn crash_keeps_committed_rows() {
let dir = data_dir("keeps");
let port = 18811u16;
let mut first = spawn_server(&dir, port);
wait_ready(port);
let setup = run_script(port, "BEGIN; CREATE TABLE kv (k INTEGER PRIMARY KEY, v TEXT); INSERT INTO kv VALUES (1, 'crash_a'); INSERT INTO kv VALUES (2, 'crash_b'); COMMIT;");
assert!(!setup.contains("\"error\""), "setup failed: {setup}");
first.kill().unwrap();
first.wait().unwrap();
let port2 = port + 10;
let mut second = spawn_server(&dir, port2);
wait_ready(port2);
let after = run_script(port2, "SELECT v FROM kv ORDER BY k;");
second.kill().unwrap();
second.wait().unwrap();
assert!(after.contains("crash_a"), "missing crash_a after crash: {after}");
assert!(after.contains("crash_b"), "missing crash_b after crash: {after}");
}

#[test]
fn crash_drops_uncommitted_rows() {
let dir = data_dir("drops");
let port = 18812u16;
let mut first = spawn_server(&dir, port);
wait_ready(port);
let setup = run_script(port, "BEGIN; CREATE TABLE kv (k INTEGER PRIMARY KEY, v TEXT); INSERT INTO kv VALUES (1, 'crash_a'); COMMIT;");
assert!(!setup.contains("\"error\""), "setup failed: {setup}");
run_script(port, "BEGIN; INSERT INTO kv VALUES (2, 'crash_c');");
first.kill().unwrap();
first.wait().unwrap();
let port2 = port + 10;
let mut second = spawn_server(&dir, port2);
wait_ready(port2);
let after = run_script(port2, "SELECT v FROM kv ORDER BY k;");
second.kill().unwrap();
second.wait().unwrap();
assert!(after.contains("crash_a"), "missing crash_a after crash: {after}");
assert!(!after.contains("crash_c"), "uncommitted row survived crash: {after}");
}
