<!-- The Versions section's prose. Newest release first. Each entry is a
     summary, not a copy of RELEASES.md: the point is to say which changes
     affect code someone is writing today, and which can break code that
     already compiles. -->

Rust ships a stable release every six weeks, and most of them are quiet. A few
are not. This page records what each release changed in the language since this
reference began, so that a page here saying "this is how you write it" can be
read against the version you are actually running.

The baseline is **1.97.1**, which was the current stable release when this
project started on 18 July 2026. 1.96 is listed too, because it is the release
the wiki's examples were checked against until the move to 1.100.

Every example on this site is expected to compile on current stable. Where a
release made something newly possible, the entry below says so rather than
quietly rewriting history — a reader on an older toolchain needs to know which
line is the one their compiler will reject.

## 1.100

Released 12 November 2026. 1.100.1 followed on 27 November with a single
library fix for types that were not being inferred as implementing `Iterator`.

This is the largest release in the range, and the one most likely to touch
existing code.

### Language

- **The never type, `!`, is stable.** It had been usable in return position for
  years; it is now a type you can write generally.
- **`extern "custom"` is stable**, for functions whose calling convention Rust
  does not model at all — interrupt handlers and the like, callable only from
  assembly.
- **Custom allocators are stable.** `std::alloc::Allocator`, `Global`, `System`
  and the `_in` constructors (`Box::new_in`, `Vec::with_capacity_in`) are no
  longer nightly-only.
- `repr(align)` on a field inside a `repr(packed)` type was an error; it is now
  the deny-by-default `aligned_fields_in_packed` lint.
- New lint against repeating `#[repr(..)]` on one item.
- `dropping_references`, `dropping_copy_types` and `undropped_manually_drops`
  now also catch `drop_in_place`.

### Worth reaching for

`str::trim_prefix` and `trim_suffix` are the quiet highlight. They return
`&str` and do nothing when the affix is absent, which replaces the
`strip_prefix(..).unwrap_or(s)` dance that appears in nearly every
string-munging function:

```
fn main() {
    assert_eq!("v1.100.1".trim_prefix("v"), "1.100.1");
    assert_eq!("v1.100.1".trim_prefix("x"), "v1.100.1"); // absent: unchanged
    assert_eq!("report.md".trim_suffix(".md"), "report");

    // `[T]` and `Path` got the same pair.
    assert_eq!([1, 2, 3].trim_prefix(&[1][..]), &[2, 3]);
}
```

Also newly stable: `Vec::from_fn`, `bool::toggle`, `Box::take`, `Box::map`,
`Rc::map`, `Arc::map`, `core::mem::DropGuard`, `UnsafeCell::replace`,
`str::trim_prefix`/`trim_suffix` as above, and `Default for std::sync::Once`.

```
fn main() {
    let squares: Vec<usize> = Vec::from_fn(4, |i| i * i);
    assert_eq!(squares, vec![0, 1, 4, 9]);

    let mut enabled = false;
    enabled.toggle();
    assert!(enabled);
}
```

### May break code that already compiles

- **`Infallible` is now a type alias for `!`.** Code that treated them as
  distinct types — a trait impl for each, say — will now see a conflict.
- **Never type fallback is `!` on all editions**, not just the newer ones.
- **`box` patterns are no longer syntactically allowed.** They were never
  stable, but the grammar used to accept and then reject them; now the parser
  refuses outright. See [the `box` keyword](../syntax/keywords/box.md).
- **Closures capture variables used in `if let` more precisely**, which can
  produce new borrow errors in code that compiled before.
- Dyn-compatibility of trait objects is checked in more places.
- `Iterator::min`/`max`/`_by_key` changed which `Ord` methods they call. No
  effect on well-behaved types; a type whose `Ord` and `PartialOrd` disagree
  may now order differently.
- `str::escape_debug` always escapes grapheme extenders.
- `let`-else now respects `macro_rules` `expr` metavariable grouping.
- Some `Box` impls were generalised over allocators, which can surface new type
  inference errors.
- std moved to Unicode 18.0.0.
- On x86 softfloat targets, enabling SSE or AVX is now an error, and on ARM a
  `-Ctarget-feature` or `-Ctarget-cpu` value that changes the ABI is a hard
  error. ARMv7-A hardfloat targets from 1.94 to 1.100 wrongly required
  VFPv3-D32; the fix can be worked around with `-Ctarget-feature=+d32`.

### Cargo

A `[lints.cargo]` table and Cargo's own lint system arrived, including
`cargo::unused_dependencies`. More consequentially, Cargo gained a **minimum
publish age** (dependency cooldowns): versions newer than the threshold are
ignored unless they are already in `Cargo.lock`. `cargo install` now uses the
lockfile inside the `.crate` by default, which makes `--locked` a no-op.

## 1.99

Released 1 October 2026; 1.99.1 on 15 October with three fixes.

### Language

- **C-variadic function definitions are stable** — you can now *define*
  `extern "C"` functions taking `...`, not only call them. Defining one with
  `#[unsafe(naked)]` is stable too.
