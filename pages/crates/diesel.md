---
title: "diesel"
version: "2.4.0"
publisher: "Pascal Hertleif (killercup), Sage Griffin (sgrif), Core"
no_std: "optional"
author: "NGDeveloper125"
github: "NGDeveloper125"
date: "2026-11-29"
summary: "A query builder where the schema lives in Rust and the type system checks your SQL — with no database involved at compile time. Synchronous, backend-agnostic, and the opposite trade from sqlx: a DSL instead of SQL strings, verified without a server."
domain: "Databases & storage"
categories: ["database"]
repository: "https://github.com/diesel-rs/diesel"
docs: "https://docs.rs/diesel/2.4.0/diesel/"
---

## Overview

`diesel` takes the opposite approach to every other crate in this section. You
declare your schema *in Rust* with the `table!` macro, and queries are built
from typed column values rather than written as SQL strings. The type system
then checks them: comparing a text column to an integer, selecting a column from
a table you did not join, grouping without an aggregate — all of these are
compile errors, and **none of them needs a database to detect.**

That is the trade against [`sqlx`](sqlx.md). sqlx checks real SQL by asking a
live server at build time; diesel checks a DSL against a schema you keep in your
source. sqlx needs `DATABASE_URL` or a committed cache; diesel needs
`src/schema.rs` to be in step with your migrations. Neither is free, and which
cost you prefer is the actual decision.

The schema file is not written by hand. `diesel setup` creates a `diesel.toml`
that tells the CLI to maintain `src/schema.rs`, and `diesel print-schema`
regenerates it by connecting to the database and reading its catalog. So a
database is involved — just at `diesel migration run` time rather than at
`cargo build` time.

**It is synchronous.** `Connection::establish` blocks, queries block, and in an
async application you either wrap calls in `spawn_blocking` or use
`diesel-async`, which is a separate crate.

Three practical things to settle before adding it:

- **No backend is enabled by default.** The default features are
  `32-column-tables`, `std` and `with-deprecated`; you must add `postgres`,
  `sqlite`, `mysql` or `mariadb`.
- **Each backend links a C library.** `postgres` needs `libpq`, `sqlite` needs
  `libsqlite3`, `mysql` needs `libmysqlclient`. On this machine `sqlite` is
  painless — adding `libsqlite3-sys` with its `bundled` feature compiles SQLite
  from source — but `postgres` compiles and then dies at link time with
  `LINK : fatal error LNK1181: cannot open input file 'libpq.lib'`, and diesel's
  `pq-src` feature (which vendors libpq) wants OpenSSL, which is its own
  Windows problem. Budget time for this on Windows; it is a non-issue on a
  distro with `libpq-dev`.
- **MSRV is 1.88.0** as of 2.4.0. (The website's getting-started guide still
  says 1.86; the changelog and the manifest say 1.88.)

On error messages, which are diesel's reputation: they are genuinely split. Ask
for a column from the wrong table and you get a diagnostic someone wrote on
purpose — `cannot select other::columns::label from accounts::table`. Compare a
`Text` column to an integer and you get three errors about
`AsExpression<Text>`, `ValidGrouping<()>` and `Expression` not being implemented
for `{integer}`, none of which mentions that you compared text to a number. The
checks are real and valuable; reading the output is a skill you acquire.

What 2.4.0 added, from a release on 2026-11-13: batch `UPDATE` for Postgres,
MySQL and SQLite; a MariaDB backend with `RETURNING`; a `view!` macro for
database views; `#[derive(diesel::Enum)]`; a set of SQLite hooks
(`on_commit`, `on_update`, `on_trace`, and friends) plus `vacuum` and
`wal_checkpoint`; and `no_std` support for the SQLite backend. Two changes can
alter behaviour in existing code: `Bpchar` is now a distinct Postgres type
rather than a hidden alias for `Varchar`, and a MySQL read whose requested
signedness disagrees with the column now errors instead of reinterpreting the
bits.

## When to use it

### Use case: A wrong query that will not build, with no database anywhere

