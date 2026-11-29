---
title: "sqlx"
version: "0.9.1"
publisher: "Austin Bonander (abonander), Ryan Leckey (mehcode)"
no_std: "no"
author: "NGDeveloper125"
github: "NGDeveloper125"
date: "2026-11-29"
summary: "Async SQL for Postgres, MySQL and SQLite with one API. You write the SQL; the `query!` macros check it against a real database at compile time, so a typo in a column name is a build error rather than a 3am page."
domain: "Databases & storage"
categories: ["database", "asynchronous"]
repository: "https://github.com/launchbadge/sqlx"
docs: "https://docs.rs/sqlx/0.9.1/sqlx/"
---

## Overview

`sqlx` is an async SQL toolkit, and the word it insists on is *toolkit* rather
than ORM. There is no entity model and no query DSL: you write SQL strings, bind
parameters to them, and map rows into your own types. What you get in exchange
is the feature nothing else in Rust has — **the `query!` macros connect to a
real database while your crate compiles, ask it what the query returns, and fail
the build if the SQL is wrong.** A misspelled column is a compiler error with a
span pointing at the macro.

One API covers Postgres, MySQL and SQLite, and SQLite is compiled in and
statically linked, so `sqlite::memory:` gives you a working database with no
service running anywhere. That makes it the rare database crate whose test suite
needs no `docker compose`.

**Read the dependency line carefully, because the obvious one does not work.**
The five default features are `any`, `derive`, `json`, `macros` and `migrate` —
no async runtime, no driver, no TLS. So `sqlx = "0.9"` compiles cleanly, and
then panics the first time you touch the pool. A working line names a runtime
and at least one driver:

```
fn main() {
    // What `sqlx = "0.9"` gets you, at the first call that touches a pool:
    //
    //   thread 'main' panicked at sqlx-core-0.9.1/src/pool/inner.rs:57:24:
    //   one of the `runtime` features of SQLx must be enabled
    //
    // What to write instead:
    let cargo_toml = r#"
        [dependencies]
        sqlx = { version = "0.9.1", features = [
            "runtime-tokio",    # or runtime-async-std, runtime-smol
            "tls-rustls",       # tls-native-tls wins if you enable both
            "postgres",         # and/or "mysql", "sqlite"
        ] }
    "#;
    assert!(cargo_toml.contains("runtime-tokio"));
}
```

The compile-time checking has a price, and it is worth understanding before you
commit. `query!` needs a reachable database at *build* time, named by
`DATABASE_URL`; without one the build stops with *"set `DATABASE_URL` to use
query macros online, or run `cargo sqlx prepare` to update the query cache"*.

`cargo sqlx prepare` writes a query cache you commit to the repository, which is
how CI and fresh clones build without a server — but it is a file that must be
regenerated whenever a query or the schema changes, and a stale cache is a new
category of confusing failure. The runtime `query()` family has none of this and
checks nothing; most projects use both, macros where correctness matters and
runtime functions where the SQL is assembled on the fly.

Two more things that will shape your decision:

- **MSRV is 1.94.0**, the most aggressive of any crate in this section — compare
  [`diesel`](diesel.md) at 1.88 and [`rusqlite`](rusqlite.md) at 1.89. Check
  your toolchain policy first.
- **0.9.0 changed every `query*()` function to take `impl SqlSafeStr`**, so a
  `String` no longer compiles where a `&'static str` does. That is a deliberate
  audit point, covered below, and it is the migration most 0.8 code will trip
  over.

How it compares: [`diesel`](diesel.md) checks queries against a schema you
declare in Rust, so it needs no database at build time and catches more at the
type level, at the cost of expressing SQL through a DSL. `sea-orm` is an entity
ORM built on top of sqlx. [`tokio-postgres`](tokio-postgres.md) is Postgres-only
and checks nothing, but it is the thinner, lower-level driver. Choose `sqlx` when
you want to write real SQL and still have it verified.

## When to use it

### Use case: SQL that is checked before you ship it

The failure this prevents is specific: a query references a column that was
renamed in a migration, nothing complains, and it breaks only when that code
path runs in production. `query!` moves that to compile time, and types the
result from the real schema while it is there.

