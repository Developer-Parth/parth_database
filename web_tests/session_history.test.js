var fs = require("fs");
var vm = require("vm");
var assert = require("assert");
var path = require("path");

function node() {
  var n = { children: [], handlers: {}, dataset: {}, value: "", className: "", disabled: false, checked: false };
  var text = "";
  Object.defineProperty(n, "textContent", {
    get: function () { return text; },
    set: function (v) { text = v; n.children = []; }
  });
  n.classList = { add: function () {}, remove: function () {}, toggle: function () {}, contains: function () { return false; } };
  n.appendChild = function (c) { n.children.push(c); return c; };
  n.insertBefore = function (c) { n.children.unshift(c); return c; };
  n.removeChild = function () {};
  n.setAttribute = function () {};
  n.focus = function () {};
  n.querySelectorAll = function () { return []; };
  n.addEventListener = function (name, fn) { n.handlers[name] = fn; };
  return n;
}

function fire(n, name) {
  return n.handlers[name]({ preventDefault: function () {}, key: "", ctrlKey: false, metaKey: false });
}

function memoryStorage(seed) {
  var data = Object.assign({}, seed || {});
  return {
    getItem: function (k) { return Object.prototype.hasOwnProperty.call(data, k) ? data[k] : null; },
    setItem: function (k, v) { data[k] = String(v); },
    removeItem: function (k) { delete data[k]; },
    key: function (i) { return Object.keys(data)[i]; },
    get length() { return Object.keys(data).length; }
  };
}

function boot(storage, route) {
  var nodes = {};
  var document = {
    body: node(),
    getElementById: function (id) { if (!nodes[id]) { nodes[id] = node(); } return nodes[id]; },
    createElement: function () { return node(); },
    createTextNode: function (t) { return { textContent: t }; }
  };
  var fetchFn = function (url, options) {
    var r = route(url, options || {});
    var respond = function () {
      return {
        ok: r.status === undefined || r.status < 400,
        status: r.status || 200,
        text: function () { return Promise.resolve(JSON.stringify(r.body)); },
        json: function () { return Promise.resolve(r.body); }
      };
    };
    return r.gate ? r.gate.then(respond) : Promise.resolve(respond());
  };
  var sandbox = {
    document: document,
    fetch: fetchFn,
    window: { localStorage: storage },
    console: console,
    setTimeout: setTimeout,
    clearTimeout: clearTimeout,
    URL: { createObjectURL: function () { return "blob:x"; }, revokeObjectURL: function () {} },
    Blob: function () {}
  };
  sandbox.window.document = document;
  sandbox.globalThis = sandbox;
  vm.createContext(sandbox);
  ["csv.js", "history.js", "paging.js", "latest.js", "guarded.js", "resultpager.js", "app.js"].forEach(function (name) {
    vm.runInContext(fs.readFileSync(path.join(__dirname, "..", name), "utf8"), sandbox, { filename: name });
  });
  return { el: document.getElementById };
}

function flush() {
  return new Promise(function (resolve) { setTimeout(resolve, 10); });
}

var okRoutes = function (url) {
  if (url.indexOf("/api/health") >= 0) { return { body: { ok: true } }; }
  if (url.indexOf("/api/sql") >= 0) { return { body: { results: [], committed: true } }; }
  return { body: { tables: [] } };
};

function connect(app, server) {
  app.el("server").value = server;
  app.el("token").value = "demo-token";
  fire(app.el("connect"), "submit");
  return flush();
}

function run(app, sql) {
  app.el("sql").value = sql;
  fire(app.el("run"), "click");
  return flush();
}

function entries(app) {
  return app.el("history").children.slice(1).map(function (o) { return o.textContent; });
}

function sessionHistory() {
  var app = boot(null, okRoutes);
  return connect(app, "http://a/").then(function () {
    return run(app, "SELECT 1");
  }).then(function () {
    return run(app, "SELECT 2");
  }).then(function () {
    return run(app, "SELECT 3");
  }).then(function () {
    assert.deepStrictEqual(entries(app), ["SELECT 3", "SELECT 2", "SELECT 1"]);
    app.el("history").value = "1";
    fire(app.el("history"), "change");
    assert.strictEqual(app.el("sql").value, "SELECT 2");
    return connect(app, "http://a/");
  }).then(function () {
    assert.deepStrictEqual(entries(app), ["SELECT 3", "SELECT 2", "SELECT 1"]);
    return connect(app, "http://b/");
  }).then(function () {
    assert.deepStrictEqual(entries(app), []);
  });
}