- **`#[my_macro] mod foo;` is stable**: an attribute or derive macro body may
  contain an outlined module declaration.
- 128-bit integers can be passed through vector registers with `asm!` on x86.
- New allow-by-default `raw_borrows_via_references` lint, for references that
  immediately decay into raw borrows.
- `unconditional_panic` now catches calls where a `chunks` or `windows` size is
  zero.
- The contents of an `UnsafeCell` are guaranteed accessible without going
  through `get`.
- Documented that an allocation may grow in place, and that none may shrink.

### Worth reaching for

`Vec::into_parts` and `Vec::from_parts` replace the `from_raw_parts` juggling
when you need to hand a buffer across an FFI boundary and get it back.
`std::fs::set_times` and `set_times_nofollow` finally make file timestamps
settable from std. `VecDeque::retain_back`, `Box::into_non_null`,
`String::from_utf8_lossy_owned` and `<LocalKey<Cell<T>>>::update` also landed.

### May break code that already compiles

- **The legacy integral modules are fully deprecated** — `std::i32::MAX` should
  be `i32::MAX`. This is the one most likely to light up an older codebase.
- `no_mangle_generic_items` is a hard error.
- References to `extern` statics are no longer promoted.
- Inferred types of `let` patterns must typecheck.
- `#[repr(simd)]` on a macro invocation, which stable accidentally allowed, is
  rejected.
- Anonymous lifetimes in associated const types are inferred as `'static`.
- `semicolon_in_expressions_from_macros` now fires for macros from other
  crates, under its own lint name.
- Attributes that apply to nothing are an error inside doc-comment code blocks.
- `RangeInclusive` iteration was optimised, so `start()` and `end()` on an
  exhausted range may report different values than before.
- Cargo disables incremental compilation by default in CI, detected via the
  `CI` environment variable.

## 1.98

Released 20 August 2026; 1.98.1 on 3 September with one miscompilation fix.

### Language

- `&mut` can be shortened when unsize-coercing, even in invariant positions —
  `Cell<&'long mut i32>` to `Cell<&'short mut dyn Send>` now works.
- New deny-by-default `invalid_runtime_symbol_definitions` and warn-by-default
  `suspicious_runtime_symbol_definitions` lints, aimed at code that defines
  core runtime symbols such as `memcmp`, `memset` or `strlen`. The set was
  widened in 1.99 to include POSIX symbols.
- New warn-by-default `c_void_returns` lint for `core::ffi::c_void` in return
  position.
- `{core,std}::derive` became explicitly stable; it had been stable
  unintentionally since 1.96.

### Worth reaching for

`bool::ok_or` and `ok_or_else` turn a condition into a `Result` for use with
`?`, which removes a small `if !cond { return Err(..) }` from a lot of
functions. Note the success type is `()` — it is a guard, not a map:

```
fn main() {
    assert_eq!(true.ok_or("missing"), Ok(()));
    assert_eq!(false.ok_or("missing"), Err("missing"));
}
```

Also stable: `str::substr_range` and `[T]::subslice_range`;
`String::from_utf16le`, `from_utf16be` and their lossy forms; the algebraic
float operations (`f64::algebraic_add` and friends) for when you want the
optimiser to reassociate; `Option::map_or_default` and `Result::map_or_default`;
`Path::is_empty` and `PathBuf::into_string`; `core::fmt::NumBuffer` with
`<{integer}>::format_into` for allocation-free integer formatting.

```
fn main() {
    assert_eq!(String::from_utf16le(&[0x68, 0x00, 0x69, 0x00]).unwrap(), "hi");

    // substr_range answers "where did this slice come from", by address.
    // Note the return type: it is the `core::range::Range` stabilised in
    // 1.96, NOT the `a..b` you get from a range literal, so comparing
    // against `6..11` does not type-check without a conversion.
    let s = "hello world";
    let word = &s[6..];
    assert_eq!(s.substr_range(word), Some((6..11).into()));

    let found: std::ops::Range<usize> = s.substr_range(word).unwrap().into();
    assert_eq!(found, 6..11);
}
```

### May break code that already compiles

- **`repr(transparent)` tightened**: a `repr(C)` type, a type with private
  fields, and a `#[non_exhaustive]` type no longer count as having a trivial
  layout.
- **`Send` and `Sync` are no longer implemented for `std::env::Vars` and
  `VarsOs`.**
- Where-bounds written `Type = Type` or `Type == Type` are no longer
  syntactically allowed.
- More ambiguous imports are errors, and some `ambiguous_glob_imports` cases
  became hard errors.
- Fully elided lifetime bounds on trait object types may resolve differently,
  or be rejected, in niche cases.
- `transmute` size checks were corrected where `repr` attributes are involved.
- `derive(PartialOrd)` gained a fast path when `Ord` is also derived; a type
  whose two impls disagree may behave differently.
- More characters are escaped when printing strings and chars.
- `assert_eq!` and `assert_ne!` now get a temporary scope.
- The `unsafe_code` lint is emitted for all unsafe attributes.

