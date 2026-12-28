//! What the machine's modules ask of the system directly, each system's own way: Unix's signals, sessions and error
//! names; Windows' Job Objects, threads resumed and error names as Node says them.

#[cfg(unix)]
pub(crate) mod unix;
#[cfg(windows)]
pub(crate) mod windows;
