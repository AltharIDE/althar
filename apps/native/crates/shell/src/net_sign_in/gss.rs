//! GSSAPI, by its library as the system has it, found as the app runs as Chromium found it: macOS' framework, and MIT's or
//! Heimdal's on Linux, where a computer may have none. By SPNEGO ("Negotiate"), with the ticket the person has already.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;
use std::sync::OnceLock;

use super::SignsIn;

/// A name for a kind of thing: its bytes. Laid out as every GSSAPI has it on the systems Althar is made for (an Intel
/// Mac's packs it, and has no Althar).
#[repr(C)]
struct Oid {
    length: u32,
    elements: *const c_void,
}

#[repr(C)]
struct Bytes {
    length: usize,
    value: *mut c_void,
}

impl Bytes {
    fn of(bytes: &[u8]) -> Bytes {
        Bytes {
            length: bytes.len(),
            value: bytes.as_ptr().cast_mut().cast(),
        }
    }

    const NONE: Bytes = Bytes {
        length: 0,
        value: ptr::null_mut(),
    };
}

/// 1.3.6.1.5.5.2.
const SPNEGO: &[u8] = b"\x2b\x06\x01\x05\x05\x02";
/// 1.2.840.113554.1.2.1.4: a service at a host, `HTTP@proxy`.
const SERVICE: &[u8] = b"\x2a\x86\x48\x86\xf7\x12\x01\x02\x01\x04";

type Handle = *mut c_void;
type ImportName = unsafe extern "C" fn(*mut u32, *const Bytes, *const Oid, *mut Handle) -> u32;
type InitContext = unsafe extern "C" fn(
    *mut u32,
    Handle,
    *mut Handle,
    Handle,
    *const Oid,
    u32,
    u32,
    *const c_void,
    *const Bytes,
    *mut *const Oid,
    *mut Bytes,
    *mut u32,
    *mut u32,
) -> u32;
type ReleaseBytes = unsafe extern "C" fn(*mut u32, *mut Bytes) -> u32;
type ReleaseName = unsafe extern "C" fn(*mut u32, *mut Handle) -> u32;
type DeleteContext = unsafe extern "C" fn(*mut u32, *mut Handle, *mut Bytes) -> u32;

struct Library {
    import_name: ImportName,
    init_context: InitContext,
    release_bytes: ReleaseBytes,
    release_name: ReleaseName,
    delete_context: DeleteContext,
}

#[cfg(target_os = "macos")]
const NAMES: &[&CStr] = &[c"/System/Library/Frameworks/GSS.framework/GSS"];
/// As Chromium looked for it.
#[cfg(not(target_os = "macos"))]
const NAMES: &[&CStr] = &[
    c"libgssapi_krb5.so.2",
    c"libgssapi.so.4",
    c"libgssapi.so.2",
    c"libgssapi.so.1",
];

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            NAMES.iter().find_map(|name| {
                // SAFETY: the system's own library, by its name; kept open for as long as the app runs.
                let open = unsafe {
                    libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL as c_int)
                };
                if open.is_null() {
                    return None;
                }
                let of = |name: &CStr| -> Option<*mut c_void> {
                    let name: *const c_char = name.as_ptr();
                    // SAFETY: an open library, and a name that ends.
                    let found = unsafe { libc::dlsym(open, name) };
                    (!found.is_null()).then_some(found)
                };
                // SAFETY: each is the function RFC 2744 names, with the shape it gives it.
                unsafe {
                    Some(Library {
                        import_name: std::mem::transmute::<*mut c_void, ImportName>(of(
                            c"gss_import_name",
                        )?),
                        init_context: std::mem::transmute::<*mut c_void, InitContext>(of(
                            c"gss_init_sec_context",
                        )?),
                        release_bytes: std::mem::transmute::<*mut c_void, ReleaseBytes>(of(
                            c"gss_release_buffer",
                        )?),
                        release_name: std::mem::transmute::<*mut c_void, ReleaseName>(of(
                            c"gss_release_name",
                        )?),
                        delete_context: std::mem::transmute::<*mut c_void, DeleteContext>(of(
                            c"gss_delete_sec_context",
                        )?),
                    })
                }
            })
        })
        .as_ref()
}

struct Negotiates {
    library: &'static Library,
    name: Handle,
    context: Handle,
    /// The system has said all it has to.
    done: bool,
}

pub(super) fn begin(kind: &str, host: &str) -> Option<Box<dyn SignsIn>> {
    if kind != "Negotiate" {
        return None;
    }
    let library = library()?;
    let service = format!("HTTP@{host}");
    let kind = Oid {
        length: SERVICE.len() as u32,
        elements: SERVICE.as_ptr().cast(),
    };
    let (mut minor, mut name) = (0, ptr::null_mut());
    // SAFETY: what is read outlives the call, and the name it gives is let go as this drops.
    let failed = unsafe {
        (library.import_name)(&mut minor, &Bytes::of(service.as_bytes()), &kind, &mut name)
    };
    (failed == 0 && !name.is_null()).then(|| {
        Box::new(Negotiates {
            library,
            name,
            context: ptr::null_mut(),
            done: false,
        }) as Box<dyn SignsIn>
    })
}

impl SignsIn for Negotiates {
    fn next(&mut self, said: Option<&[u8]>) -> Option<Vec<u8>> {
        /// Any error is in the high half; the low says it isn't over.
        const ERRORS: u32 = 0xffff_0000;
        const GOES_ON: u32 = 1;
        if self.done {
            return None;
        }
        let spnego = Oid {
            length: SPNEGO.len() as u32,
            elements: SPNEGO.as_ptr().cast(),
        };
        let given = said.map(Bytes::of);
        let mut token = Bytes::NONE;
        let mut minor = 0;
        // SAFETY: what is read outlives the call; the context is this sign-in's own, and the token copied and let go.
        let (major, token) = unsafe {
            let major = (self.library.init_context)(
                &mut minor,
                ptr::null_mut(),
                &mut self.context,
                self.name,
                &spnego,
                0,
                0,
                ptr::null(),
                given.as_ref().map_or(ptr::null(), ptr::from_ref),
                ptr::null_mut(),
                &mut token,
                ptr::null_mut(),
                ptr::null_mut(),
            );
            let copied = match token.value.is_null() {
                true => Vec::new(),
                false => {
                    std::slice::from_raw_parts(token.value.cast::<u8>(), token.length).to_vec()
                }
            };
            (self.library.release_bytes)(&mut minor, &mut token);
            (major, copied)
        };
        self.done = major & GOES_ON == 0;
        (major & ERRORS == 0 && !token.is_empty()).then_some(token)
    }
}

impl Drop for Negotiates {
    fn drop(&mut self) {
        let mut minor = 0;
        // SAFETY: both are this sign-in's own, let go once.
        unsafe {
            if !self.context.is_null() {
                (self.library.delete_context)(&mut minor, &mut self.context, ptr::null_mut());
            }
            (self.library.release_name)(&mut minor, &mut self.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_has_the_library_and_names_the_proxy_by_it() {
        // A Mac always has it; a Linux computer may not, and then signs in to nothing.
        if cfg!(target_os = "macos") {
            assert!(library().is_some());
        }
        assert_eq!(
            begin("Negotiate", "proxy.company.example").is_some(),
            library().is_some()
        );
        assert!(begin("NTLM", "proxy.company.example").is_none());
    }
}
