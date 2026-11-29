# parth_database architecture

## Storage
- One data file, `data.pdb`, made of 4096-byte pages, plus a `LOCK` file.
- Pages hold a copy-on-write B+tree. A write never edits a live page. It writes new pages, then switches the root by writing one of two meta pages.
- Every page carries a CRC. A torn or corrupt page is detected on read.
- The two meta pages alternate. On open, the valid meta page with the highest sequence number wins, so a crash during a write leaves the previous tree intact.
- Pages freed by a write are reused later.

## Tables and SQL
- Tables and their schemas are stored in the same B+tree as the rows.
- The SQL layer has a lexer, a parser and an executor. Supported: CREATE TABLE, INSERT, SELECT with WHERE, ORDER BY and LIMIT, UPDATE, DELETE, DROP TABLE.
- Column types: INT, REAL, TEXT, BOOL. A single primary key column is used as the B-tree key.

## Limits
- A key is at most 500 bytes. A row value is at most 1 MiB (1048576 bytes) of storage. This is separate from the 1 MB HTTP request body limit.

## Large values
- Values over 700 bytes, and any value that starts with four 0xFF bytes, are stored as a 20-byte head plus 900-byte chunks under reserved keys that start with the bytes 0x00 0x4F. The head holds the length, a blob id and a CRC32 of the whole value. A counter record under the bytes 0x00 0x4E holds the next blob id and the chunk count.
- A put, replace or delete changes the head, its chunks and the counter in the same B+tree commit, so a crash or a rolled back transaction leaves no orphan chunks. Keys that start with 0x00 0x4E or 0x00 0x4F are rejected, and scans and counts hide the reserved range.
- check() verifies chunk key shape, lengths, checksums, missing or extra chunks and the recorded chunk count, and reports Corrupt on any mismatch.
- A database that holds only small values keeps the old layout. Downgrading to an older build after storing a large value is not supported. Reading the old row decoder shows it returns a decode error for such a head instead of looping, but no old binary was run against a new file.
- Internal B-tree nodes are not merged after deletes.
- One writer at a time. A script can use BEGIN, COMMIT and ROLLBACK (parser.rs, txn.rs; test txn.rs). There is no savepoint syntax.
- No UNION, savepoints, secondary indexes or ALTER. GROUP BY, aggregates and HAVING are supported (exec.rs, aggregate.rs; test aggregate_recovery.rs). JOIN is an inner equi-join of two tables using a hash join over rows bounded by the materialization cap; NULL keys never match (exec.rs, parser.rs; test join.rs). A JOIN may carry a WHERE on qualified table.column names (test join.rs).
- The containing directory is not explicitly synced when the data file is created or migrated, and no test covers that step. Power-loss durability is unverified.

## HTTP API
- Endpoints: GET /api/health, GET /api/tables, GET /api/tables/{name}/rows, POST /api/sql.
- The server uses only the Rust standard library. Request bodies are limited to 1 MB. Statements run one at a time.

## Security boundary
- PARTH_DB_TOKEN is required. The server exits with code 2 if it is missing. A token shorter than 16 characters is rejected at startup, which prints "cannot start server" and exits with code 1. The server never generates a token.
- All endpoints except /api/health need `Authorization: Bearer <token>`.
- The server binds to loopback only unless PARTH_DB_ALLOW_REMOTE is set.
- There is no TLS and no rate limiting. CORS allows any origin, so the token is the only protection. Do not expose the server to an untrusted network.
- The web page keeps the token in memory only.