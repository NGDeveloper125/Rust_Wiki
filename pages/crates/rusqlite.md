---
title: "rusqlite"
publisher: "Thom Chiovoloni (thomcc), gwenn"
version: "0.43.0"
no_std: "no"
author: "NGDeveloper125"
github: "NGDeveloper125"
date: "2026-11-29"
summary: "Ergonomic bindings to SQLite, running in your process with no server and no port. The most complete SQLite surface in Rust — user-defined functions, the backup API, hooks and virtual tables — and `bundled` compiles the engine into your binary."
domain: "Databases & storage"
categories: ["database"]
repository: "https://github.com/rusqlite/rusqlite"
docs: "https://docs.rs/rusqlite/0.43.0/rusqlite/"
---

## Overview

`rusqlite` is SQLite in your process. There is no server, no port and no
connection string — a `Connection` is either a file on disk or
`:memory:`, and queries are ordinary function calls rather than network round
trips. That makes it the obvious choice for application-local storage, desktop
and mobile apps, CLI tools that need an index, and any test that wants a real
SQL database without a container.

**Turn on `bundled`.** It is not a default feature, and without it the crate
links against whatever SQLite the host happens to provide — which on Windows is
usually nothing, and on Linux is a version you did not choose. With it,
`libsqlite3-sys` compiles SQLite from source into your binary and the result is
hermetic. This version bundles SQLite 3.54.1.

That choice has a consequence nobody expects. The bundled build is compiled with
`SQLITE_DEFAULT_FOREIGN_KEYS`, which `pragma compile_options` confirms, so
**foreign keys are enforced on a fresh connection** — the opposite of stock
SQLite, where `pragma foreign_keys` defaults to off. If you develop against
`bundled` and deploy against a system SQLite, constraint enforcement can quietly
change underneath you. Set the pragma explicitly and the question goes away.

Two API facts shape everything you write:

- **`Rows` is not an `Iterator`.** It is a fallible *streaming* iterator,
  because each row borrows from the statement that produced it, so the row is
  only valid until you ask for the next one. You either write
  `while let Some(row) = rows.next()?` or use `query_map`/`query_and_then`,
  which do return real iterators by mapping each row into an owned value first.
- **rusqlite is statically typed over a dynamically typed database.** SQLite
  will happily store a string in an integer column, but `row.get::<_, String>`
  on an integer column is an error — `Invalid column type Integer`. Widening
  inside a family works (an integer reads as `f64`), crossing families does
  not, and a `NULL` requires `Option<T>`.

It is synchronous, and `Connection` is `Send` but **not `Sync`** — one
connection belongs to one thread at a time, which the docs describe as
thread-safety enforced at compile time. For a server, use a pool such as
`r2d2_sqlite`, and switch the database to WAL so readers do not block the
writer.

The feature list is the longest in this section and it is where rusqlite earns
its place: `functions` and `window` let you call Rust from SQL, `backup` gives
you SQLite's online backup API, `hooks` exposes commit/rollback/update
callbacks, `vtab` lets you implement a table in Rust, `serialize` turns a
database into a byte array, plus `blob`, `trace`, `session`,
`load_extension`, `array`, `csvtab` and `series`. None are on by default; only
`cache` is.

Licensing is worth a glance: **MIT only**, not the `MIT OR Apache-2.0` most of
the ecosystem uses. MSRV is **1.89.0**.

Against the alternatives: [`sqlx`](sqlx.md) also speaks SQLite and adds async
plus compile-time-checked SQL, but exposes a generic subset of the engine.
[`diesel`](diesel.md) gives you the typed DSL over the same database. Neither
can define a SQL function in Rust, snapshot a live database, or hook a commit.
If SQLite itself is the point rather than portability, this is the crate.

## When to use it

### Use case: A real SQL database with nothing to install or run

Tests that need a database are usually the slowest and least reliable part of a
suite. An in-memory SQLite database is created in microseconds, is private to
the connection that opened it, and vanishes when dropped — so tests can run in
parallel without coordinating over state.

