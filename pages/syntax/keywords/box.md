---
title: "box"
kind: keyword
embedded_support: full
groups: ["Reserved Keywords"]
related_concepts: ["Smart pointers (Box<T>)"]
related_syntax: []
see_also: []
---

## Explanation

`box` has been reserved since the 2015 edition: the lexer recognizes it as
a keyword token, but no grammar rule gives it any meaning, on stable or on
nightly, so there is nothing you can currently write with it. It is not
the `Box<T>` type — that's an ordinary `alloc` type built out of ordinary
function calls, needing no keyword at all; the two only share a name.
Using `box` as an ordinary identifier is a compile error in every edition.
The raw-identifier form `r#box` is legal, the same escape hatch every
reserved keyword offers.

Unlike most of this section's entries, `box` has a real history rather
than being purely speculative — the same as [`priv`](priv.md). For most of
Rust's pre-1.0 life and for years afterward, `box expr` was experimental,
nightly-only syntax for heap-allocating a value directly (`box 5` instead
of `Box::new(5)`), gated behind the unstable `box_syntax` feature, with a
matching `box pattern` form (`box_patterns`) for destructuring a `Box` by
value in a pattern. The appeal was **placement**: `box expr` could, in
principle, construct the value directly in its final heap location rather
than building it on the stack and then moving it into a freshly allocated
`Box` — avoiding a stack-to-heap copy for large values, something
`Box::new(expr)` cannot guarantee today (the compiler is free to elide
that copy as an optimization, but nothing in the language requires it to).

Both `box_syntax` and `box_patterns` were removed from nightly Rust in
2024 after years without progress toward stabilization — the placement-new
design space turned out to have unresolved questions (how it should
interact with fallible allocation, custom allocators, and `?` inside the
expression being boxed) that were never fully settled. `box` itself
remains reserved, keeping the door open for some future heap-construction
syntax, but there is no active nightly implementation using it today,
unlike [`become`](become.md) or [`gen`](gen.md).

Rust 1.100 finished the job on the pattern side. The grammar used to parse
`box n` and then reject it behind a feature gate, which left the door open on
nightly; now it is gone from the language outright. The message changed with
it, from `error[E0658]: box pattern syntax is experimental` on 1.99 and earlier
to `error: box patterns have been removed (feature box_patterns)` from 1.100 on
— and there is no longer a feature to turn it back on.

## Usage examples

### Using the raw-identifier escape hatch

```
let box = 5;     // error: expected identifier, found reserved keyword `box`
let r#box = 5;   // ok: the raw-identifier form escapes the reservation
```

### Boxing and heap allocation

Today's real way to heap-allocate a value is the ordinary `Box::new`
associated function — no reserved keyword involved.

```
struct SensorFrame {
    readings: [f64; 64], // large enough that boxing it avoids a big stack copy
}

let frame = Box::new(SensorFrame { readings: [0.0; 64] }); // <- today's real heap-allocation syntax
```

`Box::new` is a perfectly ordinary function call, not
special syntax, and the compiler frequently optimizes away the
intermediate stack copy in practice even without a language-level
placement guarantee — see [Smart pointers (Box\<T\>)](../../concepts/ownership-borrowing/smart-pointers-box.md)
for when reaching for `Box` is the right call in the first place; the
now-removed `box_syntax` experiment was specifically about making that
elision a guarantee rather than an optimizer best-effort, which remains
unresolved design space rather than a feature in progress today.

### Matching through a `Box` instead of a `box` pattern

A `box n` pattern would have destructured the allocation in place. Since 1.100
it is not syntax at all, so the pattern goes through a deref — which is what
the feature would have been sugar for anyway.

```
let b: Box<i32> = Box::new(5);

match *b {                    // <- deref first, then match the value
    n => assert_eq!(n, 5),
}

// Or lean on deref coercion and never mention the box.
let text: Box<String> = Box::new("hi".to_string());
assert_eq!(text.len(), 2);
```

## Explanation (Embedded)

The `box` keyword's reservation is identical under `#![no_std]` — a
lexer-level fact with no dependency on what runtime the code eventually
targets, so there's nothing target-specific to say about the reservation
itself. The genuinely embedded-relevant part of this page is the type the
reservation was named after: `Box<T>` is defined in `alloc`, not `core`,
so it's only available once a crate pulls in `alloc` and wires up a
`#[global_allocator]` — without that setup, `Box::new(...)` simply
doesn't compile on a `#![no_std]` target. Where `heapless::Vec<T, N>`
gives `Vec` a fixed-capacity, no-allocator substitute, there is no
equivalent drop-in replacement for `Box<T>` itself — `heapless` has no
`heapless::Box`, because a fixed-capacity, statically-sized "box" is a
contradiction: `Box`'s whole point is holding a value whose size isn't
known until runtime (most visibly `Box<dyn Trait>`), while a no-heap
collection needs its element size fixed at compile time. The idiomatic
no-heap alternative is therefore not a substitute type but a different
design: own the value directly and pass it by reference instead of
indirecting through a pointer, or replace a `Box<dyn Trait>` with a
fixed-size enum over the concrete types that would otherwise have been
boxed, dispatched with a `match` instead of a vtable.

## Usage examples (Embedded)

### `Box::new` once `alloc` is configured

```
extern crate alloc;
use alloc::boxed::Box;

struct SensorFrame {
    readings: [f64; 64],
}

fn make_frame() -> Box<SensorFrame> {
    Box::new(SensorFrame { readings: [0.0; 64] }) // <- identical to hosted Rust once alloc + a #[global_allocator] exist
}
```

### Avoiding heap indirection with a fixed-size enum instead of `Box<dyn Trait>`

```
enum Command { // <- fixed-size enum in place of Box<dyn Trait>: no allocator needed, dispatch via match
    SetPin { pin: u8, high: bool },
    ReadAdc { channel: u8 },
}

fn dispatch(cmd: Command) {
    match cmd {
        Command::SetPin { pin, high } => { let _ = (pin, high); }
        Command::ReadAdc { channel } => { let _ = channel; }
    }
}
```
