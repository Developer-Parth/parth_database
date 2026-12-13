# parth_database


a database engine im building from scratch in rust


wip


homepage: https://parthdatabase.vercel.app - demo, playground and build instructions live there


![parth_db in-browser SQL playground](screenshots/playground.jpg)


## how to run this


the easy way (windows, no rust needed):
1. download parth_db_demo.zip from the release page: https://github.com/Developer-Parth/parth_database/releases/tag/v0.1.1
2. unzip it into a new folder
3. run start.cmd (server listens on 127.0.0.1:8787 only, browser opens http://127.0.0.1:8787/)
4. press Connect, address 127.0.0.1:8787, token reviewer-demo-token-2026
5. paste these one at a time and press Run:


```sql
CREATE TABLE t (id INT PRIMARY KEY, g TEXT, v INT)
INSERT INTO t VALUES (1,'a',10),(2,'a',20),(3,'b',5)
SELECT g, COUNT(*), SUM(v) FROM t GROUP BY g HAVING SUM(v) > 6 ORDER BY g
```


the last one should return one row: a, 2, 30.


the token is demo only. every table needs a PRIMARY KEY. if port 8787 is busy, change PARTH_DB_ADDR in start.cmd and use that address in Connect.


no install at all: in-browser playground at https://parthdatabase.vercel.app/playground/ (in memory, nothing saved).


building from source: cd engine, set PARTH_DB_DIR, PARTH_DB_TOKEN (min 16 chars, server won't start without it) and PARTH_DB_ADDR, then cargo run.


## AI usage

AI was used for ideation and bug fixes. The implementation, the design decisions and the debugging were done by me; AI did not write the code.