The appeal is a CI job that catches a schema mistake without a service, a
container, or a `DATABASE_URL`. The schema is in the crate, so `cargo check` is
the whole verification story.

```
use diesel::prelude::*;

diesel::table! {
    accounts (id) {
        id -> Integer,
        email -> Text,
        nickname -> Nullable<Text>,
    }
}

#[derive(Debug, Queryable, Selectable, PartialEq)]
#[diesel(table_name = accounts)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
struct Account {
    id: i32,
    email: String,
    nickname: Option<String>,
}

fn main() {
    use self::accounts::dsl::*;

    // A correct query type-checks, and you can see the SQL it will send
    // without connecting to anything.
    let q = accounts.filter(email.eq("ada@example.org")).select(email);
    let sql = diesel::debug_query::<diesel::sqlite::Sqlite, _>(&q).to_string();
    assert_eq!(
        sql,
        "SELECT `accounts`.`email` FROM `accounts` \
         WHERE (`accounts`.`email` = ?) -- binds: [\"ada@example.org\"]"
    );

    // Nullable<Text> maps to Option<String>; check_for_backend above makes a
    // mismatch between the struct and the table a compile error too.
    let _ = Account { id: 1, email: "a".into(), nickname: None };
}
```

Two mistakes the compiler rejects:

```
// no-compile
use diesel::prelude::*;

diesel::table! {
    accounts (id) { id -> Integer, email -> Text }
}
diesel::table! {
    other (id) { id -> Integer, label -> Text }
}

fn main() {
    use self::accounts::dsl::*;

    // error[E0277]: the trait bound `{integer}: AsExpression<Text>` is not
    // satisfied -- comparing a Text column to a number. Three errors, none
    // of which says "text vs number".
    let _ = accounts.filter(email.eq(42));

    // error[E0277]: cannot select `other::columns::label` from
    // `accounts::table` -- this one says exactly what is wrong.
    let _ = accounts.select(other::label);
}
```

**Why it fits:** the feedback is immediate and offline. A renamed column breaks
the build the moment `schema.rs` is regenerated, which is the same guarantee
[`sqlx`](sqlx.md)'s macros give but without a database in the build pipeline —
and `debug_query` means you can still see and review the SQL that will run.

### Use case: CRUD against a typed model

The derives connect your structs to the table in both directions: `Queryable`
and `Selectable` to read, `Insertable` to write, `AsChangeset` to update. The
result is CRUD with no SQL strings and no field-name typos.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    accounts (id) {
        id -> Integer,
        email -> Text,
        nickname -> Nullable<Text>,
    }
}

#[derive(Debug, Queryable, Selectable, PartialEq)]
#[diesel(table_name = accounts)]
struct Account {
    id: i32,
    email: String,
    nickname: Option<String>,
}

#[derive(Insertable)]
#[diesel(table_name = accounts)]
struct NewAccount<'a> {
    email: &'a str,
}

