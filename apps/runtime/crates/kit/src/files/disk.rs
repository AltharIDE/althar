//! The disk a folder is on (`diskOf`, packages/runtime/src/workspace/worktrees/room.ts).

use std::path::Path;

/// A disk, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disk {
    /// Its size.
    pub total: u64,
    /// What is free to whoever runs this.
    pub free: u64,
    /// What is used.
    pub used: u64,
}

/// The disk a folder is on; none where it can't be read.
#[cfg(unix)]
pub fn disk_of(path: &Path) -> Option<Disk> {
    let found = rustix::fs::statvfs(path).ok()?;
    let bytes = |blocks: u64| blocks.saturating_mul(found.f_frsize);
    Some(Disk {
        total: bytes(found.f_blocks),
        free: bytes(found.f_bavail),
        used: bytes(found.f_blocks.saturating_sub(found.f_bfree)),
    })
}

/// The disk a folder is on; none where it can't be read.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn disk_of(path: &Path) -> Option<Disk> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total, mut unused) = (0_u64, 0_u64, 0_u64);
    // SAFETY: the path ends with a NUL, and each number lives across the call that writes it.
    let read = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &raw mut free,
            &raw mut total,
            &raw mut unused,
        )
    };
    (read != 0).then(|| Disk {
        total,
        free,
        used: total.saturating_sub(unused),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_disk_of_a_folder_that_is_there() {
        let disk = disk_of(&std::env::temp_dir()).unwrap();
        assert!(disk.total >= disk.used && disk.total > 0);
        assert_eq!(disk_of(Path::new("/no/such/folder/at/all")), None);
    }
}
