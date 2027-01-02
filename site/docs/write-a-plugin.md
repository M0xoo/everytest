---
title: Write a plugin
description: Build a plugin that tests an SQLite database, in Python, JavaScript, Go, Rust or Ruby.
---

You can teach EveryTest to test anything, without changing EveryTest and without asking anyone. The web, terminal, Android and iPhone support are plugins too.

A plugin is a program named `everytest-<name>`. It reads one JSON request per line and answers each with one line. You can write it in any language that reads and prints lines.

1. Your program lists its actions. Each becomes a method in your tests.
2. A test asks for `<name>`. EveryTest finds the program, next to `everytest`, on the `PATH` or where the config says, and starts it.
3. Its steps and failures show up in every report like those of a web page.

All the messages are in the [plugin protocol](/docs/protocol/). [What you can extend](/docs/extend/) has the other kinds of plugin.

## Start from one that works

```sh
everytest plugin new fixture tools/notes.mjs
everytest plugin check ./tools/notes.mjs
```

The first command writes a plugin in JavaScript that tests the files of a folder. The second one checks that a plugin does all that EveryTest needs, whatever language it is in. Give it options as `folder=somewhere`.

## The program

Pick a language. They all do the same, so the test below works with each of them.

<section data-tab="Python">

Save this as `everytest-sqlite`, in a folder on your `PATH`, and make it executable with `chmod +x`. It needs nothing but Python.

```py everytest-sqlite
#!/usr/bin/env python3
import json, sqlite3, sys, time

ACTIONS = [
    {"name": "run", "kind": "act", "description": "Run a statement"},
    {"name": "rows", "kind": "read", "description": "The rows a query finds"},
    {"name": "toHaveRow", "kind": "expect", "description": "A query finds something"},
]
OPTIONS = [{"name": "file", "description": "The database, in memory if there is none"}]
sessions = {}

def rows(db, args):
    values = args[1] if len(args) > 1 and isinstance(args[1], list) else []
    return db.execute(args[0], values).fetchall()

def has_row(db, usage):
    end = time.time() + usage["timeout"] / 1000
    while bool(rows(db, usage["args"])) == usage["not"]:
        if time.time() > end:
            raise TimeoutError(f"{'a' if usage['not'] else 'no'} row matches {usage['args'][0]}")
        time.sleep(0.02)

def answer(request):
    method, params = request["method"], request.get("params")
    if method == "hello":
        return {"name": "sqlite", "version": "1.0.0", "protocol": 1, "options": OPTIONS, "actions": ACTIONS}
    if method == "open":
        file = (params.get("options") or {}).get("file", ":memory:")
        sessions[request["id"]] = sqlite3.connect(file, isolation_level=None)
        return request["id"]
    if method == "close":
        sessions.pop(request["session"]).close()
    if method == "call":
        db = sessions[request["session"]]
        if request["action"] == "toHaveRow":
            return has_row(db, params)
        return rows(db, params["args"])

for line in sys.stdin:
    request = json.loads(line)
    try:
        reply = {"result": answer(request)}
    except TimeoutError as error:
        reply = {"error": {"code": "timeout", "message": str(error)}}
    except Exception as error:
        reply = {"error": {"code": "invalid", "message": str(error)}}
    print(json.dumps({"id": request["id"], **reply}), flush=True)
```

</section>
<section data-tab="JavaScript">

Save this as `everytest-sqlite`, in a folder on your `PATH`, and make it executable with `chmod +x`. It needs Node 22.13 or newer, which has SQLite built in.