#[derive(AsChangeset)]
#[diesel(table_name = accounts)]
struct SetNickname<'a> {
    nickname: Option<&'a str>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query(
        "create table accounts (
            id integer primary key autoincrement,
            email text not null unique,
            nickname text)",
    ).execute(&mut conn)?;

    use self::accounts::dsl::*;

    // Create, and get the row back with RETURNING.
    let created: Account = diesel::insert_into(accounts)
        .values(&NewAccount { email: "ada@example.org" })
        .returning(Account::as_returning())
        .get_result(&mut conn)?;
    assert_eq!(created, Account { id: 1, email: "ada@example.org".into(), nickname: None });

    // Update through a changeset struct.
    let n = diesel::update(accounts.filter(id.eq(1)))
        .set(&SetNickname { nickname: Some("Ada") })
        .execute(&mut conn)?;
    assert_eq!(n, 1);

    let after: Account = accounts.select(Account::as_select()).first(&mut conn)?;
    assert_eq!(after.nickname.as_deref(), Some("Ada"));

    // A miss is Error::NotFound, which .optional() turns into None.
    let missing = accounts
        .filter(email.eq("nobody@example.org"))
        .select(Account::as_select())
        .first(&mut conn)
        .optional()?;
    assert_eq!(missing, None);

    assert_eq!(diesel::delete(accounts.filter(id.eq(1))).execute(&mut conn)?, 1);
    let left: i64 = accounts.count().get_result(&mut conn)?;
    assert_eq!(left, 0);
    Ok(())
}
```

**Why it fits:** every column name in that example is a Rust path, so a schema
change surfaces as a compile error at each use site rather than as a runtime
decode failure. `AsChangeset` with `Option` fields also gives you partial
updates for free — a `None` field is simply left out of the `SET` clause.

### Use case: Reading a join into typed tuples

Joins are where a stringly-typed approach hurts most, because the result shape
and the nullability both change. diesel makes both part of the type.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    authors (id) { id -> Integer, name -> Text }
}
diesel::table! {
    books (id) { id -> Integer, author_id -> Integer, title -> Text }
}
diesel::joinable!(books -> authors (author_id));
diesel::allow_tables_to_appear_in_same_query!(authors, books);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table authors (id integer primary key, name text not null)")
        .execute(&mut conn)?;
    diesel::sql_query(
        "create table books (id integer primary key, author_id integer not null, title text not null)",
    ).execute(&mut conn)?;
    diesel::sql_query("insert into authors values (1,'Ada'),(2,'Grace'),(3,'Alan')").execute(&mut conn)?;
    diesel::sql_query("insert into books values (1,1,'Notes'),(2,1,'Sketch'),(3,2,'Compiler')")
        .execute(&mut conn)?;

    // Inner join: both sides are non-null, so the tuple has no Options.
    let pairs: Vec<(String, String)> = books::table
        .inner_join(authors::table)
        .select((authors::name, books::title))
        .order(books::id.asc())
        .load(&mut conn)?;
    assert_eq!(pairs[0], ("Ada".to_string(), "Notes".to_string()));
    assert_eq!(pairs.len(), 3);

    // Left join: the right-hand columns MUST be .nullable(), and the type
    // becomes Option. Alan has no books.
    let maybe: Vec<(String, Option<String>)> = authors::table
        .left_join(books::table)
        .select((authors::name, books::title.nullable()))
        .order(authors::id.asc())
        .load(&mut conn)?;
    assert_eq!(maybe.last().unwrap(), &("Alan".to_string(), None));

    // group_by has to come before select in the chain.
    let counts: Vec<(String, i64)> = books::table
        .inner_join(authors::table)
        .group_by(authors::name)
        .select((authors::name, diesel::dsl::count(books::id)))
        .load(&mut conn)?;
    assert!(counts.contains(&("Ada".to_string(), 2)));
    Ok(())
}
```

**Why it fits:** forgetting `.nullable()` on a left join is a compile error here,
where in a string-based API it is a decode panic on the first author with no
books — and only if your test data happens to include one. The `joinable!` and
`allow_tables_to_appear_in_same_query!` declarations are what let the DSL infer
the `ON` clause.

## API map

Examples below use the SQLite backend so they run with nothing installed; the
DSL is identical across backends.

### Declaring the schema

#### `table!`

Generates a module named after the table, containing a `table` unit struct, one
unit struct per column, and a `dsl` submodule that re-exports them.

```
use diesel::prelude::*;

diesel::table! {
    /// Doc comments land on the generated module.
    accounts (id) {
        id -> Integer,
        email -> Text,
        nickname -> Nullable<Text>,
    }
}

diesel::table! {
    // A non-standard primary key goes in the parentheses, and #[sql_name]
    // bridges a table name that is not a valid Rust identifier.
    #[sql_name = "user-sessions"]
    sessions (token) {
        token -> Text,
        account_id -> Integer,
    }
}

fn main() {
    // Through the module path, the table and its columns are named items.
    let q = accounts::table.select(accounts::email);
    assert!(diesel::debug_query::<diesel::sqlite::Sqlite, _>(&q)
        .to_string()
        .contains("`accounts`.`email`"));
    globbed();
}

// `dsl` exists so the same names can be glob-imported -- but note this has
// to be a separate scope, for the reason given below.
fn globbed() {
    use self::accounts::dsl::*;
    let q = accounts.select(email);
    assert!(diesel::debug_query::<diesel::sqlite::Sqlite, _>(&q)
        .to_string()
        .contains("FROM `accounts`"));
}
```

