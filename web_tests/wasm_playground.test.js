const assert = require("assert");
const fs = require("fs");
const path = require("path");

const bytes = fs.readFileSync(path.join(__dirname, "..", "playground", "parth_db.wasm"));
const wasm = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports;

function run(text) {
  const encoded = new TextEncoder().encode(text);
  const ptr = wasm.input_buffer(encoded.length);
  assert.notStrictEqual(ptr, 0);
  new Uint8Array(wasm.memory.buffer, ptr, encoded.length).set(encoded);
  const length = wasm.run(encoded.length);
  const out = new Uint8Array(wasm.memory.buffer, wasm.output_buffer(), length);
  return JSON.parse(new TextDecoder().decode(out));
}

const script = "BEGIN; CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO t VALUES (1, 'a'); SELECT * FROM t; COMMIT;";

wasm.reset();
const first = run(script);
assert.strictEqual(first.committed, true);
assert.deepStrictEqual(first.results[2].rows, [[1, "a"]]);

const again = run(script);
assert.ok(again.error.includes("table exists"));

wasm.reset();
const warm = run(script);
assert.strictEqual(warm.committed, true);
const before = wasm.memory.buffer.byteLength;
for (let i = 0; i < 2000; i++) {
  wasm.reset();
  const result = run(script);
  assert.strictEqual(result.committed, true);
}
assert.strictEqual(wasm.memory.buffer.byteLength, before);

wasm.reset();
run("CREATE TABLE u (id INTEGER PRIMARY KEY, name TEXT)");
run("INSERT INTO u VALUES (1, 'héllo ✓')");
assert.deepStrictEqual(run("SELECT * FROM u").rows, [[1, "héllo ✓"]]);

const badPtr = wasm.input_buffer(2);
new Uint8Array(wasm.memory.buffer, badPtr, 2).set([0xff, 0xfe]);
const badLength = wasm.run(2);
const badOut = new Uint8Array(wasm.memory.buffer, wasm.output_buffer(), badLength);
assert.ok(JSON.parse(new TextDecoder().decode(badOut)).error);

assert.strictEqual(wasm.input_buffer((1 << 20) + 1), 0);

wasm.input_buffer(4);
const overLength = wasm.run(100);
const overOut = new Uint8Array(wasm.memory.buffer, wasm.output_buffer(), overLength);
assert.ok(JSON.parse(new TextDecoder().decode(overOut)).error);

assert.ok(run("SELECT * FROM u JOIN u ON 1 = 1").error);

wasm.reset();
assert.ok(run("SELECT * FROM u").error);

wasm.reset();
const grouped = run("BEGIN; CREATE TABLE t (id INTEGER PRIMARY KEY, g TEXT, v INTEGER); INSERT INTO t VALUES (1, 'a', 1); INSERT INTO t VALUES (2, 'a', 2); INSERT INTO t VALUES (3, 'b', 5); INSERT INTO t VALUES (4, 'b', 6); INSERT INTO t VALUES (5, 'c', 10); SELECT g, SUM(v) FROM t GROUP BY g HAVING SUM(v) > 10 OR COUNT(*) = 1 ORDER BY g; COMMIT;");
assert.strictEqual(grouped.committed, true);
assert.deepStrictEqual(grouped.results[6].rows, [["b", 11], ["c", 10]]);

