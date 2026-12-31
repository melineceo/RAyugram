# NTgCalls 3.0.7

`src/lib.rs` is the generated, unmodified [ntgcalls-sys 3.0.7](https://crates.io/crates/ntgcalls-sys/3.0.7) binding. This copy replaces the automatic static library download in the upstream Cargo build script with offline dynamic linking. The high-level Rust API comes from the same release on crates.io.

`windows-x86_64` contains the unmodified DLL and import library from the [official Windows shared build](https://github.com/pytgcalls/ntgcalls/releases/download/v3.0.7/ntgcalls.windows-x86_64-shared_libs.zip). The SHA-256 of the archive is `6141e736ba7fa718917b411893209d9266f11b26d0fb6560d3720d25264b48d4` and the SHA-256 of the DLL is `b5396757e047616d008ef385dcc39cd09b276f745fc2e7610e470ef9660567ea`.

NTgCalls is distributed under the LGPL v3. See LICENSE, THIRD_PARTY_NOTICES.md and the [corresponding source and build instructions](https://github.com/pytgcalls/ntgcalls/tree/v3.0.7). Include these notices and `ntgcalls.dll` with the Windows executable. The DLL can be replaced alongside the executable by a compatible build. Set `NTGCALLS_LIB_DIR` to build against another installation. Other platforms use the system shared library by default.
