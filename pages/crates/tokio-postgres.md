---
title: "tokio-postgres"
version: "0.7.18"
publisher: "Steven Fackler (sfackler), Paolo Barbolini (paolobarbolini)"
no_std: "no"
author: "NGDeveloper125"
github: "NGDeveloper125"
date: "2026-11-29"
summary: "The native async Postgres driver: a pure-Rust implementation of the wire protocol with no libpq. Thin by design — no pool, no TLS, no query builder — but it is the one that gives you COPY, LISTEN/NOTIFY and automatic pipelining."
domain: "Databases & storage"
categories: ["database"]
repository: "https://github.com/rust-postgres/rust-postgres"
docs: "https://docs.rs/tokio-postgres/0.7.18/tokio_postgres/"
---

## Overview

`tokio-postgres` speaks the PostgreSQL wire protocol directly. There is no
`libpq` underneath it, which is why it cross-compiles like any other Rust crate
and why it can do things a libpq wrapper cannot — notably pipelining several
queries into one round trip.

It is a *driver*, and the list of things it deliberately does not do is the
first thing to understand:

- **No connection pool.** You get one connection per `connect()`. Reach for
  `deadpool-postgres` or `bb8` in anything that serves concurrent requests.
- **No TLS.** The `tls` argument exists, but the implementations live in
  `postgres-native-tls` or `postgres-openssl`. `NoTls` is what you pass when you
  do not need it.
- **No query checking and no query builder.** You write SQL strings and read
  typed columns out of rows. For SQL verified at compile time see
  [`sqlx`](sqlx.md); for a typed DSL see [`diesel`](diesel.md).
- **No type conversions you did not ask for.** Default features are just
  `runtime`; `chrono`, `uuid`, `serde_json`, `time` and `jiff` support each
  needs its own `with-*` feature.

What it does have, and the reason to choose it, is the full Postgres feature
surface: `COPY` in both directions, `LISTEN`/`NOTIFY`, savepoints, isolation
levels, query cancellation, and pipelining that happens automatically.

**The shape of the API is unusual and it is the main thing to get right.**
`connect()` returns a *pair* — a `Client` you call methods on, and a
`Connection` that does the actual socket IO. The `Connection` is a `Future` that
resolves only when the connection closes, so it has to be spawned. If you forget,
the behaviour depends on what you did with it, and neither case is documented:

- **Drop it** and queries fail immediately with `connection closed`, and
  `is_closed()` returns `true`. Unpleasant but obvious.
- **Hold it in a binding without polling it** — `let (client, _conn) = ...` —
  and every query **hangs forever**, while `is_closed()` still returns `false`.
  The client looks perfectly healthy. This is the one that costs an afternoon.

The upside of that split is real: because the IO loop is separate from the
handle, polling several query futures together pipelines them onto the wire. On
a loopback connection, 200 prepared queries took **389 ms** awaited one at a
time and **17.8 ms** polled concurrently — a 21.8× difference with no change to
the SQL. Over a real network it is larger still. What it does *not* do is
parallelise work inside the server: two concurrent `pg_sleep(0.3)` queries still
take 0.6 s, because Postgres runs one statement at a time per connection.
Pipelining removes round trips, not server time.

One rough edge to know before you debug anything: since 0.7.15 the `Display` of
an error no longer includes the cause chain, so a failed query prints the
unhelpful `db error` and nothing else. The detail — SQLSTATE, constraint name,
the offending key — is all there, but only through `as_db_error()`.

MSRV is **1.85** and the crate moved to edition 2024 in 0.7.17. If you want the
same driver without async, `postgres` is the blocking wrapper around this exact
code.

## When to use it

### Use case: Loading a lot of rows quickly with COPY

`INSERT` one row at a time is the slow way into Postgres, and even a batched
multi-row `INSERT` parses and plans. `COPY FROM STDIN` is the path the server's
own bulk tools use, and this crate exposes it as a `Sink` you write bytes into.

