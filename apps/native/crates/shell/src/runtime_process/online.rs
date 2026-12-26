//! Whether the computer is online, for the runtime (apps/desktop/src/main/runtimeProcess/online.ts, ADR-060): said once
//! as the runtime starts and whenever it changes, so work waits out a lost connection rather than fail on it. Read every
//! couple of seconds, as Electron reads `net.isOnline()`, which costs nothing: it asks the system, not the network.
//!
//! Read as Chromium's network change notifier reads it on Linux: online while any interface but the loopback and a
//! tunnel is up and running (has its carrier) and has an address, which a cable to a network that gives none, or the half of
//! a container's link, has not. On a Mac, as Chromium asks SCNetworkReachability there: while any address
//! can be reached with no connection to make first; its interfaces don't say, as several (`awdl0`, `utun0`) run with no
//! network at all. On Windows, while the Network List Manager knows of any network
//! that is connected.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often it is read.
pub const EVERY: Duration = Duration::from_secs(2);

/// Whether the computer is online now.
pub fn is_online() -> bool {
    #[cfg(feature = "test-hooks")]
    if crate::caught::offline() {
        return false;
    }
    platform::is_online()
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::c_void;

    use core_foundation_sys::base::{Boolean, CFAllocatorRef, CFRelease, kCFAllocatorDefault};

    /// `kSCNetworkReachabilityFlagsReachable` and `…ConnectionRequired`.
    const REACHABLE: u32 = 1 << 1;
    const CONNECTION_REQUIRED: u32 = 1 << 2;

    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCNetworkReachabilityCreateWithAddress(
            allocator: CFAllocatorRef,
            address: *const libc::sockaddr,
        ) -> *const c_void;
        fn SCNetworkReachabilityGetFlags(target: *const c_void, flags: *mut u32) -> Boolean;
    }

    /// Whether what the system says of an address is that it is reached now.
    pub fn reaches(flags: u32) -> bool {
        flags & REACHABLE != 0 && flags & CONNECTION_REQUIRED == 0
    }

    pub fn is_online() -> bool {
        // SAFETY: all zeroes is a sockaddr_in, given its length and family below: 0.0.0.0, any address.
        let mut any: libc::sockaddr_in = unsafe { std::mem::zeroed() };
        any.sin_len = size_of::<libc::sockaddr_in>() as u8;
        any.sin_family = libc::AF_INET as libc::sa_family_t;
        let mut flags = 0;
        // SAFETY: the address outlives the call that copies it; what it makes is released once, here.
        let read = unsafe {
            let target = SCNetworkReachabilityCreateWithAddress(
                kCFAllocatorDefault,
                (&raw const any).cast(),
            );
            if target.is_null() {
                return true;
            }
            let read = SCNetworkReachabilityGetFlags(target, &mut flags);
            CFRelease(target);
            read
        };
        // Can't be read: said as online, so nothing waits on a guess.
        read == 0 || reaches(flags)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use std::ffi::CStr;

    /// The kernel's carrier flag, which `getifaddrs` passes on Linux.
    #[cfg(target_os = "linux")]
    const LOWER_UP: u32 = 0x10000;

    /// Whether an interface's address is one to be reached by: of IPv6's, one that goes further than its own link.
    pub fn reaches_out(address: *const libc::sockaddr) -> bool {
        // SAFETY: getifaddrs' own, null where the interface says none, and of the kind its family says.
        match unsafe { address.as_ref() }.map(|address| i32::from(address.sa_family)) {
            Some(libc::AF_INET) => true,
            Some(libc::AF_INET6) => {
                // SAFETY: as above, an IPv6 one, read whole wherever it lies.
                let six = unsafe { address.cast::<libc::sockaddr_in6>().read_unaligned() };
                let [first, second, ..] = six.sin6_addr.s6_addr;
                !(first == 0xfe && second & 0xc0 == 0x80)
            }
            _ => false,
        }
    }

    pub fn is_online() -> bool {
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        // SAFETY: getifaddrs fills `list`, which is walked and then freed with freeifaddrs, as its manual says.
        if unsafe { libc::getifaddrs(&mut list) } != 0 {
            // Can't be read: said as online, so nothing waits on a guess.
            return true;
        }
        let mut online = false;
        let mut at = list;
        // SAFETY: each entry is getifaddrs', valid until freeifaddrs; `as_ref` stops at the list's null end.
        while let Some(entry) = unsafe { at.as_ref() } {
            let flags = entry.ifa_flags;
            // SAFETY: an entry's name is a C string of getifaddrs'.
            let name = unsafe { CStr::from_ptr(entry.ifa_name) }.to_string_lossy();
            let up = flags & libc::IFF_UP as u32 != 0 && flags & libc::IFF_RUNNING as u32 != 0;
            #[cfg(target_os = "linux")]
            let up = up && flags & LOWER_UP != 0;
            if up
                && flags & libc::IFF_LOOPBACK as u32 == 0
                && !name.starts_with("tun")
                && reaches_out(entry.ifa_addr)
            {
                online = true;
                break;
            }
            at = entry.ifa_next;
        }
        // SAFETY: `list` came from getifaddrs and is freed once.
        unsafe { libc::freeifaddrs(list) };
        online
    }
}