wasm.reset();
const like = run("BEGIN; CREATE TABLE e (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO e VALUES (1, '50%'), (2, '500'), (3, 'a_b'), (4, 'axb'); SELECT id FROM e WHERE s LIKE '50!%' ESCAPE '!'; SELECT id FROM e WHERE s LIKE 'a!_b' ESCAPE '!'; COMMIT");
assert.strictEqual(like.committed, true);
assert.deepStrictEqual(like.results[2].rows, [[1]]);
assert.deepStrictEqual(like.results[3].rows, [[3]]);
wasm.reset();
const esc = run("BEGIN; CREATE TABLE z (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO z VALUES (1, 'a!'); SELECT s FROM z WHERE s LIKE 'a!' ESCAPE '!'; COMMIT");
assert.ok(String(esc.error).includes("ends with the ESCAPE character"), JSON.stringify(esc));
const wide = run("BEGIN; CREATE TABLE z (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO z VALUES (1, 'a!'); SELECT s FROM z WHERE s LIKE 'a' ESCAPE '!!'; COMMIT");
assert.ok(String(wide.error).includes("ESCAPE needs a single character string"), JSON.stringify(wide));
const num = run("BEGIN; CREATE TABLE z (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO z VALUES (1, 'a!'); SELECT s FROM z WHERE s LIKE 'a' ESCAPE 5; COMMIT");
assert.ok(String(num.error).includes("ESCAPE needs a single character string"), JSON.stringify(num));
wasm.reset();
const self = run("BEGIN; CREATE TABLE e (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO e VALUES (1, 'a!b'), (2, NULL); SELECT id FROM e WHERE s LIKE 'a!!b' ESCAPE '!'; SELECT id FROM e WHERE NOT s LIKE 'zzz' ESCAPE '!'; COMMIT");
assert.strictEqual(self.committed, true, JSON.stringify(self));
assert.deepStrictEqual(self.results[2].rows, [[1]]);
assert.deepStrictEqual(self.results[3].rows, [[1]]);
wasm.reset();
const cs = run("BEGIN; CREATE TABLE c (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO c VALUES (1, 'Abc'); SELECT id FROM c WHERE s LIKE 'abc'; SELECT id FROM c WHERE s LIKE 'Abc'; COMMIT");
assert.strictEqual(cs.committed, true, JSON.stringify(cs));
assert.deepStrictEqual(cs.results[2].rows, []);
assert.deepStrictEqual(cs.results[3].rows, [[1]]);
wasm.reset();
const np = run("BEGIN; CREATE TABLE n (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO n VALUES (1, 'a'); SELECT id FROM n WHERE s LIKE NULL; SELECT id FROM n WHERE NOT s LIKE NULL; COMMIT");
assert.strictEqual(np.committed, true, JSON.stringify(np));
assert.deepStrictEqual(np.results[2].rows, []);
assert.deepStrictEqual(np.results[3].rows, []);
wasm.reset();
const nt = run("BEGIN; CREATE TABLE m (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO m VALUES (1, 'a'); SELECT id FROM m WHERE id LIKE '1'; COMMIT");
assert.ok(String(nt.error).includes("LIKE needs text on both sides"), JSON.stringify(nt));
wasm.reset();
const un = run("BEGIN; CREATE TABLE u (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO u VALUES (1, 'abc'), (2, 'abbc'); SELECT id FROM u WHERE s LIKE 'a_c'; COMMIT");
assert.strictEqual(un.committed, true, JSON.stringify(un));
assert.deepStrictEqual(un.results[2].rows, [[1]]);
wasm.reset();
const sf = run("BEGIN; CREATE TABLE f (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO f VALUES (1, 'xyz'), (2, 'zyx'); SELECT id FROM f WHERE s LIKE '%z'; COMMIT");
assert.strictEqual(sf.committed, true, JSON.stringify(sf));
assert.deepStrictEqual(sf.results[2].rows, [[1]]);
wasm.reset();
const ex = run("BEGIN; CREATE TABLE x (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO x VALUES (1, 'abc'), (2, 'abd'); SELECT id FROM x WHERE s LIKE 'abc'; COMMIT");
assert.strictEqual(ex.committed, true, JSON.stringify(ex));
assert.deepStrictEqual(ex.results[2].rows, [[1]]);
wasm.reset();
const md = run("BEGIN; CREATE TABLE d (id INTEGER PRIMARY KEY, s TEXT); INSERT INTO d VALUES (1, 'abc'), (2, 'xyz'); SELECT id FROM d WHERE s LIKE '%b%'; COMMIT");
assert.strictEqual(md.committed, true, JSON.stringify(md));
assert.deepStrictEqual(md.results[2].rows, [[1]]);
wasm.reset();
const mixedJoin = run("BEGIN; CREATE TABLE a (id INTEGER PRIMARY KEY, k INTEGER); CREATE TABLE b (id INTEGER PRIMARY KEY, k REAL); INSERT INTO a VALUES (1, 1), (2, 2); INSERT INTO b VALUES (10, 1.0), (20, 2.0); SELECT a.id, b.id FROM a JOIN b ON a.k = b.k ORDER BY a.id; COMMIT");
assert.strictEqual(mixedJoin.committed, true, JSON.stringify(mixedJoin));
assert.deepStrictEqual(mixedJoin.results[4].rows, [[1, 10], [2, 20]]);
const reverseJoin = run("SELECT b.id, a.id FROM b JOIN a ON b.k = a.k ORDER BY b.id");
assert.deepStrictEqual(reverseJoin.rows, [[10, 1], [20, 2]]);