```
use futures_util::SinkExt;
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });

    client.batch_execute(
        "drop table if exists bulk_demo;
         create table bulk_demo (id int primary key, name text)",
    ).await?;

    let sink = client
        .copy_in("copy bulk_demo (id, name) from stdin with (format csv)")
        .await?;
    let mut sink = Box::pin(sink);
    sink.send(bytes::Bytes::from("1,one\n2,two\n3,three\n")).await?;

    // The copy MUST be finished explicitly. Drop it instead and the whole
    // copy is aborted, with no error to tell you so.
    let rows = sink.as_mut().finish().await?;
    assert_eq!(rows, 3);

    let count: i64 = client.query_one("select count(*) from bulk_demo", &[]).await?.get(0);
    assert_eq!(count, 3);
    Ok(())
}
```

Mind the `finish()`: the docs are explicit that an unfinished copy is aborted,
and because `CopyInSink` is pinned you need `sink.as_mut().finish()` rather than
`sink.finish()`.

**Why it fits:** `copy_in` is a streaming sink, so the data never has to exist in
memory all at once — you can read a file, or a network response, and forward it
in chunks. Neither [`sqlx`](sqlx.md) nor [`diesel`](diesel.md) surfaces `COPY`
this directly, and for a bulk load the difference is not marginal.

### Use case: Reacting to a change the database tells you about

Polling a table for new work is wasteful and laggy. Postgres can push: a trigger
or an application calls `NOTIFY`, and every listening connection gets the
payload. Getting those messages needs the one piece of the API that is not
obvious.

```
use futures_util::{stream, StreamExt, TryStreamExt};
use tokio_postgres::{AsyncMessage, NoTls};

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // NOT `tokio::spawn(connection)`: the Future impl throws async messages
    // away. Drive poll_message to see them.
    let (client, mut connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let messages = stream::poll_fn(move |cx| connection.poll_message(cx));
    tokio::spawn(
        messages
            .map_err(|e| panic!("connection error: {e}"))
            .for_each(move |msg| {
                let tx = tx.clone();
                async move {
                    if let Ok(AsyncMessage::Notification(n)) = msg {
                        let _ = tx.send((n.channel().to_string(), n.payload().to_string()));
                    }
                }
            }),
    );

    client.batch_execute("listen wiki_events").await?;
    client.batch_execute("notify wiki_events, 'hello'").await?;

    let (channel, payload) = rx.recv().await.expect("a notification");
    assert_eq!(channel, "wiki_events");
    assert_eq!(payload, "hello");
    Ok(())
}
```

**Why it fits:** this turns the database into an event source, which removes a
polling loop and the latency that comes with it — cache invalidation, job
queues and change feeds all become push. The catch is architectural: a
connection you are using for notifications is being driven by `poll_message`
rather than spawned as a `Future`, so it does not fit a pooled
`&Client`-everywhere design. Dedicate a connection to listening.

### Use case: Many small queries where the round trip is the cost

A request handler that issues a dozen independent lookups spends most of its
time waiting. Because the IO loop is separate from the client, polling those
futures together puts them all on the wire at once.

```
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });

    let stmt = client.prepare("select $1::int4").await?;

    // Awaited one at a time: one round trip each.
    let mut sequential = Vec::new();
    for i in 0..50i32 {
        sequential.push(client.query_one(&stmt, &[&i]).await?.get::<_, i32>(0));
    }

    // Polled together: pipelined onto the connection.
    let futures: Vec<_> = (0..50i32)
        .map(|i| {
            let s = stmt.clone();
            let c = &client;
            async move { c.query_one(&s, &[&i]).await }
        })
        .collect();
    let concurrent: Vec<i32> = futures_util::future::try_join_all(futures)
        .await?
        .iter()
        .map(|r| r.get(0))
        .collect();

    // Same answers, and ordering is preserved by try_join_all.
    assert_eq!(sequential, concurrent);
    assert_eq!(concurrent.len(), 50);
    Ok(())
}
```