Watch the shadowing: `use accounts::dsl::*` brings a *value* called `accounts`
into scope, which hides the module of the same name. After that glob,
`accounts::table` no longer resolves and you write just `accounts`.

**When to use it:** once per table, in `src/schema.rs`, generated by
`diesel print-schema` rather than typed. A table with no primary key is not
supported, which matters for join tables — give them a composite key,
`table! { memberships (user_id, group_id) { .. } }`.

#### `Queryable`, `Selectable`, `Insertable` and `AsChangeset`

Four derives for the four directions. They are separate because the shape
differs: what you read back is not what you insert.

```
use diesel::prelude::*;

diesel::table! {
    accounts (id) {
        id -> Integer,
        email -> Text,
        nickname -> Nullable<Text>,
    }
}

// Read: field order must match the SELECT, unless you use Selectable.
#[derive(Debug, Queryable, Selectable, PartialEq)]
#[diesel(table_name = accounts)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
struct Account {
    id: i32,
    email: String,
    nickname: Option<String>,
}

// Write: no id, because the database assigns it.
#[derive(Insertable)]
#[diesel(table_name = accounts)]
struct NewAccount<'a> {
    email: &'a str,
    nickname: Option<&'a str>,
}

// Update: every field optional, so a None is omitted from SET.
#[derive(AsChangeset)]
#[diesel(table_name = accounts)]
struct AccountPatch<'a> {
    email: Option<&'a str>,
    nickname: Option<&'a str>,
}

fn main() {
    // Selectable gives you as_select(), which names the columns explicitly
    // instead of relying on field order.
    let q = accounts::table.select(Account::as_select());
    let sql = diesel::debug_query::<diesel::sqlite::Sqlite, _>(&q).to_string();
    assert!(sql.contains("`accounts`.`id`"));
    assert!(sql.contains("`accounts`.`email`"));
}
```

**When to use it:** derive `Queryable` *and* `Selectable` together and always
read through `as_select()`. Plain `Queryable` matches by position, so adding a
column to the middle of `schema.rs` silently re-maps your fields;
`as_select()` names them. `check_for_backend` turns a type mismatch between the
struct and the table into a clear compile error rather than a confusing one.

### Connecting

#### `establish` and the backend features

One blocking call per connection. Which types exist depends entirely on which
feature you enabled.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Cargo.toml -- no backend is on by default:
    let deps = r#"
        [dependencies]
        diesel = { version = "2.4.0", features = ["sqlite", "returning_clauses_for_sqlite_3_35"] }
        libsqlite3-sys = { version = "0.40", features = ["bundled"] }
    "#;
    assert!(deps.contains("sqlite"));

    // ":memory:" is a fresh private database; a path is a file.
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("select 1").execute(&mut conn)?;

    // A bad target is a ConnectionError, not a panic.
    assert!(SqliteConnection::establish("/nonexistent-dir/db.sqlite").is_err());
    Ok(())
}
```

**When to use it:** `PgConnection`, `SqliteConnection`, `MysqlConnection` and
`MariadbConnection` all behave the same way. Add `r2d2` for pooling — diesel
ships the integration behind that feature, which you will want in any server,
since a `Connection` needs `&mut` and so cannot be shared. For SQLite, enabling
`libsqlite3-sys`'s `bundled` feature is the difference between "works
everywhere" and "depends on the host".

### Building queries

#### `filter`, `select`, `order`, `limit` and `find`

The chainable core. Each method consumes the query and returns a new type, so
the shape is known statically.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    items (id) { id -> Integer, name -> Text, qty -> Integer }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table items (id integer primary key, name text not null, qty integer not null)")
        .execute(&mut conn)?;
    diesel::sql_query("insert into items values (1,'a',5),(2,'b',1),(3,'c',9)").execute(&mut conn)?;

    use self::items::dsl::*;

    // filter ANDs with any existing WHERE; or_filter ORs.
    let names: Vec<String> = items
        .filter(qty.gt(2))
        .filter(name.ne("c"))
        .select(name)
        .load(&mut conn)?;
    assert_eq!(names, vec!["a".to_string()]);

    // order replaces any previous ORDER BY; then_order_by appends.
    let ordered: Vec<i32> = items.select(id).order(qty.desc()).load(&mut conn)?;
    assert_eq!(ordered, vec![3, 1, 2]);

    // limit and offset take i64.
    let page: Vec<i32> = items.select(id).order(id.asc()).limit(2).offset(1).load(&mut conn)?;
    assert_eq!(page, vec![2, 3]);

    // find looks up by primary key.
    let one: String = items.find(2).select(name).first(&mut conn)?;
    assert_eq!(one, "b");

    // count is shorthand for select(count_star()).
    let n: i64 = items.count().get_result(&mut conn)?;
    assert_eq!(n, 3);
    Ok(())
}
```