```js everytest-sqlite
#!/usr/bin/env node
import { createInterface } from 'node:readline';
import { DatabaseSync } from 'node:sqlite';
import { setTimeout as sleep } from 'node:timers/promises';

const actions = [
  { name: 'run', kind: 'act', description: 'Run a statement' },
  { name: 'rows', kind: 'read', description: 'The rows a query finds' },
  { name: 'toHaveRow', kind: 'expect', description: 'A query finds something' },
];
const options = [{ name: 'file', description: 'The database, in memory if there is none' }];
const sessions = new Map();

const rows = (db, [query, values]) =>
  db.prepare(query).all(...(Array.isArray(values) ? values : [])).map(Object.values);

async function hasRow(db, { args, not, timeout }) {
  const end = Date.now() + timeout;
  while (rows(db, args).length > 0 === not) {
    if (Date.now() > end) throw Object.assign(new Error(`${not ? 'a' : 'no'} row matches ${args[0]}`), { code: 'timeout' });
    await sleep(20);
  }
}

async function answer({ id, method, session, action, params }) {
  const db = sessions.get(session);
  switch (method) {
    case 'hello': return { name: 'sqlite', version: '1.0.0', protocol: 1, options, actions };
    case 'open': sessions.set(id, new DatabaseSync(params.options?.file ?? ':memory:')); return id;
    case 'close': db.close(); sessions.delete(session); return;
    case 'call': return action === 'toHaveRow' ? hasRow(db, params) : rows(db, params.args);
  }
}

for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  answer(request).then(
    (result = null) => ({ result }),
    error => ({ error: { code: error.code === 'timeout' ? 'timeout' : 'invalid', message: error.message } }),
  ).then(reply => console.log(JSON.stringify({ id: request.id, ...reply })));
}
```

</section>
<section data-tab="Go">

Save this as `main.go` in a folder of its own:

```go main.go
package main

import (
    "bufio"
    "database/sql"
    "encoding/json"
    "errors"
    "fmt"
    "os"
    "time"

    _ "modernc.org/sqlite"
)

type object = map[string]any

type request struct {
    ID, Session    int
    Method, Action string
    Params         struct {
        Args    []any
        Not     bool
        Timeout int
        Options struct{ File string }
    }
}

type timeout string

func (t timeout) Error() string { return string(t) }

var sessions = map[int]*sql.DB{}

var actions = []object{
    {"name": "run", "kind": "act", "description": "Run a statement"},
    {"name": "rows", "kind": "read", "description": "The rows a query finds"},
    {"name": "toHaveRow", "kind": "expect", "description": "A query finds something"},
}

var options = []object{{"name": "file", "description": "The database, in memory if there is none"}}

func rows(db *sql.DB, args []any) ([][]any, error) {
    if len(args) == 0 {
        return nil, errors.New("expected a query")
    }
    var values []any
    if len(args) > 1 {
        values, _ = args[1].([]any)
    }
    found, err := db.Query(fmt.Sprint(args[0]), values...)
    if err != nil {
        return nil, err
    }
    defer found.Close()
    columns, _ := found.Columns()
    all := [][]any{}
    for found.Next() {
        row, places := make([]any, len(columns)), make([]any, len(columns))
        for i := range row {
            places[i] = &row[i]
        }
        if err := found.Scan(places...); err != nil {
            return nil, err
        }
        all = append(all, row)
    }
    return all, found.Err()
}

func hasRow(db *sql.DB, r request) error {
    end := time.Now().Add(time.Duration(r.Params.Timeout) * time.Millisecond)
    for {
        found, err := rows(db, r.Params.Args)
        if err != nil || (len(found) > 0) != r.Params.Not {
            return err
        }
        if time.Now().After(end) {
            word := map[bool]string{true: "a", false: "no"}[r.Params.Not]
            return timeout(fmt.Sprintf("%s row matches %s", word, r.Params.Args[0]))
        }
        time.Sleep(20 * time.Millisecond)
    }
}

func answer(r request) (any, error) {
    db := sessions[r.Session]
    switch r.Method {
    case "hello":
        return object{"name": "sqlite", "version": "1.0.0", "protocol": 1, "options": options, "actions": actions}, nil
    case "open":
        file := r.Params.Options.File
        if file == "" {
            file = ":memory:"
        }
        db, err := sql.Open("sqlite", file)
        if err != nil {
            return nil, err
        }
        db.SetMaxOpenConns(1)
        sessions[r.ID] = db
        return r.ID, nil
    case "close":
        delete(sessions, r.Session)
        return nil, db.Close()
    case "call":
        if r.Action == "toHaveRow" {
            return nil, hasRow(db, r)
        }
        return rows(db, r.Params.Args)
    }
    return nil, nil
}

func main() {
    in, out := json.NewDecoder(bufio.NewReader(os.Stdin)), json.NewEncoder(os.Stdout)
    for {
        var r request
        if in.Decode(&r) != nil {
            return
        }
        result, err := answer(r)
        if err == nil {
            out.Encode(object{"id": r.ID, "result": result})
            continue
        }
        code := "invalid"
        if errors.As(err, new(timeout)) {
            code = "timeout"
        }
        out.Encode(object{"id": r.ID, "error": object{"code": code, "message": err.Error()}})
    }
}
```