```
// no-compile
// This fence genuinely cannot compile here: `query!` connects to the database
// named by DATABASE_URL while the crate is being built. That is the feature.
#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap()).await?;

    // Against a table of (id bigserial, email text not null, tags text[] not null):
    let rec = sqlx::query!(
        "select id, email, tags from accounts where email = $1",
        "ada@example.org"
    )
    .fetch_one(&pool)
    .await?;

    // No turbofish, no FromRow, no annotations -- the macro read the column
    // types out of the database and gave the record exactly those types.
    let id: i64 = rec.id;
    let email: String = rec.email;
    let tags: Vec<String> = rec.tags;
    println!("{id} {email} {tags:?}");
    Ok(())
}
```

Misspell a column and the build stops, with the error attributed to the macro:

```
// no-compile
#[tokio::main]
async fn main() {
    // error: error returned from database: column "emial" does not exist
    //  --> src/main.rs:6:15
    let _ = sqlx::query!("select id, emial from accounts");
}
```

**Why it fits:** this is the whole argument for the crate. The query is ordinary
SQL — any `psql` session or DBA can read it — and it still cannot drift away
from the schema without someone noticing at build time. Nothing else in the Rust
ecosystem verifies hand-written SQL against a live database.

### Use case: Tests that hit a real database with nothing installed

Integration tests that need a database are usually slow, stateful and awkward in
CI. The `sqlite` feature links SQLite into your binary, so an in-memory database
is a function call, starts empty every time, and disappears on drop.

```
use sqlx::{Row, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    // No server, no port, no container. Fresh and empty.
    let pool = SqlitePool::connect("sqlite::memory:").await?;

    sqlx::query("create table accounts (id integer primary key, email text not null unique)")
        .execute(&pool)
        .await?;

    let res = sqlx::query("insert into accounts (email) values (?)")
        .bind("ada@example.org")
        .execute(&pool)
        .await?;
    assert_eq!(res.rows_affected(), 1);

    let count: i64 = sqlx::query_scalar("select count(*) from accounts")
        .fetch_one(&pool)
        .await?;
    assert_eq!(count, 1);

    let row = sqlx::query("select email from accounts where id = ?")
        .bind(1i64)
        .fetch_one(&pool)
        .await?;
    assert_eq!(row.get::<String, _>("email"), "ada@example.org");
    Ok(())
}
```

Note that the *dialect* is still SQLite: placeholders are `?` rather than `$1`,
and the SQL you are exercising is not quite the SQL that will run against
Postgres in production. It is an excellent way to test your Rust and a poor way
to test your Postgres.

**Why it fits:** tests stay hermetic and parallel-safe, because each one can own
a database that no other test can see. `#[sqlx::test]` builds on this by setting
up and tearing down a database per test, which is the reason the `macros`
feature is on by default.

### Use case: Telling a constraint violation apart from a real failure

"Insert and tolerate a duplicate" needs you to distinguish a unique-key
collision from a connection failure or a syntax error. sqlx exposes the driver's
own error with predicates over it rather than making you match on message text.

```
use sqlx::{Executor, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute("create table accounts (id integer primary key, email text not null unique)")
        .await?;

    sqlx::query("insert into accounts (email) values (?)")
        .bind("ada@example.org")
        .execute(&pool)
        .await?;

    let err = sqlx::query("insert into accounts (email) values (?)")
        .bind("ada@example.org")
        .execute(&pool)
        .await
        .unwrap_err();

    let db = err.as_database_error().expect("a database error, not an I/O one");
    assert!(db.is_unique_violation());      // <- the portable question
    assert!(!db.is_foreign_key_violation());
    assert!(!db.is_check_violation());
    assert_eq!(db.message(), "UNIQUE constraint failed: accounts.email");
    assert_eq!(db.code().as_deref(), Some("2067"));

    // The predicates are portable; the identifying details are not. SQLite
    // leaves these empty where Postgres fills them in with the constraint
    // name (there, code "23505" and constraint "accounts_email_key").
    assert_eq!(db.constraint(), None);
    assert_eq!(db.table(), None);
    Ok(())
}
```