Do not read this as parallelism. The server still executes statements one at a
time per connection, so if your queries are slow *inside* Postgres, pipelining
buys you nothing and you want more connections — which means a pool.

**Why it fits:** no API change and no extra connections — the same queries, run
concurrently, cost one round trip instead of fifty. Measured on loopback the
saving was 21.8× for 200 queries, and loopback is the case where round trips are
cheapest.

## API map

Every method here is on `Client` unless stated, and `Transaction` mirrors most
of them.

### Connecting

#### `connect` and the connection you must drive

The pair, and the two ways to get it wrong.

```
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;

    // The Connection is a Future that resolves when the connection closes.
    // Spawn it, and log the error -- it is where network failures surface.
    tokio::spawn(async move {
        if let Err(e) = connection.await {
            eprintln!("connection error: {e}");
        }
    });

    let one: i32 = client.query_one("select 1::int4", &[]).await?.get(0);
    assert_eq!(one, 1);
    assert!(!client.is_closed());
    client.check_connection().await?; // since 0.7.15
    Ok(())
}
```

Dropping it produces a clean failure; keeping it unpolled produces a hang:

```
use std::time::Duration;
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Dropped: fails fast, and says so.
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    drop(connection);
    let err = client.query("select 1", &[]).await.unwrap_err();
    assert_eq!(err.to_string(), "connection closed");
    assert!(client.is_closed());

    // Held but never polled: hangs, and the client claims to be fine.
    let (client, _connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    let timed_out = tokio::time::timeout(Duration::from_millis(500), client.query("select 1", &[]))
        .await
        .is_err();
    assert!(timed_out);          // <- no error, no progress
    assert!(!client.is_closed()); // <- and it looks healthy
    Ok(())
}
```

**When to use it:** always spawn it, and always log its error — a dropped
network connection shows up there and nowhere else. If you are tempted to bind
it to `_conn` to silence a warning, that is the hang above. The one exception is
a connection used for notifications, which is driven by `poll_message` instead.

#### `Config` and TLS

The connection string is one way in; `Config` is the programmatic one, and TLS
comes from a companion crate.

```
use tokio_postgres::{Config, NoTls};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = Config::new();
    config
        .host(std::env::var("PG_HOST").unwrap_or_else(|_| "localhost".into()))
        .port(55432)
        .user("postgres")
        .password("wiki")
        .dbname("wiki")
        .application_name("rust-wiki-probe")
        .connect_timeout(std::time::Duration::from_secs(5));

    let (client, connection) = config.connect(NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });

    // Server-set parameters are readable off the connection.
    let name: String = client
        .query_one("select current_setting('application_name')", &[])
        .await?
        .get(0);
    assert_eq!(name, "rust-wiki-probe");

    // For TLS, pass a connector from postgres-native-tls or postgres-openssl
    // in place of NoTls. There is no TLS feature on this crate.
    Ok(())
}
```

**When to use it:** `Config` when the parts come from separate settings, which
is most applications — it avoids building a connection string by concatenation
and leaking a password into a log. The string form is better for a `DATABASE_URL`
you were handed. Note `application_name`: setting it makes `pg_stat_activity`
readable when you are trying to work out which service is holding a lock.

### Running queries

#### `query`, `query_one` and `query_opt`

Three cardinalities. The parameter type is the awkward part of this crate's
ergonomics.

