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

Source for the redistributed tools is available from their upstream releases:

- [Rust 1.92.0 source archive](https://static.rust-lang.org/dist/rustc-1.92.0-src.tar.xz) and [build definitions](https://github.com/rust-lang/rust/tree/1.92.0/src/ci).
- [MinGW-Builds 14.1.0, runtime 12.0.0, revision 0](https://github.com/niXman/mingw-builds-binaries/releases/tag/14.1.0-rt_v12-rev0), with [build scripts and patches](https://github.com/niXman/mingw-builds).
- [GCC 14.1.0 source](https://gcc.gnu.org/pub/gcc/releases/gcc-14.1.0/), [Binutils 2.42 source](https://ftp.gnu.org/gnu/binutils/), and [MinGW-w64 12.0.0 source](https://sourceforge.net/projects/mingw-w64/files/mingw-w64/mingw-w64-release/).

These references identify the upstream tool sources. The project build uses
only the vendored artifacts. The archive retains Rust's copyright inventory,
the text of applicable licenses, and the GCC runtime exception.