**Why it fits:** `is_unique_violation()` means the same thing on all three
backends, so the retry-or-report decision is written once. Reach past it to
`code()` and `constraint()` only when you need to know *which* constraint, and
expect that answer to be backend-specific.

## API map

Everything here is async and needs a runtime feature enabled.

### Connecting

#### `Pool` and the driver aliases

A `Pool` is the normal handle. It is cheap to clone, shares one set of
connections, and implements `Executor`, so it can be passed anywhere a query
wants a connection.

```
use sqlx::SqlitePool;

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;

    // Cloning shares the pool rather than creating a second one.
    let handle = pool.clone();
    let one: i64 = sqlx::query_scalar("select 1").fetch_one(&handle).await?;
    assert_eq!(one, 1);

    // Ten connections unless you say otherwise.
    assert_eq!(pool.options().get_max_connections(), 10);
    assert!(pool.size() >= 1);

    // PgPool, MySqlPool, SqlitePool and AnyPool are all aliases of Pool<DB>.
    let _ = sqlx::PgPool::connect_lazy("postgres://localhost/nope").is_ok();
    Ok(())
}
```

**When to use it:** always, in anything long-lived. Build it once at startup,
clone it into handlers, and never construct one per request. `connect_lazy`
returns immediately without touching the network, which is what you want when
the database may not be up yet at process start.

#### `PoolOptions`

Sizing and timeouts, including the one that catches people out — a pool that
hands back a connection the database has already closed.

```
use sqlx::sqlite::SqlitePoolOptions;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .min_connections(1)
        .acquire_timeout(Duration::from_secs(3))
        .idle_timeout(Duration::from_secs(600))
        .max_lifetime(Duration::from_secs(1800))
        .test_before_acquire(true)
        .connect("sqlite::memory:")
        .await?;

    assert_eq!(pool.options().get_max_connections(), 5);
    let one: i64 = sqlx::query_scalar("select 1").fetch_one(&pool).await?;
    assert_eq!(one, 1);
    Ok(())
}
```

**When to use it:** set `max_connections` deliberately — the default of 10 per
process is wrong in both directions depending on your deployment, and a database
with a 100-connection limit behind twenty replicas is a bad afternoon. Set
`max_lifetime` when a proxy or load balancer sits in front of the database, so
connections are recycled rather than discovered dead.

#### `Connection::connect`

A single connection, for a migration runner, a CLI, or a test that wants no
pooling in the way.

```
use sqlx::{Connection, SqliteConnection};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let mut conn = SqliteConnection::connect("sqlite::memory:").await?;

    // A &mut Connection is an Executor, so queries take `&mut conn`.
    let two: i64 = sqlx::query_scalar("select 2").fetch_one(&mut conn).await?;
    assert_eq!(two, 2);

    conn.close().await?;
    Ok(())
}
```

**When to use it:** short-lived single-threaded work. Note the signature
difference that trips people up: a pool is passed as `&pool`, a connection as
`&mut conn`, and a transaction as `&mut *tx`.

### Running a query

#### `query`, `query_as` and `query_scalar`

The runtime family. No compile-time checking, no database needed to build — you
say what the result looks like.

```
use sqlx::{FromRow, SqlitePool};

#[derive(Debug, FromRow, PartialEq)]
struct Account {
    id: i64,
    email: String,
}

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    sqlx::query("create table accounts (id integer primary key, email text not null)")
        .execute(&pool).await?;
    sqlx::query("insert into accounts (email) values (?), (?)")
        .bind("ada@example.org")
        .bind("bob@example.org")
        .execute(&pool).await?;

    // query -> rows you read by name or index
    let row: (i64, String) = sqlx::query_as("select id, email from accounts where id = ?")
        .bind(1i64)
        .fetch_one(&pool).await?;
    assert_eq!(row, (1, "ada@example.org".to_string()));

    // query_as -> your own type, via FromRow
    let accounts: Vec<Account> = sqlx::query_as("select id, email from accounts order by id")
        .fetch_all(&pool).await?;
    assert_eq!(accounts.len(), 2);
    assert_eq!(accounts[0].email, "ada@example.org");

    // query_scalar -> the first column of the first row
    let n: i64 = sqlx::query_scalar("select count(*) from accounts").fetch_one(&pool).await?;
    assert_eq!(n, 2);
    Ok(())
}
```

