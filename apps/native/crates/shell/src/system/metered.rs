//! Whether what this computer's connection carries is counted or paid for, as its system says: a phone's hotspot, a plan
//! with a limit. What Althar fetches of its own accord waits for another connection; what the person asked for doesn't.
//!
//! NetworkManager says it on Linux (a computer without it says nothing), the Network List Manager's cost on Windows, and
//! the path's cost on a Mac. Where the system doesn't say, it is taken as not counted.
//!
//! It asks the system, not the network, and may wait on it for a moment: called off the window's thread.

/// The longest the system is waited for.
#[cfg(not(windows))]
const WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

/// Whether the connection now is one the system says is metered.
pub fn is_metered() -> bool {
    platform::is_metered().unwrap_or(false)
}

#[cfg(target_os = "linux")]
mod platform {
    /// `NMMetered`: yes, and yes as NetworkManager guesses (a phone's hotspot).
    const METERED: [u32; 2] = [1, 3];

    pub fn is_metered() -> Option<bool> {
        async_io::block_on(async {
            let bus = zbus::connection::Builder::system()
                .method_timeout(super::WITHIN)
                .build()
                .await
                .ok()?;
            let manager = zbus::Proxy::new(
                &bus,
                "org.freedesktop.NetworkManager",
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.NetworkManager",
            )
            .await
            .ok()?;
            let said: u32 = manager.get_property("Metered").await.ok()?;
            Some(METERED.contains(&said))
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::c_void;
    use std::sync::mpsc;

    use block2::{Block, RcBlock};

    #[link(name = "Network", kind = "framework")]
    unsafe extern "C" {
        fn nw_path_monitor_create() -> *mut c_void;
        fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *mut c_void);
        fn nw_path_monitor_set_update_handler(
            monitor: *mut c_void,
            hears: &Block<dyn Fn(*mut c_void)>,
        );
        fn nw_path_monitor_start(monitor: *mut c_void);
        fn nw_path_monitor_cancel(monitor: *mut c_void);
        fn nw_path_is_expensive(path: *mut c_void) -> bool;
        fn nw_path_is_constrained(path: *mut c_void) -> bool;
        fn nw_release(object: *mut c_void);
    }
    unsafe extern "C" {
        fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    }

    pub fn is_metered() -> Option<bool> {
        let (tell, told) = mpsc::channel();
        let hears = RcBlock::new(move |path: *mut c_void| {
            // SAFETY: the path is the monitor's, valid for as long as this is called with it.
            let counted = unsafe { nw_path_is_expensive(path) || nw_path_is_constrained(path) };
            let _ = tell.send(counted);
        });
        // SAFETY: the monitor is made, started, cancelled and released here once; it copies the block it is given, and calls
        // it on a queue of the system's, which lives as long as the process.
        unsafe {
            let monitor = nw_path_monitor_create();
            if monitor.is_null() {
                return None;
            }
            nw_path_monitor_set_queue(monitor, dispatch_get_global_queue(0, 0));
            nw_path_monitor_set_update_handler(monitor, &hears);
            nw_path_monitor_start(monitor);
            // It says the path as it is as it starts.
            let said = told.recv_timeout(super::WITHIN).ok();
            nw_path_monitor_cancel(monitor);
            nw_release(monitor);
            said
        }
    }
}

#[cfg(windows)]
mod platform {
    use windows::Win32::Networking::NetworkListManager::{
        INetworkCostManager, NLM_CONNECTION_COST_FIXED, NLM_CONNECTION_COST_OVERDATALIMIT,
        NLM_CONNECTION_COST_ROAMING, NLM_CONNECTION_COST_VARIABLE, NetworkListManager,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };

    pub fn is_metered() -> Option<bool> {
        let mut cost = 0;
        // SAFETY: COM is started on this thread and left started, as another way chosen for it already stands; the
        // interface is made and asked here alone, with a number of our own to fill, for the whole computer (no address).
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let costs: INetworkCostManager =
                CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
            costs.GetCost(&mut cost, std::ptr::null()).ok()?;
        }
        let counted = NLM_CONNECTION_COST_FIXED.0
            | NLM_CONNECTION_COST_VARIABLE.0
            | NLM_CONNECTION_COST_OVERDATALIMIT.0
            | NLM_CONNECTION_COST_ROAMING.0;
        Some(cost & counted as u32 != 0)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn this_computers_connection_is_read_in_time() {
        // Whatever this computer says, it says it, or that it doesn't, without holding anything up.
        let asked = Instant::now();
        let said = super::platform::is_metered();
        eprintln!("metered: {said:?}, in {:?}", asked.elapsed());
        assert!(asked.elapsed() < Duration::from_secs(10));
    }
}