#[cfg(windows)]
mod platform {
    use std::cell::RefCell;

    use windows::Win32::Networking::NetworkListManager::{
        INetworkListManager, NLM_CONNECTIVITY_DISCONNECTED, NetworkListManager,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };

    thread_local! {
        /// The system's list of networks, made once on the thread that asks.
        static NETWORKS: RefCell<Option<INetworkListManager>> = const { RefCell::new(None) };
    }

    pub fn is_online() -> bool {
        NETWORKS.with(|networks| {
            let mut networks = networks.borrow_mut();
            if networks.is_none() {
                // SAFETY: COM is started on this thread, which asks alone and is left started; where another way was
                // chosen for it already, that stands and the list is made all the same.
                *networks = unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()
                };
            }
            // SAFETY: a call on the interface made above, on its own thread.
            let connected = networks
                .as_ref()
                .and_then(|networks| unsafe { networks.GetConnectivity() }.ok());
            // Can't be read: said as online, so nothing waits on a guess; and asked of a new list next time.
            if connected.is_none() {
                *networks = None;
            }
            connected.is_none_or(|connected| connected != NLM_CONNECTIVITY_DISCONNECTED)
        })
    }
}

/// Says what is read of the computer, as whether it is online, now and on each change, on a thread of its own (`name`),
/// until what it returns is dropped.
pub fn watch<T: Clone + PartialEq + Send + 'static>(
    name: &str,
    mut read: impl FnMut() -> T + Send + 'static,
    tell: impl Fn(T) + Send + 'static,
    every: Duration,
) -> std::io::Result<Watching> {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut last = read();
            tell(last.clone());
            loop {
                std::thread::park_timeout(every);
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let now = read();
                if now != last {
                    last = now;
                    tell(last.clone());
                }
            }
        })
        .map(|thread| Watching {
            stop,
            thread: thread.thread().clone(),
        })
}

/// Watching the network: it stops as this is dropped.
pub struct Watching {
    stop: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.unpark();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn says_whether_the_computer_is_online_at_once_then_only_when_that_changes() {
        let readings = Arc::new(Mutex::new(vec![true, true, false, false, true].into_iter()));
        let (told, heard) = mpsc::channel();
        let watching = watch(
            "online",
            move || readings.lock().unwrap().next().unwrap_or(true),
            move |online| told.send(online).unwrap(),
            Duration::from_millis(5),
        )
        .unwrap();
        let said: Vec<bool> = (0..3).map(|_| heard.recv().unwrap()).collect();
        assert_eq!(said, [true, false, true]);
        drop(watching);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_interface_is_reached_by_an_address_that_goes_further_than_its_link() {
        let six = |address: &str| {
            // SAFETY: all zeroes is a sockaddr_in6, given its family and address below.
            let mut six: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
            six.sin6_family = libc::AF_INET6 as libc::sa_family_t;
            six.sin6_addr.s6_addr = address.parse::<std::net::Ipv6Addr>().unwrap().octets();
            platform::reaches_out((&raw const six).cast())
        };
        assert!(six("2001:db8::7") && six("fd00::7") && !six("fe80::7"));
        // SAFETY: as above, of IPv4's family; and of the link's own, as each interface has one.
        let mut four: libc::sockaddr_in = unsafe { std::mem::zeroed() };
        four.sin_family = libc::AF_INET as libc::sa_family_t;
        assert!(platform::reaches_out((&raw const four).cast()));
        four.sin_family = libc::AF_PACKET as libc::sa_family_t;
        assert!(!platform::reaches_out((&raw const four).cast()));
        assert!(!platform::reaches_out(std::ptr::null()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_is_online_while_it_reaches_an_address_with_no_connection_to_make() {
        assert!(platform::reaches(0b010));
        assert!(!platform::reaches(0b110));
        assert!(!platform::reaches(0));
        // A runner is online, as its system says it.
        if std::env::var_os("CI").is_some() {
            assert!(platform::is_online());
        }
    }

    #[test]
    fn reads_this_computers_interfaces() {
        // Whatever this computer is, reading it neither fails nor hangs.
        let _ = is_online();
    }
}