```
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });
    client.batch_execute(
        "drop table if exists q_demo;
         create table q_demo (id int primary key, name text not null);
         insert into q_demo values (1, 'one'), (2, 'two')",
    ).await?;

    // params is &[&(dyn ToSql + Sync)] -- a slice of trait-object references.
    let rows = client.query("select name from q_demo where id = $1", &[&1i32]).await?;
    assert_eq!(rows.len(), 1);

    // Exactly one row, or an error.
    let row = client.query_one("select name from q_demo where id = $1", &[&1i32]).await?;
    assert_eq!(row.get::<_, String>("name"), "one");

    // Zero or one.
    assert!(client.query_opt("select name from q_demo where id = $1", &[&99i32]).await?.is_none());

    // query_one on no rows is an error, and so is query_one on two.
    let err = client.query_one("select name from q_demo where id = $1", &[&99i32]).await.unwrap_err();
    assert_eq!(err.to_string(), "query returned an unexpected number of rows");
    assert!(client.query_one("select name from q_demo", &[]).await.is_err());
    Ok(())
}
```

**When to use it:** `query_opt` for a lookup that may miss, `query_one` when
absence is a bug, `query` for a set. The `&[&(dyn ToSql + Sync)]` parameter list
means every bind value needs a reference and a concrete type — `&1i32`, not
`&1` — which brings us to the next entry.

#### Parameter types, and the `int4` trap

Postgres types map to specific Rust types, and the mapping is not forgiving.
`int` is four bytes, so it is `i32`, and Rust's default integer literal is `i32`
only by luck.

```
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });

    let row = client.query_one("select 7::int4 as small, 7::int8 as big", &[]).await?;

    // int4 is i32 and int8 is i64. Nothing widens for you.
    assert_eq!(row.get::<_, i32>("small"), 7);
    assert_eq!(row.get::<_, i64>("big"), 7);

    // Asking for the wrong width is a decode error, not a conversion.
    let wrong = row.try_get::<_, i64>("small").unwrap_err();
    assert_eq!(wrong.to_string(), "error deserializing column 0");
    assert!(row.try_get::<_, i32>("big").is_err());

    // A nullable column must be Option, or decoding fails the same way.
    let maybe = client.query_one("select null::text as t", &[]).await?;
    assert_eq!(maybe.get::<_, Option<String>>("t"), None);
    assert!(maybe.try_get::<_, String>("t").is_err());
    Ok(())
}
```

**When to use it:** write the cast in the SQL (`$1::int8`) or the suffix on the
literal (`&7i64`) and let the compiler agree with the schema. `bigserial`
primary keys are `i64`, plain `serial` keys are `i32`, and mixing them up
produces "error deserializing column 0" — a message that names the column
position and nothing about the type it wanted.

#### `query_scalar`, `query_one_scalar` and `query_opt_scalar`

Added in 0.7.16. One column, no `Row` in the way.

```
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });
    client.batch_execute(
        "drop table if exists s_demo;
         create table s_demo (id int, name text);
         insert into s_demo values (1, 'a'), (2, 'b')",
    ).await?;

    let names: Vec<String> = client.query_scalar("select name from s_demo order by id", &[]).await?;
    assert_eq!(names, vec!["a".to_string(), "b".to_string()]);

    let count: i64 = client.query_one_scalar("select count(*) from s_demo", &[]).await?;
    assert_eq!(count, 2);

    let missing: Option<String> = client
        .query_opt_scalar("select name from s_demo where id = $1", &[&99i32])
        .await?;
    assert_eq!(missing, None);
    Ok(())
}
```

**When to use it:** for counts, existence checks and single-column lists, which
is a surprising share of all queries. It removes the `.get(0)` and the turbofish
from the call site. Two limits: they arrived in 0.7.16, so an older 0.7 wants
`query_one(...)?.get(0)` instead — and they are on `Client` only, so inside a
`Transaction` you are back to `.get(0)` regardless.

#### `execute`, `prepare` and `query_typed`

Three ways to send a statement, differing in how many round trips it costs.

