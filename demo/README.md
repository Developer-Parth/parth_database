# parth_database - windows demo

a small sql engine. this zip has the server (parth_db.exe), the launcher (start.cmd) and this file.

run it: double-click start.cmd. your browser opens http://127.0.0.1:8787/ - press Connect, address 127.0.0.1:8787, token reviewer-demo-token-2026.

try this, one line at a time:
```sql
CREATE TABLE t (id INT PRIMARY KEY, g TEXT, v INT)
INSERT INTO t VALUES (1,'a',10),(2,'a',20),(3,'b',5)
SELECT g, COUNT(*), SUM(v) FROM t GROUP BY g HAVING SUM(v) > 6 ORDER BY g
```
the last one should return one row: a, 2, 30.

notes: the token is demo only and the server listens on 127.0.0.1 only. every table needs a PRIMARY KEY. if port 8787 is busy, edit PARTH_DB_ADDR in start.cmd and use that address in Connect.

more: https://parthdatabase.vercel.app - homepage, playground, docs.