function failedThenDifferentServer() {
  var failing = false;
  var app = boot(null, function (url) {
    if (failing && url.indexOf("/api/health") >= 0) { return { status: 500, body: { error: "down" } }; }
    return okRoutes(url);
  });
  return connect(app, "http://a/").then(function () {
    return run(app, "SELECT 1");
  }).then(function () {
    failing = true;
    return connect(app, "http://b/");
  }).then(function () {
    failing = false;
    return connect(app, "http://c/");
  }).then(function () {
    assert.deepStrictEqual(entries(app), []);
  });
}

function rememberedHistory() {
  var storage = memoryStorage({ parth_db_remember_history: "1" });
  var first = boot(storage, okRoutes);
  return connect(first, "http://a/").then(function () {
    return run(first, "SELECT 1");
  }).then(function () {
    return run(first, "SELECT 2");
  }).then(function () {
    var second = boot(storage, okRoutes);
    return connect(second, "http://a/").then(function () {
      assert.deepStrictEqual(entries(second), ["SELECT 2", "SELECT 1"]);
      return connect(second, "http://b/");
    }).then(function () {
      assert.deepStrictEqual(entries(second), []);
      second.el("remember").checked = false;
      fire(second.el("remember"), "change");
      assert.strictEqual(storage.getItem("parth_db_history:http://a"), null);
    });
  });
}

