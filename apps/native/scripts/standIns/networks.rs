//! A stand-in for Windows' list of networks (`NetworkListManager`), which says there is none while the file `LOSE_NETWORK` names
//! is there, and one that reaches the internet else: for what the app says then, on a computer that has to keep its own. Registered
//! for the person alone (`HKCU\Software\Classes\CLSID`), it is made in place of Windows' in what they open.
//!
//!   rustc --edition 2024 --crate-type cdylib --crate-name networks -O networks.rs
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;

type Hr = i32;
const NOT_IMPLEMENTED: Hr = 0x8000_4001_u32 as Hr;
const NO_INTERFACE: Hr = 0x8000_4002_u32 as Hr;

/// A thing of COM's: where its methods are. Neither the list nor what makes it is ever let go, so neither counts who holds it.
#[repr(C)]
struct Object(&'static [usize; 24]);
static LIST: OnceLock<Object> = OnceLock::new();
static MAKES: OnceLock<Object> = OnceLock::new();

/// By the first part of the interface asked for: IUnknown, IClassFactory, IDispatch and INetworkListManager.
unsafe extern "system" fn itself(this: *mut c_void, of: *const u32, to: *mut *mut c_void) -> Hr {
    let known = [0, 1, 0x0002_0400, 0xdcb0_0000].contains(unsafe { &*of });
    unsafe { *to = if known { this } else { std::ptr::null_mut() } };
    if known { 0 } else { NO_INTERFACE }
}
unsafe extern "system" fn held(_: *mut c_void) -> u32 {
    1
}
unsafe extern "system" fn nothing() -> Hr {
    NOT_IMPLEMENTED
}
unsafe extern "system" fn made(
    _: *mut c_void,
    _: *mut c_void,
    _: *const c_void,
    to: *mut *mut c_void,
) -> Hr {
    // After IUnknown's three and IDispatch's four: GetNetworks, GetNetwork, GetNetworkConnections, GetNetworkConnection,
    // IsConnectedToInternet, IsConnected, and GetConnectivity.
    let list = LIST.get_or_init(|| object(&[(13, connectivity as *const () as usize)]));
    unsafe { *to = std::ptr::from_ref(list).cast_mut().cast() };
    0
}
/// `NLM_CONNECTIVITY`: disconnected, or the internet by IPv4.
unsafe extern "system" fn connectivity(_: *mut c_void, to: *mut u32) -> Hr {
    let gone = std::env::var_os("LOSE_NETWORK").is_some_and(|at| Path::new(&at).exists());
    unsafe { *to = if gone { 0 } else { 0x40 } };
    0
}

fn object(own: &[(usize, usize)]) -> Object {
    let mut methods = Box::new([nothing as *const () as usize; 24]);
    methods[0] = itself as *const () as usize;
    methods[1] = held as *const () as usize;
    methods[2] = held as *const () as usize;
    for (at, method) in own {
        methods[*at] = *method;
    }
    Object(Box::leak(methods))
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    _: *const c_void,
    of: *const u32,
    to: *mut *mut c_void,
) -> Hr {
    let makes = MAKES.get_or_init(|| object(&[(3, made as *const () as usize)]));
    unsafe { itself(std::ptr::from_ref(makes).cast_mut().cast(), of, to) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> Hr {
    1
}