```
use rusqlite::{params, Connection, OptionalExtension, Result};

#[derive(Debug, PartialEq)]
struct Account {
    id: i64,
    email: String,
    nickname: Option<String>,
}

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;

    conn.execute_batch(
        "create table accounts (
            id integer primary key,
            email text not null unique,
            nickname text);",
    )?;

    conn.execute(
        "insert into accounts (email) values (?1)",
        params!["ada@example.org"],
    )?;
    assert_eq!(conn.last_insert_rowid(), 1);
    assert_eq!(conn.changes(), 1);

    let mut stmt = conn.prepare("select id, email, nickname from accounts order by id")?;
    let found: Vec<Account> = stmt
        .query_map([], |row| {
            Ok(Account {
                id: row.get("id")?,
                email: row.get("email")?,
                nickname: row.get("nickname")?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;

    assert_eq!(
        found,
        vec![Account { id: 1, email: "ada@example.org".into(), nickname: None }]
    );

    // A lookup that misses is an error by default; .optional() makes it None.
    let missing: Option<String> = conn
        .query_row("select email from accounts where id = 99", [], |r| r.get(0))
        .optional()?;
    assert_eq!(missing, None);
    Ok(())
}
```

**Why it fits:** `Connection::open_in_memory()` is the entire setup. Swap it for
`Connection::open("app.db")` and the same code is your application's real
storage — which is the other half of the appeal, because the thing you tested
against is the thing you ship.

### Use case: Calling Rust from inside a SQL query

Sometimes the logic you need does not exist in SQL: a domain-specific
comparison, a parser, a hash, a unit conversion. With the `functions` feature
you register a Rust closure as a SQL function and the query planner treats it
like any built-in.

```
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;

    // Marking it DETERMINISTIC lets SQLite cache and reorder calls, and is
    // required for use in an index or a generated column.
    conn.create_scalar_function(
        "shout",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let s: String = ctx.get(0)?;
            Ok(s.to_uppercase())
        },
    )?;

    let out: String = conn.query_row("select shout('hello')", [], |r| r.get(0))?;
    assert_eq!(out, "HELLO");

    // It works anywhere a built-in would, including a WHERE clause, so the
    // filtering happens in the database rather than in Rust.
    conn.execute_batch("create table t (name text); insert into t values ('ada'),('bob')")?;
    let hits: Vec<String> = conn
        .prepare("select name from t where shout(name) like 'A%'")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(hits, vec!["ada".to_string()]);
    Ok(())
}
```

**Why it fits:** the alternative is pulling every candidate row into Rust and
filtering there, which defeats indexes and moves data you do not need. This
keeps the decision inside the query. `create_aggregate_function` and
`create_window_function` (the latter behind `window`) extend the same idea to
`GROUP BY` and window frames.

### Use case: Snapshotting a database that is in use

Copying a SQLite file while something is writing to it produces a corrupt copy.
SQLite's online backup API exists for this: it copies pages while respecting
locks, so the result is consistent.

```
use rusqlite::backup::Progress;
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("create table t (x integer); insert into t values (1),(2)")?;

    let path = std::env::temp_dir().join("rusqlite_page_demo.sqlite");
    let _ = std::fs::remove_file(&path);

    // The third argument is an optional progress callback; the turbofish is
    // needed to tell the compiler which Fn type you are not passing.
    conn.backup(rusqlite::MAIN_DB, &path, None::<fn(Progress)>)?;
    assert!(path.exists());

    // The copy is a complete, openable database.
    let restored = Connection::open(&path)?;
    let n: i64 = restored.query_row("select count(*) from t", [], |r| r.get(0))?;
    assert_eq!(n, 2);

    let _ = std::fs::remove_file(&path);
    Ok(())
}
```

**Why it fits:** this also happens to be the standard way to persist an
in-memory database, and to load a file into memory for fast read-only work —
`backup` runs in either direction, and `restore` is its mirror. Neither
[`sqlx`](sqlx.md) nor [`diesel`](diesel.md) exposes it.

## API map

Examples use `open_in_memory()`, so they run with nothing installed.

### Opening and closing

#### `open`, `open_in_memory` and `open_with_flags`

```
use rusqlite::{Connection, OpenFlags, Result};

fn main() -> Result<()> {
    // Private, empty, gone when dropped.
    let mem = Connection::open_in_memory()?;
    assert!(mem.is_autocommit());

    // A path creates the file if it is missing.
    let path = std::env::temp_dir().join("rusqlite_open_demo.sqlite");
    let _ = std::fs::remove_file(&path);
    let file = Connection::open(&path)?;
    file.execute_batch("create table t (x integer)")?;
    drop(file);
    assert!(path.exists());

    // Flags give you read-only, or refusal to create.
    let ro = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    assert!(ro.execute_batch("create table u (x integer)").is_err());

    // close() hands the connection back if it could not be closed.
    drop(ro);
    let _ = std::fs::remove_file(&path);
    Ok(())
}
```

