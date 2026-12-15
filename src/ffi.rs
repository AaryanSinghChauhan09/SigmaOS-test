//! Isolated libc FFI for SigmaOS-test.
//!
//! The only module in this crate containing `unsafe`. It mirrors the OS
//! primitives the reference `test`/`[` relies on: `euidaccess(2)` for
//! -r/-w/-x, `geteuid`/`getegid` for -O/-G, and `isatty(3)` for -t.

#![allow(unsafe_code)]
#![allow(missing_docs)]

/// euidaccess(2): access(2) using the effective uid/gid.
pub fn euidaccess(path: &[u8], mode: i32) -> bool {
    let c = std::ffi::CString::new(path).unwrap_or_default();
    let rc = unsafe { libc::euidaccess(c.as_ptr(), mode) };
    rc == 0
}

/// geteuid(2).
pub fn geteuid() -> u32 {
    unsafe { libc::geteuid() }
}

/// getegid(2).
pub fn getegid() -> u32 {
    unsafe { libc::getegid() }
}

/// isatty(3) on an already-validated fd.
pub fn isatty(fd: i32) -> bool {
    (unsafe { libc::isatty(fd) }) == 1
}
