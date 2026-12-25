//! What a process has open and what it started, as the system says it: `/proc` on Linux, `libproc` on a Mac. A socket or
//! a pipe is named by which one it is, a file by its path, so the same one is known in two processes.

pub use system::{children_of, closes_on_exec, open_in};

#[cfg(target_os = "linux")]
mod system {
    use std::collections::BTreeMap;
    use std::fs;

    /// What a process has open, by descriptor.
    pub fn open_in(pid: u32) -> BTreeMap<String, String> {
        fs::read_dir(format!("/proc/{pid}/fd"))
            .map(|fds| {
                fds.flatten()
                    .filter_map(|fd| {
                        let link = fs::read_link(fd.path()).ok()?;
                        Some((
                            fd.file_name().to_string_lossy().into_owned(),
                            link.display().to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether a descriptor of a process goes as it runs another program.
    pub fn closes_on_exec(pid: u32, fd: u32) -> bool {
        let said = fs::read_to_string(format!("/proc/{pid}/fdinfo/{fd}")).unwrap();
        let flags = said
            .lines()
            .find_map(|line| line.strip_prefix("flags:"))
            .map(str::trim)
            .unwrap_or_default();
        u32::from_str_radix(flags, 8).unwrap() & 0o2_000_000 != 0
    }

    /// The processes whose parent is `pid` and that run a program of their own, by pid, with what each runs and what
    /// each has open. One caught between fork and exec still runs the runtime's own command, with all it has open, until
    /// exec closes what closes on exec: it is passed over, as is one whose command changed while its descriptors were
    /// read.
    pub fn children_of(pid: u32) -> BTreeMap<u32, (String, Vec<String>)> {
        let mut children = BTreeMap::new();
        let command = |pid: u32| {
            fs::read_to_string(format!("/proc/{pid}/cmdline"))
                .unwrap_or_default()
                .replace('\0', " ")
        };
        let runtime = command(pid);
        let Ok(entries) = fs::read_dir("/proc") else {
            return children;
        };
        for entry in entries.flatten() {
            let Some(child) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            let Ok(stat) = fs::read_to_string(format!("/proc/{child}/stat")) else {
                continue;
            };
            // The parent is the second field after the command's name, which is in parentheses and may hold spaces.
            let parent = stat
                .rsplit_once(") ")
                .and_then(|(_, rest)| rest.split(' ').nth(1))
                .and_then(|ppid| ppid.parse::<u32>().ok());
            if parent != Some(pid) {
                continue;
            }
            let before = command(child);
            let open = open_in(child).into_values().collect();
            if before.is_empty() || before != command(child) || before == runtime {
                continue;
            }
            children.insert(child, (before.trim().to_owned(), open));
        }
        children
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::collections::BTreeMap;
    use std::ffi::CStr;

    // `sys/proc_info.h`'s, which the libc crate leaves out. Each answer about a descriptor starts with a
    // `proc_fileinfo` of 24 bytes, its status the second word; a socket's own address follows its `vinfo_stat`, and a
    // file's path its `vnode_info`.
    const PROC_PPID_ONLY: u32 = 6;
    const PROC_PIDFDVNODEPATHINFO: i32 = 2;
    const PROC_PIDFDSOCKETINFO: i32 = 3;
    const PROC_PIDFDPIPEINFO: i32 = 6;
    const PROC_FP_CLEXEC: u32 = 2;
    const STATUS: usize = 4;
    const FILE_INFO: usize = 24;
    const SOCKET: usize = FILE_INFO + size_of::<libc::vinfo_stat>();
    const PATH: usize = FILE_INFO + size_of::<libc::vnode_info>();

    /// What a descriptor is, as `flavor` asks it; none where it is none of those, or gone.
    fn asked(pid: u32, fd: i32, flavor: i32) -> Option<[u8; 4096]> {
        let mut said = [0u8; 4096];
        // SAFETY: the kernel writes at most the length given.
        let wrote =
            unsafe { libc::proc_pidfdinfo(pid as i32, fd, flavor, said.as_mut_ptr().cast(), 4096) };
        (wrote > 0).then_some(said)
    }

    fn descriptors(pid: u32) -> Vec<libc::proc_fdinfo> {
        const MOST: usize = 4096;
        let mut all = Vec::<libc::proc_fdinfo>::with_capacity(MOST);
        let each = size_of::<libc::proc_fdinfo>();
        // SAFETY: the kernel writes at most the length given, and says how much it wrote.
        unsafe {
            let wrote = libc::proc_pidinfo(
                pid as i32,
                libc::PROC_PIDLISTFDS,
                0,
                all.as_mut_ptr().cast(),
                (MOST * each) as i32,
            );
            all.set_len(wrote.max(0) as usize / each);
        }
        all
    }

    /// What a process has open, by descriptor.
    pub fn open_in(pid: u32) -> BTreeMap<String, String> {
        let which =
            |said: [u8; 4096]| u64::from_ne_bytes(said[SOCKET..SOCKET + 8].try_into().unwrap());
        descriptors(pid)
            .into_iter()
            .filter_map(|one| {
                let fd = one.proc_fd;
                let named = match one.proc_fdtype as i32 {
                    libc::PROX_FDTYPE_VNODE => {
                        let said = asked(pid, fd, PROC_PIDFDVNODEPATHINFO)?;
                        let path = CStr::from_bytes_until_nul(&said[PATH..]).ok()?;
                        path.to_string_lossy().into_owned()
                    }
                    libc::PROX_FDTYPE_SOCKET => {
                        format!(
                            "socket:[{:x}]",
                            which(asked(pid, fd, PROC_PIDFDSOCKETINFO)?)
                        )
                    }
                    libc::PROX_FDTYPE_PIPE => {
                        format!("pipe:[{:x}]", which(asked(pid, fd, PROC_PIDFDPIPEINFO)?))
                    }
                    other => format!("type {other}"),
                };
                Some((fd.to_string(), named))
            })
            .collect()
    }

    /// Whether a descriptor of a process goes as it runs another program.
    pub fn closes_on_exec(pid: u32, fd: u32) -> bool {
        let said = asked(pid, fd as i32, PROC_PIDFDSOCKETINFO).expect("the descriptor is a socket");
        u32::from_ne_bytes(said[STATUS..STATUS + 4].try_into().unwrap()) & PROC_FP_CLEXEC != 0
    }

    /// What a process was started with, its arguments and its environment, as the kernel keeps them.
    fn started_with(pid: u32) -> Vec<u8> {
        let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as i32];
        let mut said = vec![0u8; 1024 * 1024];
        let mut long = said.len();
        // SAFETY: the kernel writes at most the length given, and says how much it wrote there.
        let told = unsafe {
            libc::sysctl(
                name.as_mut_ptr(),
                name.len() as u32,
                said.as_mut_ptr().cast(),
                &mut long,
                std::ptr::null_mut(),
                0,
            )
        };
        said.truncate(if told == 0 { long } else { 0 });
        said
    }

    /// Every process `pid` started, and those started in turn, by pid, with what each runs and what each has open. Node starts
    /// most by `posix_spawn` and some by a fork, which until its program starts is still its parent, with all it has open:
    /// such a one is passed over, as on Linux.
    pub fn children_of(pid: u32) -> BTreeMap<u32, (String, Vec<String>)> {
        let mut all = BTreeMap::new();
        let mut parents = vec![pid];
        while let Some(parent) = parents.pop() {
            let mut pids = [0i32; 1024];
            // SAFETY: the kernel writes at most the length given.
            let wrote = unsafe {
                libc::proc_listpids(
                    PROC_PPID_ONLY,
                    parent,
                    pids.as_mut_ptr().cast(),
                    size_of_val(&pids) as i32,
                )
            };
            for child in &pids[..wrote.max(0) as usize / size_of::<i32>()] {
                let child = *child as u32;
                if child == 0 || child == pid || all.contains_key(&child) {
                    continue;
                }
                parents.push(child);
                let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
                // SAFETY: as above.
                let long = unsafe {
                    libc::proc_pidpath(child as i32, path.as_mut_ptr().cast(), path.len() as u32)
                };
                let open: Vec<String> = open_in(child).into_values().collect();
                // Gone as it was looked at.
                if long <= 0 || open.is_empty() {
                    continue;
                }
                let with = started_with(child);
                if with.is_empty() || with == started_with(parent) {
                    continue;
                }
                let command = String::from_utf8_lossy(&path[..long as usize]).into_owned();
                all.insert(child, (command, open));
            }
        }
        all
    }
}