function staleConnect() {
  var release;
  var held = new Promise(function (r) { release = r; });
  var app = boot(null, function (url) {
    if (url.indexOf("http://a/api/health") === 0) { return { gate: held, status: 500, body: { error: "late failure" } }; }
    return okRoutes(url);
  });
  app.el("server").value = "http://a/";
  app.el("token").value = "demo-token";
  fire(app.el("connect"), "submit");
  return connect(app, "http://b/").then(function () {
    release();
    return flush();
  }).then(function () {
    assert.strictEqual(app.el("status").textContent, "Connected to http://b");
    return run(app, "SELECT 9");
  }).then(function () {
    assert.deepStrictEqual(entries(app), ["SELECT 9"]);
  });
}
function staleSuccess() {
  var release;
  var held = new Promise(function (r) { release = r; });
  var app = boot(null, function (url) {
    if (url.indexOf("http://a/api/health") === 0) {
      var ok = okRoutes(url);
      ok.gate = held;
      return ok;
    }
    if (url.indexOf("http://b/api/health") === 0) { return { status: 500, body: { error: "down" } }; }
    return okRoutes(url);
  });
  app.el("server").value = "http://a/";
  app.el("token").value = "demo-token";
  fire(app.el("connect"), "submit");
  return connect(app, "http://b/").then(function () {
    release();
    return flush().then(flush).then(flush);
  }).then(function () {
    assert.strictEqual(app.el("status").textContent, "health check failed");
  });
}
function staleInflight() {
  var release;
  var held = new Promise(function (r) { release = r; });
  var app = boot(null, function (url) {
    if (url.indexOf("http://a/api/sql") === 0) {
      var ok = okRoutes(url);
      ok.gate = held;
      return ok;
    }
    if (url.indexOf("http://b/api/health") === 0) { return { status: 500, body: { error: "down" } }; }
    return okRoutes(url);
  });
  return connect(app, "http://a/").then(function () {
    app.el("sql").value = "SELECT 7";
    fire(app.el("run"), "click");
    return connect(app, "http://b/");
  }).then(function () {
    release();
    return flush().then(flush).then(flush);
  }).then(function () {
    assert.strictEqual(app.el("status").textContent, "health check failed");
  });
}
function staleTables() {
  var release;
  var held = new Promise(function (r) { release = r; });
  var app = boot(null, function (url) {
    if (url.indexOf("http://a/api/tables") === 0) {
      return { gate: held, body: { tables: [{ name: "from_a", columns: [] }] } };
    }
    return okRoutes(url);
  });
  app.el("server").value = "http://a/";
  app.el("token").value = "demo-token";
  fire(app.el("connect"), "submit");
  return flush().then(function () {
    return connect(app, "http://b/");
  }).then(function () {
    release();
    return flush().then(flush).then(flush);
  }).then(function () {
    assert.strictEqual(app.el("tables-empty").textContent, "No tables yet.");
  });
}
function staleRows() {
  var release;
  var held = new Promise(function (r) { release = r; });
  var app = boot(null, function (url) {
    if (url.indexOf("http://a/api/tables/from_a/rows") === 0) {
      return { gate: held, body: { columns: [{ name: "id", type: "INT" }], rows: [[1]], total: 1 } };
    }
    if (url.indexOf("http://a/api/tables") === 0) {
      return { body: { tables: [{ name: "from_a", columns: [{ name: "id", type: "INT" }] }] } };
    }
    return okRoutes(url);
  });
  app.el("server").value = "http://a/";
  app.el("token").value = "demo-token";
  fire(app.el("connect"), "submit");
  return flush().then(flush).then(function () {
    fire(app.el("tables").children[0].children[0], "click");
    return connect(app, "http://b/");
  }).then(function () {
    var before = app.el("rows-wrap").children.length;
    release();
    return flush().then(flush).then(flush).then(function () {
      assert.strictEqual(app.el("rows-wrap").children.length, before);
    });
  });
}
function staleSql() {
  var release;
  var held = new Promise(function (r) { release = r; });
  var app = boot(null, function (url) {
    if (url.indexOf("http://a/api/sql") === 0) {
      return { gate: held, body: { results: [{ columns: ["n"], rows: [[1]] }], committed: true } };
    }
    return okRoutes(url);
  });
  return connect(app, "http://a/").then(function () {
    return run(app, "SELECT 1");
  }).then(function () {
    return connect(app, "http://b/");
  }).then(function () {
    release();
    return flush().then(flush).then(flush);
  }).then(function () {
    assert.strictEqual(app.el("message").textContent, "");
    assert.strictEqual(app.el("result-wrap").children.length, 0);
  });
}
function sameBaseStale() {
  var release;
  var held = new Promise(function (r) { release = r; });
  var calls = 0;
  var app = boot(null, function (url) {
    if (url.indexOf("/api/health") >= 0) {
      calls += 1;
      if (calls === 1) { return { gate: held, status: 401, body: { error: "unauthorized" } }; }
    }
    return okRoutes(url);
  });
  return connect(app, "http://a/").then(function () {
    return connect(app, "http://a/");
  }).then(function () {
    release();
    return flush();
  }).then(function () {
    assert.strictEqual(app.el("status").textContent, "Connected to http://a");
    return run(app, "SELECT 4");
  }).then(function () {
    assert.deepStrictEqual(entries(app), ["SELECT 4"]);
  });
}

function failedThenRemember() {
  var failing = false;
  var storage = memoryStorage();
  var app = boot(storage, function (url) {
    if (failing && url.indexOf("/api/health") >= 0) { return { status: 500, body: { error: "down" } }; }
    return okRoutes(url);
  });
  return connect(app, "http://a/").then(function () {
    return run(app, "SELECT 1");
  }).then(function () {
    failing = true;
    return connect(app, "http://b/");
  }).then(function () {
    assert.strictEqual(app.el("status").textContent, "health check failed");
    app.el("remember").checked = true;
    fire(app.el("remember"), "change");
    assert.strictEqual(storage.getItem("parth_db_history:http://b"), null);
    assert.notStrictEqual(storage.getItem("parth_db_history:http://a"), null);
  });
}

sessionHistory().then(failedThenDifferentServer).then(rememberedHistory).then(staleConnect).then(staleSuccess).then(staleInflight).then(staleTables).then(sameBaseStale).then(failedThenRemember).then(staleRows).then(staleSql).then(function () {
  console.log("session history test passed");
}).catch(function (err) {
  console.error(err);
  process.exit(1);
});