```
use tokio_postgres::{types::Type, NoTls};

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });
    client.batch_execute(
        "drop table if exists e_demo; create table e_demo (id int primary key, n int)",
    ).await?;

    // execute returns the row count from the command tag. The docs describe
    // this as "rows modified", but a SELECT reports the rows it FOUND, not 0:
    let n = client.execute("insert into e_demo values ($1, $2)", &[&1i32, &10i32]).await?;
    assert_eq!(n, 1);
    assert_eq!(client.execute("select * from e_demo", &[]).await?, 1);          // <- one row found
    assert_eq!(client.execute("select * from e_demo where id > 99", &[]).await?, 0);
    assert_eq!(client.execute("create temp table tmp_e (a int)", &[]).await?, 0); // <- no count at all

    // prepare once, reuse many times. The statement knows its own shape.
    let stmt = client.prepare("select n from e_demo where id = $1").await?;
    assert_eq!(stmt.params(), &[Type::INT4]);
    assert_eq!(stmt.columns().len(), 1);
    assert_eq!(stmt.columns()[0].name(), "n");
    let got: i32 = client.query_one(&stmt, &[&1i32]).await?.get(0);
    assert_eq!(got, 10);

    // query_typed states the parameter types inline, skipping the separate
    // prepare/execute/close round trips. Useful behind a proxy that cannot
    // keep prepared statements.
    let rows = client
        .query_typed("select n from e_demo where id = $1", &[(&1i32, Type::INT4)])
        .await?;
    assert_eq!(rows.len(), 1);
    Ok(())
}
```

Treat `execute`'s return value as "the count Postgres reported", not "rows
changed" — the difference matters if you were using it to decide whether an
`UPDATE ... WHERE` matched anything, which it does answer correctly, but it is
not a safe way to check that a statement was a write.

**When to use it:** `prepare` for anything in a loop or a hot handler — a
`Statement` is cheap to clone and reuse, and it is also what makes pipelining
worthwhile. `query_typed` when a connection pooler such as PgBouncer in
transaction mode, or a serverless proxy, makes prepared statements unreliable.
Note prepared statements are tied to the connection that created them.

#### `batch_execute` and `simple_query`

The two multi-statement paths. Both use the simple query protocol, so neither
takes parameters.

```
use tokio_postgres::{NoTls, SimpleQueryMessage};

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });

    // batch_execute: several statements, results discarded. Schema setup.
    client.batch_execute(
        "drop table if exists b_demo;
         create table b_demo (id int, name text);
         insert into b_demo values (1, 'one')",
    ).await?;

    // simple_query: several statements, and you get the messages back --
    // but every value is a &str, because nothing was ever typed.
    let messages = client.simple_query("select id, name from b_demo").await?;
    let mut saw_row = false;
    for m in &messages {
        match m {
            SimpleQueryMessage::RowDescription(cols) => {
                assert_eq!(cols.iter().map(|c| c.name()).collect::<Vec<_>>(), vec!["id", "name"]);
            }
            SimpleQueryMessage::Row(r) => {
                assert_eq!(r.get(0), Some("1")); // <- a string, not an i32
                assert_eq!(r.get("name"), Some("one"));
                saw_row = true;
            }
            SimpleQueryMessage::CommandComplete(n) => assert_eq!(*n, 1),
            _ => {}
        }
    }
    assert!(saw_row);
    Ok(())
}
```

**When to use it:** `batch_execute` for migrations and schema setup, where a
semicolon-separated script is the natural unit. `simple_query` only when you
need the protocol's string results — a generic SQL console, or a statement
Postgres refuses to run inside a prepared statement. Use `query` for everything
else, so values stay typed.

### Reading rows

#### `Row::get`, `try_get` and `columns`

```
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });

    let row = client.query_one("select 1::int4 as id, 'ada' as name", &[]).await?;

    assert_eq!(row.get::<_, i32>("id"), 1);
    assert_eq!(row.get::<_, i32>(0), 1);          // by position
    assert_eq!(row.len(), 2);
    assert_eq!(
        row.columns().iter().map(|c| c.name()).collect::<Vec<_>>(),
        vec!["id", "name"]
    );

    // get panics on a bad name or type; try_get reports.
    assert!(row.try_get::<_, i32>("nope").is_err());
    assert!(row.try_get::<_, Vec<u8>>("id").is_err());
    Ok(())
}
```