**When to use it:** whenever the SQL is not a fixed literal, or when you do not
want a database in the build. `query_scalar` for counts and single values,
`query_as` for a row into a struct, and plain `query` when you want to inspect
the row yourself.

#### `bind`, and the placeholder syntax that is not portable

Parameters are always sent separately from the SQL, so values cannot change the
statement's meaning. The placeholder spelling, however, is the backend's.

```
use sqlx::SqlitePool;

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    sqlx::query("create table t (name text)").execute(&pool).await?;

    // SQLite and MySQL: ?   Postgres: $1, $2, ... (numbered, reusable)
    let hostile = "x'); drop table t; --";
    sqlx::query("insert into t (name) values (?)").bind(hostile).execute(&pool).await?;

    // The table is still here and the value was stored verbatim.
    let stored: String = sqlx::query_scalar("select name from t").fetch_one(&pool).await?;
    assert_eq!(stored, hostile);

    // Using the wrong placeholder is a runtime error from the server, not a
    // compile error: on Postgres a `?` gives "syntax error at end of input".
    assert!(sqlx::query("select ?").bind(1i64).fetch_one(&pool).await.is_ok());
    Ok(())
}
```

**When to use it:** for every value, without exception. The portability trap is
real — a query written with `?` moves to Postgres as a runtime failure, which is
one of the better arguments for the `query!` macros, since they would have
caught it at build time.

#### `SqlSafeStr` and `AssertSqlSafe`

Since 0.9.0 the query functions take `impl SqlSafeStr`, which `&'static str`
implements and `String` does not. A query string assembled at runtime has to be
wrapped, and that wrapping is the point.

```
use sqlx::{Executor, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute("create table t (x integer)").await?;
    pool.execute("insert into t values (7)").await?;

    // A literal needs nothing.
    let a: i64 = sqlx::query_scalar("select x from t").fetch_one(&pool).await?;
    assert_eq!(a, 7);

    // A String does not compile on its own; wrapping it is an explicit
    // "I have audited this for injection".
    let column = "x";
    let built = format!("select {column} from t");
    let b: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(built)).fetch_one(&pool).await?;
    assert_eq!(b, 7);
    Ok(())
}
```

Passing the `String` directly is rejected, with a diagnostic written for the
occasion:

```
// no-compile
fn main() {
    let dynamic = String::from("select 1");

    // error[E0277]: dynamic SQL strings should be audited for possible injections
    //   = help: the trait `SqlSafeStr` is not implemented for `std::string::String`
    //           To bypass this error, manually audit for potential injection
    //           vulnerabilities and wrap with `AssertSqlSafe()`.
    let _ = sqlx::query::<sqlx::Sqlite>(dynamic);
}
```

**When to use it:** `AssertSqlSafe` only after you have checked that every piece
of the string came from your code rather than from a request. If any part is
user-controlled, you want `QueryBuilder` and `push_bind` instead — see below.
This is the single change most likely to break a 0.8 upgrade.

#### `fetch_one`, `fetch_optional`, `fetch_all`, `execute` and `fetch`

Five terminal methods, and the difference between the first two is an error you
will otherwise meet in production.

```
use sqlx::{Executor, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute("create table t (x integer)").await?;

    // execute: you want the row count, not the rows.
    let res = sqlx::query("insert into t values (1), (2)").execute(&pool).await?;
    assert_eq!(res.rows_affected(), 2);
    assert_eq!(res.last_insert_rowid(), 2); // <- SQLite-specific accessor

    // fetch_optional: "it might not be there" is not an error.
    let missing: Option<(i64,)> = sqlx::query_as("select x from t where x = 99")
        .fetch_optional(&pool).await?;
    assert_eq!(missing, None);

    // fetch_one: "not there" IS an error.
    let err = sqlx::query_as::<_, (i64,)>("select x from t where x = 99")
        .fetch_one(&pool).await.unwrap_err();
    assert!(matches!(err, sqlx::Error::RowNotFound));
    assert_eq!(
        err.to_string(),
        "no rows returned by a query that expected to return at least one row"
    );

    // fetch_all: everything, in memory.
    let all: Vec<(i64,)> = sqlx::query_as("select x from t order by x").fetch_all(&pool).await?;
    assert_eq!(all, vec![(1,), (2,)]);
    Ok(())
}
```