**When to use it:** `open_in_memory` for tests and scratch work, `open` for
real storage, and `open_with_flags` with `SQLITE_OPEN_READ_ONLY` when a process
has no business writing — it is a cheap guarantee that a reporting tool cannot
corrupt your data. Note `close(self) -> Result<(), (Connection, Error)>` returns
the connection on failure, so you can retry; dropping instead ignores any error.

#### Bundled SQLite, and the feature surface

What you enable determines which of the engine you can reach.

```
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    // Cargo.toml -- `bundled` is NOT a default feature and you want it:
    let deps = r#"
        [dependencies]
        rusqlite = { version = "0.43.0", features = ["bundled"] }
    "#;
    assert!(deps.contains("bundled"));

    // The bundled engine reports its own version.
    assert!(rusqlite::version().starts_with("3."));
    assert!(rusqlite::version_number() > 3_040_000);

    // And it is built with foreign keys ON, unlike stock SQLite.
    let conn = Connection::open_in_memory()?;
    let fk: i64 = conn.query_row("pragma foreign_keys", [], |r| r.get(0))?;
    assert_eq!(fk, 1);

    let opts: Vec<String> = conn
        .prepare("select * from pragma_compile_options()")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<_>>>()?;
    assert!(opts.iter().any(|o| o == "DEFAULT_FOREIGN_KEYS"));
    assert!(opts.iter().any(|o| o.starts_with("THREADSAFE")));
    Ok(())
}
```

**When to use it:** `bundled` always, unless you have a specific reason to use
the system library. Then add only what you need — `functions`, `backup`,
`blob`, `hooks`, `vtab`, `serialize`, `window`, `trace`, `session`,
`load_extension` — since each gates real API. And because the bundled build
turns foreign keys on, write `conn.pragma_update(None, "foreign_keys", true)?`
at startup so your behaviour does not depend on which SQLite you linked.

### Running statements

#### `execute` and `execute_batch`

```
use rusqlite::{params, Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;

    // execute_batch: several statements, no parameters. Schema setup.
    conn.execute_batch(
        "create table t (id integer primary key, name text not null);
         create index t_name on t (name);",
    )?;

    // execute: one statement with parameters, returning rows changed.
    let n = conn.execute("insert into t (name) values (?1), (?2)", params!["a", "b"])?;
    assert_eq!(n, 2);
    assert_eq!(conn.changes(), 2);
    assert_eq!(conn.last_insert_rowid(), 2);

    // execute refuses a statement that returns rows, and says so clearly.
    let err = conn.prepare("select 1")?.execute([]).unwrap_err();
    assert_eq!(err.to_string(), "Execute returned results - did you mean to call query?");
    Ok(())
}
```

**When to use it:** `execute_batch` for migrations and DDL, `execute` for a
single write. Remember `changes()` and `last_insert_rowid()` are properties of
the *connection*, not of the statement, so read them immediately — anything else
on that connection overwrites them.

#### `query_row` and `query_one`

Two single-row helpers that differ in how they treat a second row, which is the
kind of distinction that matters at 3am.

```
use rusqlite::{Connection, Error, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("create table t (x integer); insert into t values (1),(2)")?;

    // query_row takes the first row and silently ignores the rest.
    let first: i64 = conn.query_row("select x from t order by x", [], |r| r.get(0))?;
    assert_eq!(first, 1);

    // query_one insists there is exactly one.
    let err = conn
        .query_one("select x from t order by x", [], |r| r.get::<_, i64>(0))
        .unwrap_err();
    assert!(matches!(err, Error::QueryReturnedMoreThanOneRow));
    assert_eq!(err.to_string(), "Query returned more than one row");

    // Both error when there are none.
    let none = conn.query_row("select x from t where x = 99", [], |r| r.get::<_, i64>(0));
    assert!(matches!(none, Err(Error::QueryReturnedNoRows)));
    assert_eq!(none.unwrap_err().to_string(), "Query returned no rows");
    Ok(())
}
```

**When to use it:** `query_one` when the query is supposed to identify a single
row — a lookup by primary key, an aggregate — because it turns a broken `WHERE`
clause into an error instead of an arbitrary answer. `query_row` when you have
deliberately written `limit 1` or an `order by` that makes "the first" the point.

#### `prepare` and `prepare_cached`