**When to use it:** this is the everyday surface. The one ordering rule to
remember is that `group_by` must appear before `select`, and `select` overrides
any earlier `select` rather than adding to it. `find` is `filter(pk.eq(..))`
with less typing and is the clearest way to express a lookup by key.

#### `into_boxed`, for a query whose shape varies

Each DSL method changes the query's *type*, so an `if` that adds a filter does
not type-check. `into_boxed` erases the type so branches can diverge.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    items (id) { id -> Integer, name -> Text, qty -> Integer }
}

fn search(conn: &mut SqliteConnection, min_qty: Option<i32>, name_like: Option<&str>)
    -> QueryResult<Vec<String>>
{
    use self::items::dsl::*;

    let mut q = items.select(name).into_boxed();
    if let Some(m) = min_qty {
        q = q.filter(qty.ge(m));
    }
    if let Some(pat) = name_like {
        q = q.filter(name.like(format!("{pat}%")));
    }
    q.order(id.asc()).load(conn)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table items (id integer primary key, name text not null, qty integer not null)")
        .execute(&mut conn)?;
    diesel::sql_query("insert into items values (1,'apple',5),(2,'banana',1),(3,'avocado',9)")
        .execute(&mut conn)?;

    assert_eq!(search(&mut conn, None, None)?.len(), 3);
    assert_eq!(search(&mut conn, Some(5), None)?, vec!["apple".to_string(), "avocado".to_string()]);
    assert_eq!(search(&mut conn, Some(5), Some("av"))?, vec!["avocado".to_string()]);
    Ok(())
}
```

**When to use it:** any search endpoint with optional filters, which is the
first real-world query that defeats the plain DSL. The cost is a boxed query and
the loss of some compile-time checking at the boundary; everything inside the
branches is still typed. It is also the only practical way to return a query
from a function without writing an unspeakable return type.

#### `debug_query`

Renders a query as the SQL it will send, with its bind values, without running
it.

```
use diesel::prelude::*;

diesel::table! {
    items (id) { id -> Integer, name -> Text }
}