**When to use it:** `fetch_optional` for a lookup by key that may miss, which is
most lookups; `fetch_one` only when absence really is a bug. `fetch` returns a
`Stream` and is the one to use for a large result set, since `fetch_all` holds
every row at once.

#### `raw_sql` versus `query` for several statements

`query` prepares a statement; `raw_sql` sends text. Whether that distinction
matters depends on the backend, which makes it a portability trap.

```
use sqlx::SqlitePool;

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;

    // raw_sql takes several statements separated by semicolons, everywhere.
    sqlx::raw_sql("create table a (x integer); create table b (y integer);")
        .execute(&pool).await?;
    let tables: Vec<String> = sqlx::query_scalar(
        "select name from sqlite_master where type='table' order by name",
    ).fetch_all(&pool).await?;
    assert_eq!(tables, vec!["a".to_string(), "b".to_string()]);

    // query() with two statements SUCCEEDS on SQLite...
    assert!(sqlx::query("create table c (x integer); create table d (y integer);")
        .execute(&pool).await.is_ok());

    // ...and FAILS on Postgres with "cannot insert multiple commands into a
    // prepared statement". Code that works in a SQLite test can break in
    // production.
    Ok(())
}
```

**When to use it:** `raw_sql` for schema setup, seed scripts and anything with
semicolons in it. Keep `query` to exactly one statement regardless of what your
test backend tolerates.

### Compile-time checked queries

#### `query!`, `query_as!` and `query_scalar!`

The checked counterparts of the runtime family. Arguments are passed positionally
rather than through `bind`, and the result types come from the database.

```
// no-compile
// Requires DATABASE_URL at build time, or a committed query cache.
#[derive(Debug)]
struct Account {
    id: i64,
    email: String,
}

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap()).await?;

    // query! -> an anonymous record; the field types are read from the schema.
    let rec = sqlx::query!("select id, email from accounts where id = $1", 1i64)
        .fetch_one(&pool).await?;
    let _: i64 = rec.id;

    // query_as! -> your named struct, checked against the columns.
    let acct = sqlx::query_as!(Account, "select id, email from accounts where id = $1", 1i64)
        .fetch_one(&pool).await?;

    // query_scalar! -> one typed value, and the type honours nullability.
    // `count(*)` is nullable as far as Postgres is concerned, so this is
    // Option<i64> and not i64 -- a reliable first surprise.
    let n: Option<i64> = sqlx::query_scalar!("select count(*) from accounts")
        .fetch_one(&pool).await?;

    // A `not null` column comes back unwrapped...
    let email: String = sqlx::query_scalar!("select email from accounts where id = $1", 1i64)
        .fetch_one(&pool).await?;

    // ...and `as "name!"` overrides the macro when you know better.
    let exact: i64 = sqlx::query_scalar!(r#"select count(*) as "n!" from accounts"#)
        .fetch_one(&pool).await?;

    println!("{acct:?} {n:?} {email} {exact}");
    Ok(())
}
```

**When to use it:** for the fixed queries at the heart of your application,
where a schema drift would be a real incident. The record from `query!` cannot be
named, so `query_as!` is the one to reach for when the result crosses a function
boundary. Expect to use the `as "name!"` and `as "name?"` annotations more than
you would guess: the macro trusts the database's nullability, and the database
calls every aggregate and every outer-joined column nullable. The
`*_unchecked!` variants skip the type checking while keeping the SQL check,
which is the escape hatch when the macro's inference is wrong about a custom
type.

#### `DATABASE_URL` and the offline cache

What the macros need, and how to build without a database.

```
fn main() {
    // At build time the macros read DATABASE_URL, usually from a .env file in
    // the crate root:
    let dotenv = r#"
        DATABASE_URL=postgres://postgres:secret@localhost/myapp
    "#;
    assert!(dotenv.contains("DATABASE_URL"));

    // The database must have the right *schema*; it does not need any data.
    //
    // To build without one, run `cargo sqlx prepare` (from sqlx-cli) and
    // commit the cache it writes. Without either, the build stops with:
    //
    //   error: set `DATABASE_URL` to use query macros online, or run
    //          `cargo sqlx prepare` to update the query cache
    //
    // SQLX_OFFLINE_DIR relocates the cache if you need it somewhere else.
    assert!(true);
}
```

