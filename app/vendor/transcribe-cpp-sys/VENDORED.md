# Vendored transcribe-cpp-sys — Wispr Local patches

Source: crates.io `transcribe-cpp-sys 0.6.0` (part of
[handy-computer/transcribe.cpp](https://github.com/handy-computer/transcribe.cpp),
MIT), copied from the local Cargo registry cache. The C++ tree (`src/`, `ggml/`,
`include/`, `cmake/`) is upstream's, unmodified.

Wispr Local builds with the MinGW/GNU Windows toolchain (see `../../env.ps1`);
upstream CI-tests MSVC on Windows. Two fixes in `bindings/rust/sys/build.rs`
(`emit_link_lines`) make the crate link under `x86_64-pc-windows-gnu`:

1. **Archive names**: ggml installs `ggml.a` / `ggml-cpu.a` / `ggml-base.a`
   (no `lib` prefix, MSVC-style) on Windows, but GNU `ld` looks for
   `libggml.a`. The build script now copies each archive to its
   `lib`-prefixed name in the install `lib/` dir when the target env is GNU.
2. **libstdc++**: rustc does not link `libstdc++` on GNU targets, leaving the
   C++ archives with undefined `operator new` / `__gxx_personality_seh0` etc.
   The build script emits `cargo:rustc-link-lib=dylib=stdc++` (from this crate,
   so it lands after the archives on the link line). `install.ps1` already
   copies `libstdc++-6.dll` next to the exe.
3. **ggml symbol collisions**: the app also statically links whisper.cpp's
   vendored ggml (via whisper-rs); both ggml copies define the same ~1,200
   symbols and GNU ld refuses the duplicates. The bindings here only call
   the `transcribe_*` C API (zero `ggml_*` externs — verified), so the
   build script prefixes every other defined global in the transcribe-side
   archives with `wispr_tc_` via `objcopy --redefine-syms` (one map for all
   archives; requires `nm`/`objcopy` on PATH, which `env.ps1` provides).
   The whisper side keeps the original names its ggml bindings expect.

Everything else is upstream 0.6.0. To update: re-copy the new registry version
over this directory and re-apply the two patches above.