fn main() {
    use self::items::dsl::*;

    let q = items.filter(name.eq("x")).select(name);
    let sql = diesel::debug_query::<diesel::sqlite::Sqlite, _>(&q).to_string();
    assert_eq!(
        sql,
        "SELECT `items`.`name` FROM `items` WHERE (`items`.`name` = ?) -- binds: [\"x\"]"
    );

    // The backend is a type parameter, so the same query renders per dialect.
    assert!(diesel::debug_query::<diesel::sqlite::Sqlite, _>(&items.select(id))
        .to_string()
        .starts_with("SELECT"));
}
```

**When to use it:** whenever you want to know what the DSL actually produced —
reviewing a query in a code review, pasting it into `EXPLAIN`, or working out
why an index is not being used. It answers the main objection to query
builders, which is that you cannot see the SQL.

### Running queries

#### `load`, `first`, `get_result` and `execute`

Four terminal methods with different cardinalities, and a `NotFound` you will
meet early.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    items (id) { id -> Integer, name -> Text }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table items (id integer primary key, name text not null)")
        .execute(&mut conn)?;
    diesel::sql_query("insert into items values (1,'a'),(2,'b')").execute(&mut conn)?;

    use self::items::dsl::*;

    // load: every row.
    let all: Vec<String> = items.select(name).order(id.asc()).load(&mut conn)?;
    assert_eq!(all, vec!["a".to_string(), "b".to_string()]);

    // first: limit(1) + get_result.
    let one: String = items.select(name).order(id.asc()).first(&mut conn)?;
    assert_eq!(one, "a");

    // get_result: exactly one, or NotFound.
    let err = items.filter(id.eq(99)).select(name).first::<String>(&mut conn).unwrap_err();
    assert!(matches!(err, diesel::result::Error::NotFound));
    assert_eq!(err.to_string(), "Record not found");

    // optional() is the idiomatic way to say "it might not be there".
    let maybe: Option<String> =
        items.filter(id.eq(99)).select(name).first(&mut conn).optional()?;
    assert_eq!(maybe, None);

    // execute: a row count, for statements you are not reading back.
    let n = diesel::delete(items.filter(id.eq(1))).execute(&mut conn)?;
    assert_eq!(n, 1);
    Ok(())
}
```

**When to use it:** `load` for sets, `first` for "the one I expect", and
`.optional()` on top of either whenever absence is normal — it comes from
`OptionalExtension` in the prelude and is the single most useful small thing in
this crate. Note `get_result` on an insert or update implicitly adds
`RETURNING *` unless you gave an explicit `returning`.

### Writing

#### `insert_into`, `values` and `returning`

Inserts take an `Insertable`, one or many, and can hand the row back.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    items (id) { id -> Integer, name -> Text }
}

#[derive(Insertable)]
#[diesel(table_name = items)]
struct NewItem<'a> {
    name: &'a str,
}

#[derive(Debug, Queryable, Selectable, PartialEq)]
#[diesel(table_name = items)]
struct Item {
    id: i32,
    name: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table items (id integer primary key autoincrement, name text not null)")
        .execute(&mut conn)?;

    // One row, returned. RETURNING on SQLite needs the
    // returning_clauses_for_sqlite_3_35 feature.
    let created: Item = diesel::insert_into(items::table)
        .values(&NewItem { name: "first" })
        .returning(Item::as_returning())
        .get_result(&mut conn)?;
    assert_eq!(created, Item { id: 1, name: "first".into() });

    // Many rows in one statement.
    let n = diesel::insert_into(items::table)
        .values(&vec![NewItem { name: "second" }, NewItem { name: "third" }])
        .execute(&mut conn)?;
    assert_eq!(n, 2);

    // insert_or_ignore_into and replace_into cover the conflict cases.
    diesel::insert_or_ignore_into(items::table)
        .values(&NewItem { name: "fourth" })
        .execute(&mut conn)?;

