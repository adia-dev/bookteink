# Third-party software

**In `app.bin`**

- The dessen Rust kit, from [Free-Ink/dessen](https://github.com/Free-Ink/dessen)
  (`sdk/rust`), declared MIT in its `Cargo.toml`. That repository had no separate licence
  file at the commit used here.
- Parts of the Rust core, alloc and compiler-builtins libraries, MIT or Apache-2.0,
  copyright the [Rust project](https://github.com/rust-lang/rust) contributors.

**For building and testing only, as git submodules**

- [Free-Ink/dessen](https://github.com/Free-Ink/dessen): the desktop runner the tests use.
- [Free-Ink/freeink-sdk](https://github.com/Free-Ink/freeink-sdk): fonts and drawing for
  that runner. See its own `LICENSE` and `NOTICE`.
