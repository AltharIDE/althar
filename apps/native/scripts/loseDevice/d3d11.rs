//! A `d3d11.dll` that stands before Windows' own, for what the app does when its graphics device is lost, as a driver that
//! resets loses it (lose.c is Linux's): each time the file `LOSE_DEVICE` names is there, every device made until then says it
//! was removed, and what was to present by one is refused, as Windows says both. Put beside the program, it is the one loaded.
//!
//!   rustc --edition 2024 --crate-type cdylib --crate-name d3d11 -O d3d11.rs
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::{LazyLock, Mutex};

type Com = *mut *mut *mut c_void;
type Hr = i32;
const REMOVED: Hr = 0x887A_0005_u32 as Hr;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn VirtualProtect(at: *mut c_void, size: usize, to: u32, was: *mut u32) -> i32;
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const FACTORY2: Guid = Guid(
    0x50c8_3a1c,
    0xe072,
    0x4c48,
    [0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0],
);

/// What was made, each with whether it is lost, by its address.
static MADE: LazyLock<Mutex<HashMap<usize, bool>>> = LazyLock::new(Mutex::default);
/// What each method was before it was put aside, by its place in memory.
static WAS: LazyLock<Mutex<HashMap<usize, usize>>> = LazyLock::new(Mutex::default);

fn said(what: &str) {
    eprintln!("LAYER: {what}");
}

fn proc(library: &str, name: &CStr) -> *mut c_void {
    let wide: Vec<u16> = library.encode_utf16().chain([0]).collect();
    unsafe { GetProcAddress(LoadLibraryW(wide.as_ptr()), name.as_ptr()) }
}

/// Has a method of everything of this one's kind go by `with`, once.
unsafe fn instead(object: Com, method: usize, with: *mut c_void) {
    unsafe {
        let slot = (*object).add(method);
        let mut was = WAS.lock().unwrap();
        if *slot == with {
            return;
        }
        was.insert(slot as usize, *slot as usize);
        let mut kept = 0;
        VirtualProtect(slot.cast(), 8, 4, &mut kept);
        *slot = with;
        VirtualProtect(slot.cast(), 8, kept, &mut kept);
    }
}

unsafe fn was(object: Com, method: usize) -> usize {
    unsafe { WAS.lock().unwrap()[&((*object).add(method) as usize)] }
}

fn made(object: Com) {
    MADE.lock().unwrap().insert(object as usize, false);
}

/// Whether one is lost, once what is asked for has been.
fn lost(object: Com) -> bool {
    let mut made = MADE.lock().unwrap();
    if let Some(asked) = std::env::var_os("LOSE_DEVICE")
        && std::fs::remove_file(asked).is_ok()
    {
        made.values_mut().for_each(|lost| *lost = true);
        said("device lost");
    }
    made.get(&(object as usize)).copied().unwrap_or(false)
}

unsafe extern "system" fn removed_reason(device: Com) -> Hr {
    if lost(device) {
        return REMOVED;
    }
    let real: unsafe extern "system" fn(Com) -> Hr =
        unsafe { std::mem::transmute(was(device, 39)) };
    unsafe { real(device) }
}

unsafe extern "system" fn present(chain: Com, sync: u32, flags: u32) -> Hr {
    if lost(chain) {
        return REMOVED;
    }
    let real: unsafe extern "system" fn(Com, u32, u32) -> Hr =
        unsafe { std::mem::transmute(was(chain, 8)) };
    unsafe { real(chain, sync, flags) }
}

unsafe fn chained(hr: Hr, chain: *mut Com) -> Hr {
    unsafe {
        if hr >= 0 && !chain.is_null() && !(*chain).is_null() {
            made(*chain);
            instead(*chain, 8, present as *mut c_void);
        }
    }
    hr
}

unsafe extern "system" fn for_window(
    factory: Com,
    device: Com,
    window: *mut c_void,
    says: *const c_void,
    full: *const c_void,
    output: *mut c_void,
    chain: *mut Com,
) -> Hr {
    type Real = unsafe extern "system" fn(
        Com,
        Com,
        *mut c_void,
        *const c_void,
        *const c_void,
        *mut c_void,
        *mut Com,
    ) -> Hr;
    unsafe {
        let real: Real = std::mem::transmute(was(factory, 15));
        chained(
            real(factory, device, window, says, full, output, chain),
            chain,
        )
    }
}

unsafe extern "system" fn for_composition(
    factory: Com,
    device: Com,
    says: *const c_void,
    output: *mut c_void,
    chain: *mut Com,
) -> Hr {
    type Real = unsafe extern "system" fn(Com, Com, *const c_void, *mut c_void, *mut Com) -> Hr;
    unsafe {
        let real: Real = std::mem::transmute(was(factory, 24));
        chained(real(factory, device, says, output, chain), chain)
    }
}

/// Every factory is of one kind, so one of them says where the methods are.
unsafe fn factories() {
    unsafe {
        let make = proc("dxgi.dll", c"CreateDXGIFactory1");
        if make.is_null() {
            return said("no factory to stand before");
        }
        let make: unsafe extern "system" fn(*const Guid, *mut Com) -> Hr =
            std::mem::transmute(make);
        let mut factory: Com = std::ptr::null_mut();
        if make(&FACTORY2, &mut factory) < 0 {
            return said("no factory to stand before");
        }
        instead(factory, 15, for_window as *mut c_void);
        instead(factory, 24, for_composition as *mut c_void);
        // It is never let go, so the methods stay where they are.
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn D3D11CreateDevice(
    adapter: *mut c_void,
    kind: i32,
    software: *mut c_void,
    flags: u32,
    levels: *const i32,
    count: u32,
    version: u32,
    device: *mut Com,
    level: *mut i32,
    context: *mut Com,
) -> Hr {
    type Real = unsafe extern "system" fn(
        *mut c_void,
        i32,
        *mut c_void,
        u32,
        *const i32,
        u32,
        u32,
        *mut Com,
        *mut i32,
        *mut Com,
    ) -> Hr;
    unsafe {
        let real: Real =
            std::mem::transmute(proc(r"C:\Windows\System32\d3d11.dll", c"D3D11CreateDevice"));
        let hr = real(
            adapter, kind, software, flags, levels, count, version, device, level, context,
        );
        if hr >= 0 && !device.is_null() && !(*device).is_null() {
            factories();
            made(*device);
            instead(*device, 39, removed_reason as *mut c_void);
            said("device made");
        }
        hr
    }
}

/// What else Windows' own parts ask of the library by its name, which finds this one: handed on as it is.
macro_rules! handed_on {
    ($($name:ident),*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(from: *mut c_void, to: *mut *mut c_void) -> Hr {
            type Real = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hr;
            const NAME: &str = concat!(stringify!($name), "\0");
            unsafe {
                let real: Real = std::mem::transmute(proc(
                    r"C:\Windows\System32\d3d11.dll",
                    CStr::from_ptr(NAME.as_ptr().cast()),
                ));
                real(from, to)
            }
        }
    )*};
}
handed_on!(
    CreateDirect3D11DeviceFromDXGIDevice,
    CreateDirect3D11SurfaceFromDXGISurface
);
