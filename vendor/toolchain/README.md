# Windows build toolchain

The numbered files are consecutive chunks of one archive assembled by
Build.ps1. They are ordinary Git objects, so a checkout or GitHub source archive
contains the actual bytes. The manifest records the SHA-256 of each chunk and
the complete archive.

The archive packages the upstream Rust 1.92.0 x86_64-pc-windows-gnu minimal
distribution installed from the Rust release channel. It contains the compiler,
Cargo, standard library, bundled GNU target linker components, and the upstream
license and copyright notices under share/doc/rust. It uses the libraries
distributed with the Rust toolchain and the standard Windows system DLLs.

Upstream release metadata is available at
https://static.rust-lang.org/dist/channel-rust-1.92.0.toml. The downloaded
upstream components were verified by rustup when preparing the archive. rustup
does not participate in project builds.