## 1.97

Released 9 July 2026; **1.97.1 on 16 July 2026 is this wiki's baseline** — the
stable release current when the project started two days later.

### Language

- `Result<T, Uninhabited>` and `ControlFlow<Uninhabited, T>` are treated as `T`
  for the `must_use` lint.
- New allow-by-default `dead_code_pub_in_binary` lint, for `pub` items that are
  unused inside a binary crate.
- `cfg(target_has_atomic_primitive_alignment)` stabilised.
- Trailing `self` in imports is allowed in more cases.

### Worth reaching for

A set of bit-manipulation methods on the integer types and on `NonZero`:
`isolate_highest_one`, `isolate_lowest_one`, `highest_one`, `lowest_one` and
`bit_width`. They replace the hand-rolled shift-and-mask idioms that are easy
to get wrong at the edges.

```
fn main() {
    let x: u32 = 0b1011_0000;
    assert_eq!(x.isolate_highest_one(), 0b1000_0000);
    assert_eq!(x.isolate_lowest_one(), 0b0001_0000);
    assert_eq!(x.bit_width(), 8);
    assert_eq!(0u32.bit_width(), 0);
}
```

### May break code that already compiles

- **Rust uses the v0 symbol mangling scheme by default.** Older debuggers and
  profilers may fail to demangle, and the text of a backtrace can change. This
  is the change most likely to surprise someone reading a crash report.
- **`pin!` no longer allows deref coercions.** `pin!(x)` where `x: &mut T` now
  always yields `Pin<&mut &mut T>`. The coercion had been allowed in error
  since 1.88.
- **`std::char` constants and functions are deprecated.** Hidden `f64` methods
  that had been deprecated since 1.0 were removed outright.
- Linker output is warned on by default.
- Generic arguments on module path segments are forbidden, even where the
  module re-exports a generic enum variant.
- Tuple index shorthands in struct patterns are rejected syntactically.
- `export_name` with an empty name, and an invalid Mach-O `link_section`, are
  errors; `link_name` and `link(name)` parameters are validated.
- Future-compatibility warning when relying on `f32: From<{float}>` to
  constrain `{float}`.
- On Windows, a write after the write side is shut down returns `BrokenPipe`
  rather than `Other`.

### Cargo

`build.warnings` controls how warnings from local packages are treated, and
`resolver.lockfile-path` moves the lockfile. `-m` is now shorthand for
`--manifest-path`.

## 1.96

Released 28 May 2026; 1.96.1 on 30 June with Cargo and miscompilation fixes.

Listed for completeness: this is the release the wiki's examples were checked
against from the beginning until the move to 1.100, so anything stabilised here
has been safe to use on these pages all along.

### Language

- An `expr` metavariable may be passed to `cfg`.
- Never types are always coerced in tuple expressions.
- Constants of type `ManuallyDrop` are allowed as patterns again, fixing a
  1.94 regression.
- s390x vector registers are supported in inline assembly.

### Worth reaching for

`assert_matches!` and `debug_assert_matches!` — a pattern assertion with an
optional guard, which is far more direct than `assert!(matches!(..))` when the
failure message matters. It is a macro at the root of `std`:

```
fn main() {
    let x: Option<i32> = Some(3);
    std::assert_matches!(x, Some(n) if n > 2);
}
```

The `core::range` types (`Range`, `RangeFrom`, `RangeToInclusive` and their
iterators) also became stable here, along with `From<T>` for
`AssertUnwindSafe<T>`, `LazyCell<T, F>` and `LazyLock<T, F>`.

`core::range::Range` is worth a second look, because it is **not** the type a
`a..b` literal produces — that is still `core::ops::Range`. The two convert
both ways with `From`, and the new one is starting to appear in std's own
signatures: `str::substr_range` in 1.98 returns it, which is a type error away
from the range you expected.

```
fn main() {
    let new: std::range::Range<usize> = (2..5).into();
    assert_eq!(new.start, 2);
    assert_eq!(new.end, 5);

    let classic: std::ops::Range<usize> = new.into();
    assert_eq!(classic, 2..5);
}
```

### May break code that already compiles

- Importing a struct with `use S::{self as Other}` is no longer permitted.
- Return-position `impl Trait` in traits with too-private types is an error.
- `uninhabited_static` is deny-by-default and reported in dependencies.
- Unsize coercion into `Pin<Foo>` is refused when `Foo` does not implement
  `Deref`.
- With a repeated `export_name`, `link_name` or `link_section`, the first wins.
- Const generic arguments are type-checked in more positions.
- The layout of `#[repr(Int)]` enums changed in edge cases involving
  uninhabited zero-sized fields.
- `BTreeMap::append` was optimised and may now panic for a type whose `Ord` is
  inconsistent.
- `-Csoft-float` was removed, and the minimum external LLVM is now 21.

## Editions

No new edition was stabilised or announced across any of these releases. The
most recent is Rust 2024; see
[the edition system](../concepts/philosophy-principles/the-edition-system.md)
for what an edition can and cannot change.