    let total: i64 = items::table.count().get_result(&mut conn)?;
    assert_eq!(total, 4);
    Ok(())
}
```

**When to use it:** always pass a slice or `Vec` when inserting more than one
row — it becomes a single multi-row `INSERT` rather than a statement each.
`returning` is how you learn a generated primary key; on Postgres it is native,
and on SQLite it needs the `returning_clauses_for_sqlite_3_35` feature and
SQLite 3.35 or newer. For upserts, the `diesel::upsert` module has
`on_conflict`.

#### `update`, `set` and `delete`

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    items (id) { id -> Integer, name -> Text, qty -> Integer }
}

#[derive(AsChangeset)]
#[diesel(table_name = items)]
struct Patch<'a> {
    name: Option<&'a str>,
    qty: Option<i32>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table items (id integer primary key, name text not null, qty integer not null)")
        .execute(&mut conn)?;
    diesel::sql_query("insert into items values (1,'a',1),(2,'b',2)").execute(&mut conn)?;

    use self::items::dsl::*;

    // A single column.
    assert_eq!(diesel::update(items.find(1)).set(qty.eq(10)).execute(&mut conn)?, 1);

    // Several, through a changeset. A None field is left out of SET entirely,
    // which is how you get partial updates.
    let n = diesel::update(items.find(2))
        .set(&Patch { name: Some("bee"), qty: None })
        .execute(&mut conn)?;
    assert_eq!(n, 1);
    let row: (String, i32) = items.find(2).select((name, qty)).first(&mut conn)?;
    assert_eq!(row, ("bee".to_string(), 2)); // <- qty untouched

    // An expression on the right-hand side, not just a literal.
    diesel::update(items.find(1)).set(qty.eq(qty + 5)).execute(&mut conn)?;
    let after: i32 = items.find(1).select(qty).first(&mut conn)?;
    assert_eq!(after, 15);

    // Delete takes the same filtered query. Item 2 still has qty 2, because
    // the changeset above left it alone.
    assert_eq!(diesel::delete(items.filter(qty.lt(5))).execute(&mut conn)?, 1);
    assert_eq!(diesel::delete(items).execute(&mut conn)?, 1);
    Ok(())
}
```

**When to use it:** note that `update(items)` with no filter updates every row,
and diesel will let you — there is no accidental-full-table guard, so filter
first. The `qty.eq(qty + 5)` form is worth knowing because it does the
arithmetic in the database rather than read-modify-write, which is both faster
and race-free.

### Transactions

#### `transaction`

Closure-based: return `Ok` and it commits, return `Err` and it rolls back.

```
use diesel::prelude::*;
use diesel::result::Error;
use diesel::sqlite::SqliteConnection;

diesel::table! {
    items (id) { id -> Integer, name -> Text }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table items (id integer primary key, name text not null)")
        .execute(&mut conn)?;

    use self::items::dsl::*;

    // Ok commits.
    conn.transaction::<_, Error, _>(|conn| {
        diesel::sql_query("insert into items values (1,'kept')").execute(conn)?;
        Ok(())
    })?;

    // Err rolls back, and the error you returned comes back out.
    let outcome: Result<(), Error> = conn.transaction(|conn| {
        diesel::sql_query("insert into items values (2,'gone')").execute(conn)?;
        Err(Error::RollbackTransaction)
    });
    assert!(matches!(outcome, Err(Error::RollbackTransaction)));
    assert_eq!(
        outcome.unwrap_err().to_string(),
        "You have asked diesel to rollback the transaction"
    );

    let names: Vec<String> = items.select(name).load(&mut conn)?;
    assert_eq!(names, vec!["kept".to_string()]);
    Ok(())
}
```

**When to use it:** for every multi-statement write. `Error::RollbackTransaction`
is the way to abort deliberately without inventing a failure — it rolls back and
is returned to you, so you can distinguish it from a real error. A nested
`transaction` call becomes a savepoint rather than a second transaction, so
helper functions that each open one compose correctly. For tests,
`test_transaction` runs a closure and never commits.

### Raw SQL

#### `sql_query` and `QueryableByName`

When the DSL cannot express it — a window function, a CTE, a database-specific
construct — drop to SQL. The result needs a struct annotated with SQL types,
because there is no schema to infer from.

```
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

#[derive(Debug, QueryableByName, PartialEq)]
struct Row {
    #[diesel(sql_type = diesel::sql_types::Integer)]
    n: i32,
    #[diesel(sql_type = diesel::sql_types::Text)]
    label: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;

    // Columns are matched by NAME here, not by position.
    let rows: Vec<Row> = diesel::sql_query("select 7 as n, 'seven' as label").load(&mut conn)?;
    assert_eq!(rows, vec![Row { n: 7, label: "seven".into() }]);

    // Parameters are bound with an explicit SQL type.
    let bound: Vec<Row> = diesel::sql_query("select ? as n, ? as label")
        .bind::<diesel::sql_types::Integer, _>(3)
        .bind::<diesel::sql_types::Text, _>("three")
        .load(&mut conn)?;
    assert_eq!(bound, vec![Row { n: 3, label: "three".into() }]);

    // execute for statements with no result -- this is how the DDL in these
    // examples is run.
    diesel::sql_query("create table t (x integer)").execute(&mut conn)?;
    Ok(())
}
```