Compiling SQL costs something; doing it once costs less.

```
use rusqlite::{params, Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("create table t (x integer)")?;

    // Prepare once, execute many.
    let mut stmt = conn.prepare("insert into t values (?1)")?;
    for i in 0..5i64 {
        stmt.execute(params![i])?;
    }

    // prepare_cached keys the compiled statement by its SQL, so a helper
    // function can "prepare" on every call without recompiling.
    for _ in 0..3 {
        let mut cached = conn.prepare_cached("select count(*) from t")?;
        let n: i64 = cached.query_row([], |r| r.get(0))?;
        assert_eq!(n, 5);
    }

    // A statement knows its own shape.
    let s = conn.prepare("select x, x * 2 as doubled from t")?;
    assert_eq!(s.column_names().collect::<Vec<_>>(), vec!["x", "doubled"]);
    assert_eq!(s.column_count(), 2);
    let p = conn.prepare("select ?1, ?2")?;
    assert_eq!(p.parameter_count(), 2);
    Ok(())
}
```

**When to use it:** `prepare` when you can hold the statement across a loop,
`prepare_cached` when you cannot — a request handler, or a function called from
several places. The cache lives on the connection and is on by default via the
`cache` feature, so `prepare_cached` is close to free.

### Reading results

#### `query_map` and `query_and_then`

The two ways to get a real `Iterator`, which is almost always what you want.

```
use rusqlite::{Connection, Result};

#[derive(Debug, PartialEq)]
struct Item { id: i64, name: String }

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "create table items (id integer primary key, name text not null);
         insert into items (name) values ('a'),('b');",
    )?;

    let mut stmt = conn.prepare("select id, name from items order by id")?;

    // query_map: each row becomes an owned value, so the result is an
    // Iterator<Item = Result<T>>.
    let items: Vec<Item> = stmt
        .query_map([], |row| Ok(Item { id: row.get(0)?, name: row.get(1)? }))?
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(items[0], Item { id: 1, name: "a".into() });
    assert_eq!(items.len(), 2);

    // query_and_then lets the closure fail with your own error type.
    let names: std::result::Result<Vec<String>, MyError> = stmt
        .query_and_then([], |row| {
            let n: String = row.get("name")?;
            if n.is_empty() { Err(MyError::Empty) } else { Ok(n) }
        })?
        .collect();
    assert_eq!(names.unwrap(), vec!["a".to_string(), "b".to_string()]);
    Ok(())
}

#[derive(Debug)]
enum MyError { Empty, Db(rusqlite::Error) }

impl From<rusqlite::Error> for MyError {
    fn from(e: rusqlite::Error) -> Self { MyError::Db(e) }
}
```

**When to use it:** `query_map` by default — `collect::<Result<Vec<_>>>()` is
the idiom and it turns the first failure into one error. `query_and_then` when
the mapping itself can fail for reasons of your own, so you do not have to
smuggle a domain error through `rusqlite::Error`.

#### `Rows`, and why it is not an `Iterator`

The streaming form, for when you do not want to materialise every row.

```
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("create table t (x integer); insert into t values (1),(2),(3)")?;

    let mut stmt = conn.prepare("select x from t order by x")?;
    let mut rows = stmt.query([])?;

    // Not `for row in rows` -- each Row borrows from `rows`, so it is only
    // valid until the next call. Hence a while-let over a fallible next().
    let mut total = 0i64;
    while let Some(row) = rows.next()? {
        total += row.get::<_, i64>(0)?;
    }
    assert_eq!(total, 6);
    Ok(())
}
```

**When to use it:** when the result set is large enough that holding it is the
problem, or when you want to stop early without collecting. For everything else
`query_map` is less ceremony. The reason for the design is worth knowing because
it explains the error you get if you try to iterate: the row's lifetime is tied
to the statement, which `Iterator` cannot express.

#### `Row::get`, and the type rules

SQLite stores whatever you give it; rusqlite will not pretend that is fine.