**When to use it:** point `DATABASE_URL` at a scratch database on your own
machine, and commit the prepared cache so CI and new contributors do not each
need one. Regenerate it in the same commit as any query or migration change —
treat it like a lockfile, because a stale cache fails in ways that look like
compiler bugs.

### Mapping rows

#### `Row::get` and `try_get`

Reading columns out of a row by name or position. `get` panics, `try_get`
reports.

```
use sqlx::{Executor, Row, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute("create table t (id integer, name text)").await?;
    pool.execute("insert into t values (1, 'ada')").await?;

    let row = sqlx::query("select id, name from t").fetch_one(&pool).await?;

    assert_eq!(row.get::<i64, _>("id"), 1);
    assert_eq!(row.get::<String, _>("name"), "ada");
    assert_eq!(row.get::<i64, _>(0), 1); // by position
    assert_eq!(row.len(), 2);

    // A wrong name or a wrong type is an error, not a panic, with try_get.
    assert!(row.try_get::<i64, _>("nope").is_err());
    assert!(row.try_get::<Vec<u8>, _>("id").is_err());
    Ok(())
}
```

**When to use it:** `try_get` in anything that handles a query you did not write
literally, and `get` only where the shape is immediately obvious from the SQL
three lines above. Prefer `query_as` into a struct over reading columns by hand
wherever the row has more than a couple of fields.

#### `#[derive(FromRow)]`

Maps a row into a struct by matching column names to field names.

```
use sqlx::{Executor, FromRow, SqlitePool};

#[derive(Debug, FromRow, PartialEq)]
struct Account {
    id: i64,
    email: String,
    nickname: Option<String>,
}

#[derive(Debug, FromRow, PartialEq)]
struct Renamed {
    #[sqlx(rename = "email")]
    address: String,
}

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute(
        "create table accounts (id integer primary key, email text not null, nickname text)",
    ).await?;
    pool.execute("insert into accounts (email) values ('ada@example.org')").await?;

    let a: Account = sqlx::query_as("select id, email, nickname from accounts")
        .fetch_one(&pool).await?;
    assert_eq!(a, Account { id: 1, email: "ada@example.org".into(), nickname: None });

    // A nullable column must be Option, or decoding fails at runtime.
    let r: Renamed = sqlx::query_as("select email from accounts").fetch_one(&pool).await?;
    assert_eq!(r.address, "ada@example.org");
    Ok(())
}
```

**When to use it:** for every row type you read more than once. The matching is
by name against the result set, so `select *` and a struct that has drifted from
the table is a runtime decode error — another argument for naming your columns
in the SQL. `#[sqlx(rename = "...")]` bridges a column name you cannot change,
and `#[sqlx(default)]` fills a field the query did not select.

### Transactions

#### `begin`, `commit` and the rollback you get for free

`Transaction` commits only if you say so. Dropping it rolls back, including on
the early return from a `?`.

```
use sqlx::{Executor, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute("create table t (x integer)").await?;

    // Committed work sticks.
    let mut tx = pool.begin().await?;
    sqlx::query("insert into t values (1)").execute(&mut *tx).await?;
    tx.commit().await?;

    // An explicit rollback discards it.
    let mut tx = pool.begin().await?;
    sqlx::query("insert into t values (2)").execute(&mut *tx).await?;
    tx.rollback().await?;

    // And so does simply dropping it -- no commit, no data.
    {
        let mut tx = pool.begin().await?;
        sqlx::query("insert into t values (3)").execute(&mut *tx).await?;
    }

    let rows: Vec<(i64,)> = sqlx::query_as("select x from t order by x").fetch_all(&pool).await?;
    assert_eq!(rows, vec![(1,)]);
    Ok(())
}
```

**When to use it:** any time two writes must both happen or neither. The
drop-rolls-back behaviour means the failure path needs no `catch` — a `?` that
returns early leaves the database untouched. Pass `&mut *tx` to queries, and note
that holding a transaction across an `.await` on something slow holds a database
connection with it.

