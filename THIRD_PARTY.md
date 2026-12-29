# Third-party software

**In `app.bin`**

- The dessen Rust kit, from [Free-Ink/dessen](https://github.com/Free-Ink/dessen)
  (`sdk/rust`), declared MIT in its `Cargo.toml`. That repository had no separate licence
  file at the commit used here.
- Parts of the Rust core, alloc and compiler-builtins libraries, MIT or Apache-2.0,
  copyright the [Rust project](https://github.com/rust-lang/rust) contributors.

- [miniz_oxide](https://github.com/Frommi/miniz_oxide) 0.9.1, which unpacks EPUB files, used
  under the MIT licence below.
- [adler2](https://github.com/oyvindln/adler2) 2.0.1, copyright Jonas Schievink, used under the
  0BSD licence, which asks for no notice.

**For building and testing only, as git submodules**

- [Free-Ink/dessen](https://github.com/Free-Ink/dessen): the desktop runner the tests use.
- [Free-Ink/freeink-sdk](https://github.com/Free-Ink/freeink-sdk): fonts and drawing for
  that runner. See its own `LICENSE` and `NOTICE`.

**Licence of miniz_oxide**

```
MIT License

Copyright 2013-2014 RAD Game Tools and Valve Software
Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC
Copyright (c) 2017 Frommi
Copyright (c) 2017-2024 oyvindln

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