**When to use it:** for the handful of queries the DSL cannot reach, and for
DDL. Note what you give up: `sql_query` is a string, so none of diesel's
checking applies to it — it is exactly the situation [`sqlx`](sqlx.md) is built
for. Keep raw queries few and name their columns with `as`, since matching is
by name.

### Errors

#### `Error::NotFound` and `DatabaseError`

```
use diesel::prelude::*;
use diesel::result::{DatabaseErrorKind, Error};
use diesel::sqlite::SqliteConnection;

diesel::table! {
    items (id) { id -> Integer, name -> Text }
}

#[derive(Insertable)]
#[diesel(table_name = items)]
struct NewItem<'a> { name: &'a str }

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut conn = SqliteConnection::establish(":memory:")?;
    diesel::sql_query("create table items (id integer primary key autoincrement, name text not null unique)")
        .execute(&mut conn)?;
    diesel::insert_into(items::table).values(&NewItem { name: "taken" }).execute(&mut conn)?;

    let err = diesel::insert_into(items::table)
        .values(&NewItem { name: "taken" })
        .execute(&mut conn)
        .unwrap_err();

    // The kind is classified for you, portably.
    match &err {
        Error::DatabaseError(DatabaseErrorKind::UniqueViolation, info) => {
            assert_eq!(info.message(), "UNIQUE constraint failed: items.name");
            // SQLite leaves these empty; Postgres fills them in.
            assert_eq!(info.constraint_name(), None);
            assert_eq!(info.table_name(), None);
        }
        other => panic!("expected a unique violation, got {other:?}"),
    }

    // Display is the database's own message.
    assert_eq!(err.to_string(), "UNIQUE constraint failed: items.name");
    Ok(())
}
```

**When to use it:** match `DatabaseErrorKind` for retry-or-report decisions —
`UniqueViolation`, `ForeignKeyViolation`, `NotNullViolation`,
`CheckViolation` and `SerializationFailure` are all distinguished. As with
[`sqlx`](sqlx.md), the classification is portable but the constraint and table
names are not: on SQLite they are `None`.

### Migrations

#### `diesel_migrations` and `embed_migrations!`

Migrations are `up.sql`/`down.sql` pairs managed by the CLI, and
`embed_migrations!` bakes them into the binary so a deploy carries its own
schema changes.

```
// no-compile
// embed_migrations! reads ./migrations at compile time, so this cannot build
// without that directory present.
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};

pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!("./migrations");

// Note the error type: run_pending_migrations returns
// Box<dyn Error + Send + Sync>, which will not `?` into a plain Box<dyn Error>.
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use diesel::prelude::*;
    let mut conn = diesel::sqlite::SqliteConnection::establish(":memory:")?;

    // Returns the versions it applied -- e.g. ["20260101000000"] for a
    // migrations/2026-01-01-000000_init/ directory. Bookkeeping lives in a
    // __diesel_schema_migrations table, so a second call applies nothing.
    let applied = conn.run_pending_migrations(MIGRATIONS)?;
    assert_eq!(applied.len(), 1);
    assert_eq!(conn.run_pending_migrations(MIGRATIONS)?.len(), 0);
    Ok(())
}
```

**When to use it:** run them at process start so the application cannot serve
against an unmigrated schema. The CLI is the other half: `diesel migration
generate <name>` scaffolds the pair, `diesel migration run` applies them and
regenerates `src/schema.rs`, and `diesel migration redo` checks that your
`down.sql` actually reverses `up.sql`. 2.4.0 fixed a real annoyance here —
`embed_migrations!` used to make the crate's hash depend on the directory it was
built in, which defeated caching.