Then build it and put `everytest-sqlite` in a folder on your `PATH`:

```sh
go mod init everytest-sqlite
go get modernc.org/sqlite
go build
```

</section>
<section data-tab="Rust">

`everytest-plugin-sdk` takes care of the messages. You write what each action does. The built-in plugins use it too.

```toml Cargo.toml
[package]
name = "everytest-sqlite"
version = "1.0.0"
edition = "2024"

[dependencies]
everytest-plugin-sdk = { git = "https://github.com/M0xoo/everytest" }
rusqlite = { version = "0.37", features = ["bundled", "serde_json"] }
serde_json = { version = "1", features = ["raw_value"] }
tokio = { version = "1", features = ["full"] }
```

```rs src/main.rs
use std::{sync::Mutex, time::{Duration, Instant}};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, from_json, serve, to_json,
};
use rusqlite::{Connection, ToSql, params_from_iter, types::{ToSqlOutput, Value}};
use serde_json::{json, value::RawValue};

struct Sqlite;

fn text(args: &[serde_json::Value]) -> &str {
    args.first().and_then(|query| query.as_str()).unwrap_or_default()
}

fn rows(db: &Mutex<Connection>, args: &[serde_json::Value]) -> Result<Vec<Vec<serde_json::Value>>> {
    let find = || {
        let db = db.lock().unwrap();
        let mut query = db.prepare(text(args))?;
        let columns = query.column_count();
        let values = args.get(1).and_then(|values| values.as_array()).into_iter().flatten();
        let values = values.map(|value| value.as_str().map_or_else(|| value.to_sql(), |text| Ok(ToSqlOutput::from(text))));
        let values = values.collect::<rusqlite::Result<Vec<_>>>()?;
        let found = query.query_map(params_from_iter(values), |row| {
            (0..columns).map(|i| Ok(match row.get(i)? {
                Value::Integer(number) => json!(number),
                Value::Real(number) => json!(number),
                Value::Text(text) => json!(text),
                _ => json!(null),
            })).collect()
        })?;
        found.collect::<rusqlite::Result<_>>()
    };
    find().map_err(|error| PluginError::invalid(error.to_string()))
}

impl Plugin for Sqlite {
    type Session = Mutex<Connection>;

    fn name(&self) -> &str { "sqlite" }
    fn version(&self) -> &str { "1.0.0" }
    fn actions(&self) -> Vec<Action> {
        [
            (ActionKind::Act, "run", "Run a statement"),
            (ActionKind::Read, "rows", "The rows a query finds"),
            (ActionKind::Expect, "toHaveRow", "A query finds something"),
        ]
        .map(|(kind, name, about)| Action { kind, name: name.into(), description: about.into() })
        .into()
    }
    fn options(&self) -> Option<Vec<Setting>> {
        Some(vec![Setting { name: "file".into(), description: "The database, in memory if there is none".into() }])
    }

    async fn open(&self, setup: Option<&RawValue>, _: Events) -> Result<Self::Session> {
        let options = from_json::<Setup>(setup)?.options;
        let options: serde_json::Value = from_json(options.as_deref())?;
        let db = Connection::open(options["file"].as_str().unwrap_or(":memory:"));
        db.map(Mutex::new).map_err(PluginError::internal)
    }

    async fn call(&self, db: &Self::Session, action: &str, usage: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = from_json(usage)?;
        if action != "toHaveRow" {
            return to_json(&rows(db, &usage.args)?);
        }
        let end = Instant::now() + Duration::from_millis(usage.timeout);
        while rows(db, &usage.args)?.is_empty() != usage.not {
            if Instant::now() > end {
                let word = if usage.not { "a" } else { "no" };
                return Err(PluginError::timeout(format!("{word} row matches {}", text(&usage.args))));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        to_json(&())
    }

    async fn close(&self, _: &Self::Session) -> Result<()> { Ok(()) }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Sqlite).await
}
```

