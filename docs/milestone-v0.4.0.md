# v0.4.0 cross-platform shell milestone

This milestone makes helloShell's built-in interactive experience aware of Linux, illumos/Solaris, and BSD command families while keeping process execution and the line editor on Rust's Unix APIs.

## Platform behavior

- The prompt uses the OS release file where available, illumos/Solaris `/etc/release` otherwise, and `uname` for kernel release and hostname fallback.
- Linux completion includes systemd, networking, and common package tools across Debian, Fedora, Arch, Alpine, Gentoo, Void, and universal package workflows.
- illumos/Solaris completion includes `pfexec`, ZFS, SMF, datalink/IP administration, IPS `pkg`, and boot environments.
- FreeBSD, OpenBSD, and NetBSD have separate privilege, package, service, jail, firewall, and network command suggestions.
- Unix terminal mode, signals, pipes, redirection, and child process execution use libc and `std::process` APIs.

## Verification

Formatting, Linux `cargo check`, and Clippy pass. `cargo check` also passes for `x86_64-unknown-freebsd`, `x86_64-unknown-netbsd`, and `x86_64-unknown-illumos`. Native linking and interactive runtime checks require those operating systems. Rustup does not provide an OpenBSD target in this toolchain, so OpenBSD code is not cross-compiled here.