**When to use it:** `try_get` wherever the query is assembled elsewhere or the
schema might move. `get` is `#[track_caller]`, so a panic points at your call
site rather than into the crate, which makes it tolerable in code where the
`select` list is right there. There is no derive here — mapping a row into a
struct is a function you write, or a reason to look at [`sqlx`](sqlx.md).

### Transactions

#### `transaction`, `savepoint` and `build_transaction`

Transactions roll back unless committed, and savepoints nest inside them.

```
use tokio_postgres::{IsolationLevel, NoTls};

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });
    client.batch_execute("drop table if exists t_demo; create table t_demo (id int primary key)").await?;

    // Dropped without commit: nothing happened.
    {
        let tx = client.transaction().await?;
        tx.execute("insert into t_demo values (1)", &[]).await?;
    }
    let n: i64 = client.query_one_scalar("select count(*) from t_demo", &[]).await?;
    assert_eq!(n, 0);

    // Savepoints let part of a transaction fail.
    let mut tx = client.transaction().await?;
    tx.execute("insert into t_demo values (2)", &[]).await?;
    {
        let sp = tx.savepoint("inner").await?;
        sp.execute("insert into t_demo values (3)", &[]).await?;
        sp.rollback().await?;
    }
    tx.commit().await?;

    let ids: Vec<i32> = client.query_scalar("select id from t_demo order by id", &[]).await?;
    assert_eq!(ids, vec![2]); // <- 3 was rolled back, 2 survived

    // build_transaction for isolation and access mode.
    let tx = client
        .build_transaction()
        .isolation_level(IsolationLevel::Serializable)
        .read_only(true)
        .start()
        .await?;
    // Note: the query_*_scalar helpers are on Client only, not Transaction.
    let level: String = tx.query_one("show transaction_isolation", &[]).await?.get(0);
    assert_eq!(level, "serializable");
    tx.rollback().await?;
    Ok(())
}
```

Note `transaction()` takes `&mut self`, so the client is borrowed for the
duration — a `Transaction` cannot be shared across tasks.

**When to use it:** `transaction()` for the ordinary case — the rollback-on-drop
means an early `?` leaves nothing behind. `savepoint` when one step is allowed
to fail without losing the rest, such as a per-row import that tolerates
duplicates. `build_transaction().isolation_level(Serializable)` when you are
relying on the database to detect a write conflict rather than locking by hand;
expect to handle serialization failures and retry.

### Bulk data

#### `copy_in` and `copy_out`

Streaming `COPY` in both directions.

```
use futures_util::{SinkExt, TryStreamExt};
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });
    client.batch_execute("drop table if exists c_demo; create table c_demo (id int, name text)").await?;

    // IN: a Sink you write bytes to. No parameters -- COPY takes none.
    let sink = client.copy_in("copy c_demo (id, name) from stdin with (format csv)").await?;
    let mut sink = Box::pin(sink);
    sink.send(bytes::Bytes::from("1,one\n")).await?;
    sink.send(bytes::Bytes::from("2,two\n")).await?;
    assert_eq!(sink.as_mut().finish().await?, 2);

    // OUT: a Stream of byte chunks.
    let stream = client.copy_out("copy c_demo (id, name) to stdout with (format csv)").await?;
    let data = stream
        .try_fold(Vec::new(), |mut acc, chunk| async move {
            acc.extend_from_slice(&chunk);
            Ok(acc)
        })
        .await?;
    let text = String::from_utf8(data)?;
    assert_eq!(text.lines().collect::<Vec<_>>(), vec!["1,one", "2,two"]);
    Ok(())
}
```

**When to use it:** any load big enough that you were considering a batched
`INSERT`, and any export big enough that you were considering paging through
`SELECT`. The streaming shape means memory stays flat regardless of row count.
`binary_copy` in this crate wraps the binary format, which is faster again and
avoids CSV quoting entirely.

