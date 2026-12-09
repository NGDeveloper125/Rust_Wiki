<!-- The Versions section's prose. Newest release first.

     Shape, and it matters: each `##` release opens with a summary list whose
     bullets link to the `###` entry that explains them. The anchors are
     derived from the heading text by `tools/sitegen/src/versions.rs`, so a
     new entry gets its anchor by being written; renaming a heading without
     fixing the bullet that points at it makes the build warn.

     Every fenced example here is checked on current stable, and the ones
     claiming "new in release X" are also checked on the release before, so
     that the attribution is proven rather than asserted. -->

The baseline is **1.97.1**, the stable release current when this project
started on 18 July 2026. 1.96 is included because it is the release the wiki's
examples were checked against until the move to 1.100.

## 1.100

Released 12 November 2026; 1.100.1 on 27 November with one library fix. This is
the largest release in the range and the one most likely to touch existing code.

**New**

- [The never type is stable](#the-never-type-is-stable) — `!` is a type you can write anywhere, not just in return position
- [Custom allocators are stable](#custom-allocators-are-stable) — `Box::new_in`, `Vec::with_capacity_in`, `std::alloc::Allocator`
- [`str::trim_prefix` and `trim_suffix`](#str-trim-prefix-and-trim-suffix) — strip an affix if present, leave the string alone if not
- [`Vec::from_fn` and `bool::toggle`](#vec-from-fn-and-bool-toggle) — two very small additions that come up constantly
- [`Box::take` and the smart-pointer `map` family](#box-take-and-the-smart-pointer-map-family) — move a value out and keep the allocation
- [`DropGuard` runs cleanup on scope exit](#dropguard-runs-cleanup-on-scope-exit) — no more hand-written guard type
- [Cargo: dependency cooldowns and `[lints.cargo]`](#cargo-dependency-cooldowns-and-lints-cargo) — ignore releases newer than a threshold

**May break code that already compiles**

- [`Infallible` is now `!`](#infallible-is-now-the-never-type) — two names for one type, so two impls collide
- [`box` patterns are gone](#box-patterns-are-gone) — the parser refuses them outright
- [Also in 1.100](#also-in-1-100) — closure capture, dyn-compatibility, `Iterator::min`/`max`, target features

### The never type is stable

`!` had been usable in return position for years, which made it easy to forget
it was not a type you could otherwise name. Now it is, and the practical use is
marking a type parameter as unreachable: a `Result<T, !>` is one that cannot
fail, and the compiler knows it.

```
fn main() {
    let empty: Option<!> = None;
    assert!(empty.is_none());

    // The error variant is uninhabited, so there is no `Err` to handle --
    // which makes this `let` irrefutable.
    let ok: Result<i32, !> = Ok(7);
    let Ok(n) = ok;
    assert_eq!(n, 7);
}
```

### Custom allocators are stable

`std::alloc::Allocator` and the `_in` constructors leave nightly. The two
provided allocators are `Global` (what every collection uses by default) and
`System` (the platform allocator, which is the same thing unless a
`#[global_allocator]` has replaced it).

```
use std::alloc::{Global, System};

fn main() {
    let b = Box::new_in(7u32, System);
    assert_eq!(*b, 7);

    let mut v: Vec<u8> = Vec::with_capacity_in(16, Global);
    v.push(1);
    assert!(v.capacity() >= 16);
}
```

### `str::trim_prefix` and `trim_suffix`

The quiet highlight of the release. They return `&str` and do nothing when the
affix is absent, which replaces the `strip_prefix(..).unwrap_or(s)` dance that
turns up in nearly every string-munging function. `[T]` and `Path` got the same
pair.

```
fn main() {
    assert_eq!("v1.100.1".trim_prefix("v"), "1.100.1");
    assert_eq!("v1.100.1".trim_prefix("x"), "v1.100.1"); // absent: unchanged
    assert_eq!("report.md".trim_suffix(".md"), "report");

    assert_eq!([1, 2, 3].trim_prefix(&[1][..]), &[2, 3]);
}
```

The distinction from `strip_prefix` is the return type, and it is the whole
point: `strip_prefix` gives an `Option` because it reports whether the affix
was there, while `trim_prefix` is for when you do not care.

### `Vec::from_fn` and `bool::toggle`

`Vec::from_fn` is the allocating counterpart to `array::from_fn` — a length and
a closure over the index, with no `(0..n).map(..).collect()` in between.
`bool::toggle` flips a `bool` in place, which reads better than `x = !x` when
`x` is a long field path.

```
fn main() {
    let squares: Vec<usize> = Vec::from_fn(4, |i| i * i);
    assert_eq!(squares, vec![0, 1, 4, 9]);

    let mut enabled = false;
    enabled.toggle();
    assert!(enabled);
}
```

### `Box::take` and the smart-pointer `map` family

`Box::map` applies a function to the contents and hands back a `Box` of the
result. `Box::take` moves the value out and gives you *both* the value and the
now-uninitialised allocation, so a hot loop can reuse one heap block instead of
freeing and allocating again — note the tuple, which is the part people get
wrong on first use. `Rc::map` and `Arc::map` exist too.

```
fn main() {
    let b = Box::new(String::from("hi"));
    let n: Box<usize> = Box::map(b, |s| s.len());
    assert_eq!(*n, 2);

    // `take` returns (value, spare allocation) -- not just the value.
    let (value, spare) = Box::take(Box::new(41u32));
    assert_eq!(value, 41);
    let reused: Box<u32> = Box::write(spare, 42);
    assert_eq!(*reused, 42);
}
```

### `DropGuard` runs cleanup on scope exit

`core::mem::DropGuard` pairs a value with a closure that runs when the guard is
dropped. It replaces the one-off `struct Guard(..); impl Drop for Guard` that
every codebase grows a few of, and it is the right tool when the cleanup has to
happen on a panic as well as a normal return.

```
use std::mem::DropGuard;

fn main() {
    let mut log: Vec<&str> = Vec::new();
    {
        let _g = DropGuard::new(&mut log, |l| l.push("cleaned"));
    } // closure runs here, panic or not
    assert_eq!(log, vec!["cleaned"]);
}
```

### Cargo: dependency cooldowns and `[lints.cargo]`

The consequential one is the **minimum publish age**: versions newer than the
threshold are ignored during resolution unless they are already in
`Cargo.lock`. It is a supply-chain measure — a malicious release has to survive
the cooldown before your build will pick it up. Set it globally or per registry.

Cargo also gained its own lint table. `unused_dependencies` is the one worth
turning on, and note the underscores: the hyphenated spelling is reported as an
unknown lint.

```
// .cargo/config.toml
//
//   [registry]
//   global-min-publish-age = "7 days"
//
//   [registries.crates-io]
//   min-publish-age = "3 days"
//
// Cargo.toml
//
//   [lints.cargo]
//   unused_dependencies = "warn"
//
// warning: unused dependency `serde`
//  --> Cargo.toml:6:1
//   = note: `cargo::unused_dependencies` is set to `warn` in `[lints]`
```

`cargo install` now reads the lockfile inside the `.crate` by default, which
makes `--locked` a no-op there.

### `Infallible` is now the never type

`std::convert::Infallible` was a separate uninhabited enum; it is now a type
alias for `!`. Code that treated them as two types — a trait impl for each, say
— stops compiling, because the second impl is a duplicate of the first.

```
use std::convert::Infallible;

trait Tag {
    fn tag() -> &'static str;
}

impl Tag for Infallible {
    fn tag() -> &'static str {
        "uninhabited"
    }
}

// A second impl is now a conflict, not a second type:
//   impl Tag for ! { .. }
//   error[E0119]: conflicting implementations of trait `Tag` for type `!`

fn main() {
    // The proof: the impl above answers for `!`.
    assert_eq!(<! as Tag>::tag(), "uninhabited");
}
```

Related, and a quieter source of surprises: never type fallback is `!` on all
editions now, not only the newer ones.

### `box` patterns are gone

`box` patterns were never stable, but the grammar used to accept them and then
reject them with a feature-gate error. From 1.100 the parser refuses outright,
so the message changes and the suggestion to enable a feature disappears.

```
// let box inner = boxed;
//
// On 1.99 and earlier:
//   error[E0658]: box pattern syntax is experimental
//
// On 1.100 and later:
//   error: `box` patterns have been removed (feature `box_patterns`)
```

See [the `box` keyword](../syntax/keywords/box.md) for what to write instead.

### Also in 1.100

New in the language: `extern "custom"`, for functions whose calling convention
Rust does not model at all — interrupt handlers, callable only from assembly.
`repr(align)` on a field inside a `repr(packed)` type is now the deny-by-default
`aligned_fields_in_packed` lint rather than an error, there is a new lint
against repeating `#[repr(..)]` on one item, and `dropping_references`,
`dropping_copy_types` and `undropped_manually_drops` also catch
`drop_in_place`. Also stabilised: `UnsafeCell::replace` and
`Default for std::sync::Once`.

Worth checking when you upgrade:

- **Closures capture variables used in `if let` more precisely**, which can produce new borrow errors in code that compiled before.
- Dyn-compatibility of trait objects is checked in more places.
- `Iterator::min`/`max`/`_by_key` changed which `Ord` methods they call. No effect on a well-behaved type; one whose `Ord` and `PartialOrd` disagree may order differently.
- `str::escape_debug` always escapes grapheme extenders, and std moved to Unicode 18.0.0.
- `let`-else now respects `macro_rules` `expr` metavariable grouping.
- Some `Box` impls were generalised over allocators, which can surface new inference errors.
- On x86 softfloat targets, enabling SSE or AVX is an error; on ARM, a `-Ctarget-feature` or `-Ctarget-cpu` value that changes the ABI is a hard error. ARMv7-A hardfloat targets from 1.94 to 1.100 wrongly required VFPv3-D32, which can be worked around with `-Ctarget-feature=+d32`.

## 1.99

Released 1 October 2026; 1.99.1 on 15 October with three fixes.

**New**

- [Defining C-variadic functions](#defining-c-variadic-functions) — not only calling them
- [`Vec::into_parts` and `from_parts`](#vec-into-parts-and-from-parts) — hand a buffer across FFI and get it back
- [`std::fs::set_times`](#std-fs-set-times) — file timestamps are settable from std at last

**May break code that already compiles**

- [The legacy integral modules are deprecated](#the-legacy-integral-modules-are-deprecated) — `std::i32::MAX` now warns
- [Also in 1.99](#also-in-1-99) — `no_mangle_generic_items`, extern statics, CI incremental builds

### Defining C-variadic functions

Calling a `...` function has always been possible; defining one needed
nightly. The `...` parameter arrives as a `VaList`, and each `next_arg` is an
unchecked promise about what the caller actually pushed — get the type wrong
and you read the wrong bytes, which is why the whole thing is `unsafe`.
Defining one with `#[unsafe(naked)]` is stable too.

```
unsafe extern "C" fn sum(count: usize, mut args: ...) -> usize {
    let mut total = 0;
    for _ in 0..count {
        total += unsafe { args.next_arg::<usize>() };
    }
    total
}

fn main() {
    assert_eq!(unsafe { sum(3, 1usize, 2usize, 3usize) }, 6);
}
```

This exists for implementing a C API in Rust — a `printf`-shaped callback a C
library insists on. It is not a way to write variadic Rust functions; for that
the answer is still a slice or a builder.

### `Vec::into_parts` and `from_parts`

The replacement for the `into_raw_parts`/`from_raw_parts` juggling. `from_parts`
is still `unsafe`, and the contract is the strict one: the pointer, length and
capacity have to be exactly what a `Vec` handed out, from the same allocator.

```
fn main() {
    let v = vec![1u8, 2, 3];
    let (ptr, len, cap) = v.into_parts();

    // ... hand the three values to C, get them back ...

    let back = unsafe { Vec::from_parts(ptr, len, cap) };
    assert_eq!(back, vec![1u8, 2, 3]);
}
```

### `std::fs::set_times`

Setting a file's timestamps used to mean reaching for a platform crate.
`set_times` takes a `FileTimes` built from whichever of the two times you want
to change; `set_times_nofollow` is the variant that does not follow symlinks.

```
use std::fs::FileTimes;
use std::time::{Duration, SystemTime};

fn main() -> std::io::Result<()> {
    let path = std::env::temp_dir().join("versions-demo");
    std::fs::write(&path, b"x")?;

    let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    std::fs::set_times(&path, FileTimes::new().set_modified(t))?;
    assert_eq!(std::fs::metadata(&path)?.modified()?, t);

    std::fs::remove_file(&path)
}
```

### The legacy integral modules are deprecated

`std::i32::MAX` and its siblings are fully deprecated in favour of the
associated constants. This is the change most likely to light up an older
codebase, because the modules have been soft-discouraged for years and plenty
of code never moved.

```
fn main() {
    // Deprecated since 1.99 -- warns, still compiles:
    //   let hi = std::i32::MAX;
    //   let lo = std::u8::MIN;

    let hi = i32::MAX;
    let lo = u8::MIN;
    assert_eq!(hi, 2_147_483_647);
    assert_eq!(lo, 0);
}
```

### Also in 1.99

New in the language: `#[my_macro] mod foo;` — an attribute or derive macro body
may contain an outlined module declaration. 128-bit integers can be passed
through vector registers with `asm!` on x86. There is a new allow-by-default
`raw_borrows_via_references` lint for references that immediately decay into
raw borrows, `unconditional_panic` now catches a zero `chunks` or `windows`
size, the contents of an `UnsafeCell` are guaranteed accessible without going
through `get`, and it is now documented that an allocation may grow in place
and that none may shrink. Also stabilised: `VecDeque::retain_back`,
`Box::into_non_null`, `String::from_utf8_lossy_owned` and
`<LocalKey<Cell<T>>>::update`.

Worth checking when you upgrade:

- `no_mangle_generic_items` is a hard error.
- References to `extern` statics are no longer promoted.
- Inferred types of `let` patterns must typecheck.
- `#[repr(simd)]` on a macro invocation, which stable accidentally allowed, is rejected.
- Anonymous lifetimes in associated const types are inferred as `'static`.
- `semicolon_in_expressions_from_macros` now fires for macros from other crates, under its own lint name.
- Attributes that apply to nothing are an error inside doc-comment code blocks.
- `RangeInclusive` iteration was optimised, so `start()` and `end()` on an exhausted range may report different values than before — do not read bounds off a range you have drained.
- Cargo disables incremental compilation by default in CI, detected via the `CI` environment variable.

## 1.98

Released 20 August 2026; 1.98.1 on 3 September with one miscompilation fix.

**New**

- [`bool::ok_or`](#bool-ok-or) — turn a condition into something `?` can carry
- [`str::substr_range`](#str-substr-range) — where did this slice come from
- [Allocation-free integer formatting](#allocation-free-integer-formatting) — `NumBuffer` and `format_into`
- [Algebraic float operations](#algebraic-float-operations) — let the optimiser reassociate
- [UTF-16 decoding in std](#utf-16-decoding-in-std) — `String::from_utf16le` and friends
- [Smaller library additions in 1.98](#smaller-library-additions-in-1-98) — `Path::is_empty`, `PathBuf::into_string`, `map_or_default`

**May break code that already compiles**

- [`repr(transparent)` is stricter](#repr-transparent-is-stricter) — `repr(C)`, private fields and `#[non_exhaustive]` no longer count
- [`env::Vars` is no longer `Send` or `Sync`](#env-vars-is-no-longer-send-or-sync)
- [Also in 1.98](#also-in-1-98) — where-bound syntax, ambiguous imports, `derive(PartialOrd)`

### `bool::ok_or`

A guard, not a map: the success type is `()`, so this is for the
`if !cond { return Err(..) }` at the top of a function rather than for carrying
a value. With `?` it collapses to one line.

```
fn main() {
    assert_eq!(true.ok_or("missing"), Ok(()));
    assert_eq!(false.ok_or("missing"), Err("missing"));
}
```

`ok_or_else` is there too, for an error that costs something to build.

### `str::substr_range`

Answers "is this slice a piece of that string, and if so where" — by address,
not by searching for a match. Watch the return type: it is the
`core::range::Range` [stabilised in 1.96](#the-core-range-types), not the
`a..b` a range literal gives you, so a comparison needs a conversion.

```
fn main() {
    let s = "hello world";
    let word = &s[6..];

    assert_eq!(s.substr_range(word), Some((6..11).into()));

    let found: std::ops::Range<usize> = s.substr_range(word).unwrap().into();
    assert_eq!(found, 6..11);
}
```

`[T]::subslice_range` is the same thing for slices.

### Allocation-free integer formatting

`core::fmt::NumBuffer` plus `format_into` writes an integer's digits into a
stack buffer sized for the type and hands back a `&str`. The point is the
absence of a `String`: useful in a logger, a `no_std` target, or any hot path
where `to_string` is the allocation you are trying to remove.

```
use std::fmt::NumBuffer;

fn main() {
    let mut buf = NumBuffer::<u64>::new();
    assert_eq!(u64::MAX.format_into(&mut buf), "18446744073709551615");
}
```

### Algebraic float operations

`algebraic_add`, `algebraic_sub`, `algebraic_mul`, `algebraic_div` and
`algebraic_rem` permit the optimiser to reassociate and vectorise, which
ordinary float arithmetic forbids because it would change the result. Reach for
them in a reduction over a large array; do not reach for them when you need a
bit-for-bit reproducible answer, because the result is allowed to differ.

```
fn main() {
    let xs = [0.1f64, 0.2, 0.3, 0.4];

    // Associativity is now the optimiser's choice, not the source order's.
    let sum = xs.iter().copied().fold(0.0, f64::algebraic_add);
    assert!((sum - 1.0).abs() < 1e-12);

    assert_eq!(2.0f64.algebraic_mul(3.0), 6.0);
}
```

### UTF-16 decoding in std

`String::from_utf16le`, `from_utf16be` and their `_lossy` forms decode a byte
slice directly, with no `u16` intermediate. This is the Windows API case: a
`Vec<u8>` read off the wire or out of a registry value, which used to need a
chunk-and-collect step before `from_utf16` would look at it.

```
fn main() {
    // "hi" as little-endian UTF-16.
    assert_eq!(String::from_utf16le(&[0x68, 0x00, 0x69, 0x00]).unwrap(), "hi");
}
```

### Smaller library additions in 1.98

`Path::is_empty` says whether a path has any content without going through
`as_os_str`, `PathBuf::into_string` takes ownership rather than copying, and
`map_or_default` on `Option` and `Result` is `map(..).unwrap_or_default()` in
one call.

```
use std::path::{Path, PathBuf};

fn main() {
    assert!(Path::new("").is_empty());
    assert!(!Path::new("src").is_empty());

    let p = PathBuf::from("src/main.rs");
    assert_eq!(p.into_string().unwrap(), "src/main.rs");

    let some: Option<&str> = Some("abc");
    assert_eq!(some.map_or_default(|s| s.len()), 3);

    let none: Option<&str> = None;
    assert_eq!(none.map_or_default(|s| s.len()), 0); // the default, not a panic
}
```

### `repr(transparent)` is stricter

The attribute means "this type has exactly the layout of its one field", and
1.98 narrowed what counts as a field simple enough to say that about: a
`repr(C)` type, a type with private fields, and a `#[non_exhaustive]` type no
longer qualify. A newtype over a primitive — the overwhelmingly common case —
is unaffected.

```
#[repr(transparent)]
struct Meters(f64);

// Rejected from 1.98 if `Inner` is `repr(C)`, has private fields, or is
// `#[non_exhaustive]`: the wrapper can no longer promise the layout.
//   #[repr(transparent)]
//   struct Wrapper(Inner);

fn main() {
    assert_eq!(size_of::<Meters>(), size_of::<f64>());
}
```

### `env::Vars` is no longer `Send` or `Sync`

The iterators returned by `std::env::vars` and `vars_os` lost both impls, which
breaks code that moved one into a thread. The environment is process-global
mutable state, so the fix is also the better design: read it where you are and
send the result.

```
fn main() {
    // No longer compiles -- `Vars` is not `Send`:
    //   let vars = std::env::vars();
    //   std::thread::spawn(move || vars.count());

    let snapshot: Vec<(String, String)> = std::env::vars().collect();
    let handle = std::thread::spawn(move || snapshot.len());
    assert!(handle.join().unwrap() > 0);
}
```

### Also in 1.98

New in the language: `&mut` can be shortened when unsize-coercing, even in
invariant positions, so `Cell<&'long mut i32>` to `Cell<&'short mut dyn Send>`
now works. New deny-by-default `invalid_runtime_symbol_definitions` and
warn-by-default `suspicious_runtime_symbol_definitions` lints aim at code that
defines core runtime symbols such as `memcmp`, `memset` or `strlen` — the set
was widened in 1.99 to include POSIX symbols. There is also a new
warn-by-default `c_void_returns` lint for `core::ffi::c_void` in return
position, and `{core,std}::derive` became explicitly stable, having been stable
unintentionally since 1.96.

Worth checking when you upgrade:

- Where-bounds written `Type = Type` or `Type == Type` are no longer syntactically allowed.
- More ambiguous imports are errors, and some `ambiguous_glob_imports` cases became hard errors.
- Fully elided lifetime bounds on trait object types may resolve differently, or be rejected, in niche cases.
- `transmute` size checks were corrected where `repr` attributes are involved.
- `derive(PartialOrd)` gained a fast path when `Ord` is also derived; a type whose two impls disagree may behave differently.
- More characters are escaped when printing strings and chars.
- `assert_eq!` and `assert_ne!` now get a temporary scope.
- The `unsafe_code` lint is emitted for all unsafe attributes.

## 1.97

Released 9 July 2026; **1.97.1 on 16 July 2026 is this wiki's baseline**.

**New**

- [Bit-manipulation methods on the integers](#bit-manipulation-methods-on-the-integers) — `isolate_highest_one`, `bit_width` and friends

**May break code that already compiles**

- [v0 symbol mangling by default](#v0-symbol-mangling-by-default) — backtraces and debugger output change
- [`pin!` no longer deref-coerces](#pin-no-longer-deref-coerces) — a type error where there used to be a coercion
- [`std::char` constants are deprecated](#std-char-constants-are-deprecated)
- [Also in 1.97](#also-in-1-97) — module path generics, tuple index patterns, linker warnings

### Bit-manipulation methods on the integers

`isolate_highest_one`, `isolate_lowest_one`, `highest_one`, `lowest_one` and
`bit_width`, on every integer type and on `NonZero`. They replace the
shift-and-mask idioms that are easy to get wrong at the edges — `bit_width` on
zero being the classic one, which here is simply `0`.

```
fn main() {
    let x: u32 = 0b1011_0000;
    assert_eq!(x.isolate_highest_one(), 0b1000_0000);
    assert_eq!(x.isolate_lowest_one(), 0b0001_0000);
    assert_eq!(x.bit_width(), 8);
    assert_eq!(0u32.bit_width(), 0); // no special case needed
}
```

### v0 symbol mangling by default

The change most likely to surprise someone reading a crash report. v0 encodes
generic arguments and paths properly instead of hashing them, so symbols are
longer, demangle to a readable path, and are no longer what an older debugger or
profiler expects. If a tool shows raw `_R...` names, it needs updating — and
note that `-Csymbol-mangling-version=legacy` is not a way out on stable, where
it is rejected without `-Z unstable-options`.

```
// `mangle::call`, as the two schemes encode it:
//
//   legacy: _ZN6mangle4call17h<16-hex-digit hash>E
//   v0:     _RNvCs6KcHO9jlV6D_6mangle4call
//
// The v0 name carries the crate disambiguator and the path; the legacy one
// carries a hash, which is why two builds could not be compared.
```

### `pin!` no longer deref-coerces

`pin!(x)` where `x: &mut T` now always produces `Pin<&mut &mut T>`. The
coercion to `Pin<&mut T>` had been accepted in error since 1.88, so code that
relied on it gets a type error pointing at the `pin!` rather than at the
annotation that is now wrong.

```
use std::pin::Pin;

fn main() {
    let mut value = 7u32;
    let r: &mut u32 = &mut value;

    // Compiled through 1.96, rejected from 1.97:
    //   let pinned: Pin<&mut u32> = std::pin::pin!(r);
    //   error[E0308]: mismatched types -- expected `u32`, found `&mut u32`

    let pinned: Pin<&mut &mut u32> = std::pin::pin!(r);
    assert_eq!(**pinned, 7);
}
```

If you wanted `Pin<&mut u32>`, pin the value rather than the reference.

### `std::char` constants are deprecated

The free functions and constants in `std::char` are deprecated in favour of the
associated items on `char` itself. Separately, hidden `f64` methods that had
been deprecated since 1.0 were removed outright.

```
fn main() {
    // Deprecated: std::char::MAX, std::char::from_u32,
    // std::char::from_digit, std::char::REPLACEMENT_CHARACTER.

    assert_eq!(char::MAX, '\u{10ffff}');
    assert_eq!(char::from_u32(0x41), Some('A'));
    assert_eq!(char::from_digit(7, 10), Some('7'));
    assert_eq!(char::REPLACEMENT_CHARACTER, '\u{fffd}');
}
```

### Also in 1.97

New in the language: `Result<T, Uninhabited>` and `ControlFlow<Uninhabited, T>`
are treated as `T` for the `must_use` lint, there is a new allow-by-default
`dead_code_pub_in_binary` lint for `pub` items unused inside a binary crate,
`cfg(target_has_atomic_primitive_alignment)` stabilised, and trailing `self` in
imports is allowed in more cases. In Cargo, `build.warnings` controls how
warnings from local packages are treated, `resolver.lockfile-path` moves the
lockfile, and `-m` is shorthand for `--manifest-path`.

Worth checking when you upgrade:

- Linker output is warned on by default.
- Generic arguments on module path segments are forbidden, even where the module re-exports a generic enum variant.
- Tuple index shorthands in struct patterns are rejected syntactically.
- `export_name` with an empty name, and an invalid Mach-O `link_section`, are errors; `link_name` and `link(name)` parameters are validated.
- Future-compatibility warning when relying on `f32: From<{float}>` to constrain `{float}`.
- On Windows, a write after the write side is shut down returns `BrokenPipe` rather than `Other`.

## 1.96

Released 28 May 2026; 1.96.1 on 30 June with Cargo and miscompilation fixes.
This is the release the wiki's examples were checked against from the beginning
until the move to 1.100, so anything stabilised here has been safe to use on
these pages all along.

**New**

- [`assert_matches!`](#assert-matches) — assert a pattern, with an optional guard
- [The `core::range` types](#the-core-range-types) — a second `Range`, which is not the one a literal gives you

**May break code that already compiles**

- [Also in 1.96](#also-in-1-96) — `use S::{self as Other}`, `Pin` coercions, `BTreeMap::append`

### `assert_matches!`

A pattern assertion with an optional guard, far more direct than
`assert!(matches!(..))` when the failure message matters — it prints the value
that did not match. It lives at the root of `std`, not in a module.

```
fn main() {
    let x: Option<i32> = Some(3);
    std::assert_matches!(x, Some(n) if n > 2);
}
```

`debug_assert_matches!` is the debug-only form.

### The `core::range` types

`Range`, `RangeFrom`, `RangeToInclusive` and their iterators became stable here
— and `core::range::Range` is **not** the type an `a..b` literal produces, which
is still `core::ops::Range`. The two convert both ways with `From`, and the new
one is starting to appear in std's own signatures, so it is worth recognising:
[`str::substr_range`](#str-substr-range) in 1.98 returns it, one type error away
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

`From<T>` for `AssertUnwindSafe<T>`, `LazyCell<T, F>` and `LazyLock<T, F>` also
landed in this release.

### Also in 1.96

New in the language: an `expr` metavariable may be passed to `cfg`, never types
are always coerced in tuple expressions, constants of type `ManuallyDrop` are
allowed as patterns again (fixing a 1.94 regression), and s390x vector
registers are supported in inline assembly.

Worth checking when you upgrade:

- Importing a struct with `use S::{self as Other}` is no longer permitted.
- Return-position `impl Trait` in traits with too-private types is an error.
- `uninhabited_static` is deny-by-default and reported in dependencies.
- Unsize coercion into `Pin<Foo>` is refused when `Foo` does not implement `Deref`.
- With a repeated `export_name`, `link_name` or `link_section`, the first wins.
- Const generic arguments are type-checked in more positions.
- The layout of `#[repr(Int)]` enums changed in edge cases involving uninhabited zero-sized fields.
- `BTreeMap::append` was optimised and may now panic for a type whose `Ord` is inconsistent.
- `-Csoft-float` was removed, and the minimum external LLVM is now 21.

## Editions

No new edition was stabilised or announced across any of these releases. The
most recent is Rust 2024; see
[the edition system](../concepts/philosophy-principles/the-edition-system.md)
for what an edition can and cannot change.