```
use rusqlite::{Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;

    // Widening inside a family works: an INTEGER reads as i32, i64 or f64.
    assert_eq!(conn.query_row("select 42", [], |r| r.get::<_, i64>(0))?, 42);
    assert_eq!(conn.query_row("select 42", [], |r| r.get::<_, i32>(0))?, 42);
    assert_eq!(conn.query_row("select 42", [], |r| r.get::<_, f64>(0))?, 42.0);
    assert!(conn.query_row("select 1", [], |r| r.get::<_, bool>(0))?);
    assert_eq!(conn.query_row("select x'00ff'", [], |r| r.get::<_, Vec<u8>>(0))?, vec![0u8, 255]);

    // Crossing families does not. No stringifying, no parsing.
    let e = conn.query_row("select 42", [], |r| r.get::<_, String>(0)).unwrap_err();
    assert_eq!(e.to_string(), "Invalid column type Integer at index: 0, name: 42");
    assert!(conn.query_row("select 'x'", [], |r| r.get::<_, i64>(0)).is_err());
    assert!(conn.query_row("select 1.5", [], |r| r.get::<_, i64>(0)).is_err());

    // NULL needs Option, and is an error without it.
    assert_eq!(conn.query_row("select null", [], |r| r.get::<_, Option<i64>>(0))?, None);
    assert!(conn.query_row("select null", [], |r| r.get::<_, i64>(0)).is_err());

    // Columns can be addressed by name as well as index.
    conn.execute_batch("create table t (a integer, b text); insert into t values (1,'x')")?;
    let (a, b): (i64, String) =
        conn.query_row("select a, b from t", [], |r| Ok((r.get("a")?, r.get("b")?)))?;
    assert_eq!((a, b), (1, "x".to_string()));
    Ok(())
}
```

**When to use it:** get by name in anything with more than two columns, so
reordering the `select` cannot silently re-map your fields. Make every nullable
column an `Option<T>` — SQLite's type affinity means a column can hold a `NULL`
even where you did not expect one, and the error message points at the column
but not at the fix.

### Parameters

#### `params!`, `named_params!` and the empty cases

```
use rusqlite::{named_params, params, params_from_iter, Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("create table t (a integer, b text)")?;

    // Positional, mixed types: params!
    conn.execute("insert into t values (?1, ?2)", params![1i64, "one"])?;

    // Same types: a plain array works too.
    conn.execute("insert into t values (?1, ?2)", params![2i64, "two"])?;

    // Named, which survives reordering and reads better with many parameters.
    conn.execute(
        "insert into t values (:a, :b)",
        named_params! { ":a": 3i64, ":b": "three" },
    )?;

    // No parameters: [] or ().
    let n: i64 = conn.query_row("select count(*) from t", [], |r| r.get(0))?;
    assert_eq!(n, 3);
    assert_eq!(conn.execute("delete from t where a = 3", ())?, 1);

    // A runtime-length list needs params_from_iter, since params! is fixed.
    let wanted = vec![1i64, 2];
    let placeholders = vec!["?"; wanted.len()].join(",");
    let sql = format!("select count(*) from t where a in ({placeholders})");
    let hit: i64 = conn.query_row(&sql, params_from_iter(wanted), |r| r.get(0))?;
    assert_eq!(hit, 2);
    Ok(())
}
```

**When to use it:** `named_params!` once a statement has more than about three
parameters — a transposed pair of positional arguments of the same type is a
bug nothing will catch. `params_from_iter` for an `IN` clause of unknown length,
which is the one case where you must build the placeholder list yourself; note
the values still go through binding, so the input is never concatenated into
SQL.

#### `Statement::insert` and `exists`

Two shortcuts that remove a line of ceremony each.

```
use rusqlite::{params, Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("create table t (id integer primary key, name text)")?;

    // insert returns the new rowid, and errors unless exactly one row went in.
    let mut ins = conn.prepare("insert into t (name) values (?1)")?;
    assert_eq!(ins.insert(params!["a"])?, 1);
    assert_eq!(ins.insert(params!["b"])?, 2);

    // exists answers the question without you reading a row.
    let mut ex = conn.prepare("select 1 from t where name = ?1")?;
    assert!(ex.exists(params!["a"])?);
    assert!(!ex.exists(params!["zz"])?);
    Ok(())
}
```

**When to use it:** `insert` whenever you need the generated key, in place of
`execute` followed by `last_insert_rowid()` — it is one call and it verifies the
row count. `exists` for a membership check, which avoids both the `Option`
dance and fetching data you are going to throw away.

### Transactions

#### `transaction` and `savepoint`

Both roll back when dropped; committing is explicit.