Then build it and put `target/release/everytest-sqlite` in a folder on your `PATH`:

```sh
cargo build --release
```

</section>
<section data-tab="Ruby">

Save this as `everytest-sqlite`, in a folder on your `PATH`, and make it executable with `chmod +x`. It needs the `sqlite3` gem.

```rb everytest-sqlite
#!/usr/bin/env ruby
require "json"
require "sqlite3"
require "timeout"

ACTIONS = [
  { name: "run", kind: "act", description: "Run a statement" },
  { name: "rows", kind: "read", description: "The rows a query finds" },
  { name: "toHaveRow", kind: "expect", description: "A query finds something" },
]
OPTIONS = [{ name: "file", description: "The database, in memory if there is none" }]
SESSIONS = {}

def rows(db, args)
  query, values = args
  db.execute(query, values.is_a?(Array) ? values : [])
end

def row?(db, usage)
  finish = Time.now + usage["timeout"] / 1000.0
  while rows(db, usage["args"]).any? == usage["not"]
    raise Timeout::Error, "#{usage["not"] ? "a" : "no"} row matches #{usage["args"][0]}" if Time.now > finish
    sleep 0.02
  end
end

def answer(request)
  params = request["params"]
  db = SESSIONS[request["session"]]
  case request["method"]
  when "hello"
    { name: "sqlite", version: "1.0.0", protocol: 1, options: OPTIONS, actions: ACTIONS }
  when "open"
    SESSIONS[request["id"]] = SQLite3::Database.new(params.dig("options", "file") || ":memory:")
    request["id"]
  when "close"
    SESSIONS.delete(request["session"]).close
    nil
  when "call"
    request["action"] == "toHaveRow" ? row?(db, params) : rows(db, params["args"])
  end
end

$stdout.sync = true
$stdin.each_line do |line|
  request = JSON.parse(line)
  reply = begin
    { result: answer(request) }
  rescue Timeout::Error => error
    { error: { code: "timeout", message: error.message } }
  rescue StandardError => error
    { error: { code: "invalid", message: error.message } }
  end
  puts JSON.generate({ id: request["id"], **reply })
end
```

</section>

## Use it in a test

The name of the plugin is the name you ask for. Its actions are the methods:

```ts tests/orders.spec.ts
import { test, expect } from 'everytest';

test('stores the order', async ({ sqlite }) => {
  await sqlite.run('create table orders (id integer, state text)');
  await sqlite.run('insert into orders values (?, ?)', [1042, 'placed']);

  await expect(sqlite).toHaveRow('select 1 from orders where id = 1042');
  expect(await sqlite.rows('select state from orders')).toEqual([['placed']]);
});
```

Put the folder of your plugin on the `PATH` for the run:

```sh
PATH="/path/to/folder:$PATH" everytest check
```

After you change your plugin, the next run starts the new one.

## Keep it in the project