### Dynamic SQL

#### `QueryBuilder` and `push_bind`

For SQL whose *shape* varies — an optional filter, a bulk insert, an `IN` list
of unknown length. `push` adds SQL text; `push_bind` adds a parameter.

```
use sqlx::{Executor, QueryBuilder, Sqlite, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute("create table widgets (id integer primary key, name text, qty integer)").await?;

    // Bulk insert: one statement, however many rows.
    let rows = vec![("a", 1i64), ("b", 2), ("c", 3)];
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("insert into widgets (name, qty) ");
    qb.push_values(rows.iter(), |mut b, (name, qty)| {
        b.push_bind(*name).push_bind(*qty);
    });
    assert_eq!(qb.build().execute(&pool).await?.rows_affected(), 3);

    // push_bind parameterises, so hostile input stays data.
    let hostile = "x'); drop table widgets; --";
    let mut qb2: QueryBuilder<Sqlite> = QueryBuilder::new("insert into widgets (name) values (");
    qb2.push_bind(hostile).push(")");
    qb2.build().execute(&pool).await?;

    let n: i64 = sqlx::query_scalar("select count(*) from widgets").fetch_one(&pool).await?;
    assert_eq!(n, 4); // <- the table is still there
    Ok(())
}
```

**When to use it:** whenever you were about to `format!` a query. It is the
right answer to the `AssertSqlSafe` question above: the structure comes from
your code through `push`, every value goes through `push_bind`, and there is no
point at which user input is concatenated into SQL. Use `separated` for comma
lists and `push_tuples` for `IN` clauses.

### Migrations

#### `migrate!`

Embeds a directory of `.sql` files into the binary and applies the ones that
have not run, tracking them in a `_sqlx_migrations` table.

```
// no-compile
// Cannot compile here: the macro reads ./migrations at compile time, and the
// directory has to exist relative to the crate root.
#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = sqlx::SqlitePool::connect("sqlite::memory:").await?;

    // migrations/0001_init.sql, migrations/0002_more.sql, ...
    sqlx::migrate!("./migrations").run(&pool).await?;

    // Running it again is a no-op: each file is recorded once in
    // _sqlx_migrations, so a restart does not reapply anything.
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(())
}
```

**When to use it:** for schema management inside the application, so a deploy
cannot start against an unmigrated database. The files are embedded in the
binary, which means no separate artifact to ship. Note that 0.9.1 made a `.sql`
filename that does not match the expected pattern a hard error rather than a
silently skipped file, so an upgrade may surface a migration you did not know
was being ignored.

### Errors

#### `sqlx::Error` and `as_database_error`

One error type across drivers, with the driver's own error reachable underneath
it.

```
use sqlx::{Executor, SqlitePool};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    pool.execute("create table t (x integer primary key)").await?;

    // RowNotFound is a sqlx-level variant, not a database error.
    let e = sqlx::query_as::<_, (i64,)>("select x from t").fetch_one(&pool).await.unwrap_err();
    assert!(matches!(e, sqlx::Error::RowNotFound));
    assert!(e.as_database_error().is_none());

    // A server-side failure carries a DatabaseError.
    let e = sqlx::query("select from nowhere").execute(&pool).await.unwrap_err();
    let db = e.as_database_error().unwrap();
    assert!(db.message().contains("syntax error"));

    // Foreign-key and check violations have their own predicates.
    pool.execute("pragma foreign_keys = on").await?;
    pool.execute("create table child (id integer, parent integer references t(x))").await?;
    let e = sqlx::query("insert into child values (1, 999)").execute(&pool).await.unwrap_err();
    let db = e.as_database_error().unwrap();
    assert!(db.is_foreign_key_violation());
    assert_eq!(db.code().as_deref(), Some("787"));
    Ok(())
}
```

**When to use it:** match `sqlx::Error` for the structural cases — `RowNotFound`,
`PoolTimedOut`, `Configuration` — and drop to `as_database_error()` for anything
the server decided. The `is_*_violation` predicates are the portable layer; raw
codes are not, so keep them out of shared logic.