```
use rusqlite::{Connection, Result, TransactionBehavior};

fn main() -> Result<()> {
    let mut conn = Connection::open_in_memory()?;
    conn.execute_batch("create table t (x integer)")?;

    // Dropped without commit: nothing happened.
    {
        let tx = conn.transaction()?;
        tx.execute("insert into t values (1)", [])?;
    }
    let n: i64 = conn.query_row("select count(*) from t", [], |r| r.get(0))?;
    assert_eq!(n, 0);

    // Committed: it sticks.
    {
        let tx = conn.transaction()?;
        tx.execute("insert into t values (2)", [])?;
        tx.commit()?;
    }
    let n: i64 = conn.query_row("select count(*) from t", [], |r| r.get(0))?;
    assert_eq!(n, 1);

    // Savepoints nest inside, so part of the work can be abandoned.
    {
        let mut tx = conn.transaction()?;
        tx.execute("insert into t values (3)", [])?;
        {
            let sp = tx.savepoint()?;
            sp.execute("insert into t values (4)", [])?;
            // dropped: 4 is gone, 3 is not
        }
        tx.commit()?;
    }
    let rows: Vec<i64> = conn
        .prepare("select x from t order by x")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(rows, vec![2, 3]);

    // IMMEDIATE takes the write lock up front, which avoids a mid-transaction
    // SQLITE_BUSY when two writers race.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.commit()?;
    Ok(())
}
```

**When to use it:** wrap every multi-statement write. `transaction()` is
`DEFERRED`, which takes the write lock lazily and so can fail partway through if
another writer got there first; `TransactionBehavior::Immediate` takes it at
`BEGIN` and is the better default for a writer that you know will write. Note
`transaction()` needs `&mut`, which is the same borrow that stops you sharing a
`Connection` between threads.

### Errors

#### `Error`, and `SqliteFailure` for constraint detail

```
use rusqlite::{Connection, Error, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "create table t (name text primary key);
         insert into t values ('taken');",
    )?;

    let err = conn.execute("insert into t values ('taken')", []).unwrap_err();

    // The message is SQLite's own and names the column.
    assert_eq!(err.to_string(), "UNIQUE constraint failed: t.name");

    // The detail is in SqliteFailure: a primary code and an extended one.
    match &err {
        Error::SqliteFailure(e, msg) => {
            assert_eq!(e.code, rusqlite::ErrorCode::ConstraintViolation);
            assert_eq!(e.extended_code, 1555); // SQLITE_CONSTRAINT_PRIMARYKEY
            assert_eq!(msg.as_deref(), Some("UNIQUE constraint failed: t.name"));
        }
        other => panic!("expected SqliteFailure, got {other:?}"),
    }
    Ok(())
}
```

**When to use it:** match `ErrorCode` for the broad decision — `ConstraintViolation`,
`DatabaseBusy`, `DatabaseLocked` — and reach for `extended_code` only when you
must tell a unique violation from a foreign-key one, since the extended codes
are SQLite's numeric constants (1555 for a primary key, 2067 for a unique
index, 787 for a foreign key). `QueryReturnedNoRows` and
`QueryReturnedMoreThanOneRow` are rusqlite's own variants and have nothing to do
with the database.

### Operational bits

#### `pragma_update`, `busy_timeout` and WAL

The settings that decide how SQLite behaves under concurrency.

```
use rusqlite::{Connection, Result};
use std::time::Duration;

fn main() -> Result<()> {
    let path = std::env::temp_dir().join("rusqlite_ops_demo.sqlite");
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path)?;

    // WAL lets readers and a writer proceed at once. It is persistent -- set
    // once and the file stays in WAL mode.
    let mode: String = conn.query_row("pragma journal_mode = wal", [], |r| r.get(0))?;
    assert_eq!(mode, "wal");

    // How long to wait on a locked database before SQLITE_BUSY. New
    // connections already default to 5000ms.
    conn.busy_timeout(Duration::from_secs(10))?;

    // pragma_update is the typed way to set one.
    conn.pragma_update(None, "foreign_keys", true)?;
    let fk: i64 = conn.query_row("pragma foreign_keys", [], |r| r.get(0))?;
    assert_eq!(fk, 1);

    conn.pragma_update(None, "synchronous", "NORMAL")?;

    drop(conn);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
    Ok(())
}
```

**When to use it:** set `journal_mode = wal` on any database with concurrent
readers — it is the single biggest change you can make to SQLite's concurrency
story, and in WAL mode `synchronous = NORMAL` is the usual safe pairing. Set
`foreign_keys` explicitly rather than relying on the build, for the reason given
in the Overview. Note WAL mode creates `-wal` and `-shm` files beside your
database, which matters if something else is copying the directory.