The config can say which program a name stands for. Nobody has to install anything then:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  plugins: { sqlite: './tools/sqlite.mjs' },
});
```

The path starts at the folder of the config. It is a program that can be started, or a folder with a program called `plugin`. Files that end in `.mjs` or `.js` are run with Node.

EveryTest asks once whether it may run such a program, and writes its checksum to `everytest.lock`. Commit that file: CI only runs what is in it. A program that changed is asked about again.

The name can also be that of a plugin which comes with EveryTest, such as `terminal`, `android` or `chromium`. Yours is then used in its place, and each run says so.

A test that needs two of them opens another one, with options of its own: `const other = await sqlite.newSession({ file: 'other.db' })`. It gets none of the options in the config.

## The four kinds of action

| Kind | In a test |
|---|---|
| `act` | Does something: `sqlite.run(...)`. The test gets what you answer, if there is anything |
| `read` | Answers something and changes nothing: `sqlite.rows(...)` |
| `expect` | Checks something: `expect(sqlite).toHaveRow(...)` |
| `select` | Narrows down what comes next, like `getByText(...)` |

A `select` is never sent to you by itself. The next action has it in `target`: `sqlite.table('orders').count()` calls `count` with `"target": [{ "name": "table", "args": ["orders"] }]`.

## Wait in your checks

A check gets `timeout`, the milliseconds it may take. Try until it is met, as `toHaveRow` does above. When time is up, answer with the code `timeout` and say what you saw:

```out
✗ tests/orders.spec.ts:11 › fails

  TimeoutError: expect(sqlite).toHaveRow() failed

  no row matches select 1 from orders where id = 9
```

EveryTest waits for your answer until the time of the whole test is up, so keep to `timeout` yourself.

`not` is true when the test says `expect(sqlite).not`.

A test can give a check its own time: `toHaveRow('select 1', { timeout: 300 })`. Your `timeout` is then 300, and the object is also the last of your `args`. Do not take it for a value.

JSON has no `undefined`, so `toHaveRow({ name: user.name })` comes without `name` when the user has none, and would then be met by any row. Such a call has `"lost": [{ "action": "toHaveRow", "argument": 0, "field": "name", "value": "undefined" }]`. Refuse it with the code `invalid` if the field matters. In Rust, `usage.refuse_lost(action)?` does that for lookups and checks.

Tests that run at once share your program. The Python, Go and Ruby examples answer one request at a time, so a check that waits holds up the other tests. The JavaScript and Rust ones go on answering while they wait. To do the same in the others, answer each request in a thread of its own, and hold a lock while you print an answer.

One test can do that too: a check waits while the test goes on with other actions of the same session, as in `await Promise.all([expect(notes).toHaveFile('a.txt'), notes.write('a.txt', 'hello')])`.

When stdin ends, finish what you are still doing, such as removing what a session made, and end then. The last `close` can come right before the end, and nobody waits for its answer.

## Say what the time went on

Your answer can say why an action took as long as it did, so that people see what to make faster:

```json
{ "id": 7, "result": null, "phases": [{ "kind": "condition", "at": 0, "ms": 412 }] }
```

[The protocol](/docs/protocol/) lists the kinds. In Rust, `phases::spend(phases::REQUEST, work).await` does it for you.

## Options

List them in `hello`, each with `name` and `description`. EveryTest then refuses any other, and names the one that was meant.

Tests set options under the name of your plugin with `Options` behind it. They arrive when a session opens:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: { sqliteOptions: { file: 'shop.db' } },
});
```

Tests that run at once each open a session, all with the same options. If yours needs a port or a file for itself, choose a free one in `open`, or have the sessions share it.

A path in an option is best read from the project's folder, which `open` gets as `directory`.

## Show what there was to see

Add an action named `view`, and a failed test shows the state of what you test. List it in `hello`:

```json
{ "name": "view", "kind": "read", "description": "What there is to see" }
```

It is called when a test fails. Answer at once with a `title` and `lines`:

```json
{ "title": "shop.db", "lines": ["orders: 1 row", "carts: 0 rows"] }
```

They become the end of the report:

```out
  The sqlite then: shop.db
    orders: 1 row
    carts: 0 rows
```

## Find out what goes wrong

Print only answers to stdout. For everything else use stderr, and run without the background session to see it:

```sh
everytest check --no-session
```

`everytest plugin check sqlite` finds most of it without a test.

A plugin that crashes only says `it stopped` in the report. The reason is in what it printed to stderr.

You can also talk to your program without a test:

```sh
(echo '{"id":1,"method":"hello","params":{"protocol":1}}'; sleep 1) | everytest-sqlite
```