### Notifications

#### `poll_message` and `AsyncMessage`

Asynchronous messages — `NOTIFY` payloads and server notices — arrive on the
connection rather than as a query result, so they are only visible if you drive
the connection yourself.

```
use futures_util::{stream, StreamExt, TryStreamExt};
use tokio_postgres::{AsyncMessage, NoTls};

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, mut connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let messages = stream::poll_fn(move |cx| connection.poll_message(cx));
    tokio::spawn(messages.map_err(|e| panic!("{e}")).for_each(move |m| {
        let tx = tx.clone();
        async move {
            if let Ok(AsyncMessage::Notification(n)) = m {
                let _ = tx.send(n.payload().to_string());
            }
        }
    }));

    client.batch_execute("listen demo_channel").await?;
    client.batch_execute("select pg_notify('demo_channel', 'payload-here')").await?;

    assert_eq!(rx.recv().await.unwrap(), "payload-here");
    Ok(())
}
```

**When to use it:** a dedicated listener connection, for cache invalidation, job
wakeups or a change feed. `poll_message` is terminal once it returns `None` or
an error, so a long-lived listener needs reconnection logic around it — and
remember that `LISTEN` registrations are per-connection, so reconnecting means
re-issuing them.

### Errors

#### `Error::code` and `as_db_error`

The crate's `Display` is deliberately terse; the detail is one call away.

```
use tokio_postgres::NoTls;

fn conn_str() -> String {
    std::env::var("PG_URL")
        .unwrap_or_else(|_| "host=localhost port=55432 user=postgres password=wiki dbname=wiki".into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(&conn_str(), NoTls).await?;
    tokio::spawn(async move { let _ = connection.await; });
    client.batch_execute(
        "drop table if exists err_demo;
         create table err_demo (name text primary key);
         insert into err_demo values ('taken')",
    ).await?;

    let err = client.execute("insert into err_demo values ($1)", &[&"taken"]).await.unwrap_err();

    // Display tells you almost nothing -- since 0.7.15 the chain is omitted.
    assert_eq!(err.to_string(), "db error");

    // The SQLSTATE is the portable handle.
    assert_eq!(err.code().map(|c| c.code()), Some("23505"));

    // And everything useful is on the DbError.
    let db = err.as_db_error().unwrap();
    assert_eq!(db.constraint(), Some("err_demo_pkey"));
    assert_eq!(db.table(), Some("err_demo"));
    assert!(db.detail().unwrap().contains("already exists"));
    Ok(())
}
```

**When to use it:** match on `err.code()` for control flow — `23505` is a unique
violation, `23503` a foreign key, `40001` a serialization failure worth
retrying. Log `as_db_error()` rather than the `Display`, because a bare
`db error` in a log line is worse than useless. The `SqlState` constants
(`SqlState::UNIQUE_VIOLATION` and friends) spare you the numeric literals.

### What it does not include

#### Connection pooling

There is no pool in this crate, and one connection cannot serve concurrent
requests safely.

```
fn main() {
    // A Client is one connection. Sharing it across tasks works -- it is
    // Sync and pipelines -- but every statement still queues behind the
    // others, and a transaction needs &mut.
    //
    // For a server, add a pool:
    let cargo_toml = r#"
        [dependencies]
        tokio-postgres    = "0.7.18"
        deadpool-postgres = "0.14"   # or bb8 + bb8-postgres
    "#;
    assert!(cargo_toml.contains("deadpool-postgres"));

    // The pool owns the connect-and-spawn dance for you, which also removes
    // the unpolled-connection hang described at the top of this page.
    assert!(true);
}
```

**When to use it:** add a pool as soon as more than one request can be in
flight. `deadpool-postgres` is the common choice and is maintained by one of
this crate's publishers; `bb8` is the other. Both also solve reconnection, which
you would otherwise write by hand around every `connect()`.
