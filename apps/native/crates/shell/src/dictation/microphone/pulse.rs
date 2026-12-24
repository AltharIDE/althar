//! PulseAudio's microphones, by its client libraries' plain C functions (`simple.h`, `context.h`, `introspect.h`).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use althar_client::dictation::{Microphone, Permission, RATE, Refused};
use libloading::Library;

use super::Stopping;
use crate::dictation::recording::{FRAME, Hearing, Source};

/// Linux has no such setting.
pub fn permission() -> Permission {
    Permission::Granted
}

pub fn ask() -> bool {
    true
}

const RECORD: c_int = 2;
const FLOAT32_LE: c_int = 5;
const FLOAT32_BE: c_int = 6;
const ACCESS: c_int = 1;
const NO_ENTITY: c_int = 5;

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

type SimpleNew = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const SampleSpec,
    *const c_void,
    *const BufferAttr,
    *mut c_int,
) -> *mut c_void;
type SimpleRead = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut c_int) -> c_int;
type SimpleFree = unsafe extern "C" fn(*mut c_void);

fn library(name: &str) -> Result<Library, Refused> {
    // SAFETY: PulseAudio's own library, which does nothing as it is loaded but set itself up.
    unsafe { Library::new(name) }.map_err(|why| Refused::Broken(why.to_string()))
}

/// A function of a library's.
///
/// # Safety
/// `T` is the function's type, and the library outlives every call of it.
unsafe fn function<T: Copy>(library: &Library, name: &str) -> Result<T, Refused> {
    // SAFETY: the caller's.
    unsafe { library.get::<T>(name.as_bytes()) }
        .map(|function| *function)
        .map_err(|why| Refused::Broken(why.to_string()))
}

/// A recording stream of PulseAudio's simple API, with the library its functions are in.
struct Stream {
    stream: *mut c_void,
    read: SimpleRead,
    free: SimpleFree,
    _library: Library,
}

// SAFETY: the stream is only ever used by the one thread that has it; the library's API asks no more.
unsafe impl Send for Stream {}

impl Stream {
    /// Waits for the next moment: false where the microphone went.
    fn read(&mut self, samples: &mut [f32]) -> bool {
        // SAFETY: the stream is this one's, and the buffer as long as it is said to be; any bits are an f32.
        let read = unsafe {
            (self.read)(
                self.stream,
                samples.as_mut_ptr().cast(),
                size_of_val(samples),
                null_mut(),
            )
        };
        read >= 0
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: made by pa_simple_new, and freed once.
        unsafe { (self.free)(self.stream) };
    }
}

fn stream(source: Option<&str>) -> Result<Stream, Refused> {
    let library = library("libpulse-simple.so.0")?;
    let source = source
        .map(CString::new)
        .transpose()
        .map_err(|_| Refused::Missing)?;
    let format = if cfg!(target_endian = "little") {
        FLOAT32_LE
    } else {
        FLOAT32_BE
    };
    let spec = SampleSpec {
        format,
        rate: RATE,
        channels: 1,
    };
    // Handed over a moment at a time, rather than by the two seconds the server would hold.
    let buffer = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: (FRAME * size_of::<f32>()) as u32,
    };
    let mut error = 0;
    // SAFETY: the functions' types are simple.h's, and every pointer lives past the call.
    unsafe {
        let new: SimpleNew = function(&library, "pa_simple_new")?;
        let (read, free) = (
            function(&library, "pa_simple_read")?,
            function(&library, "pa_simple_free")?,
        );
        let stream = new(
            null(),
            c"Althar".as_ptr(),
            RECORD,
            source.as_ref().map_or(null(), |source| source.as_ptr()),
            c"Dictation".as_ptr(),
            &spec,
            null(),
            &buffer,
            &mut error,
        );
        if stream.is_null() {
            return Err(match error {
                ACCESS => Refused::Denied,
                NO_ENTITY => Refused::Missing,
                _ => Refused::Broken(format!("PulseAudio's error {error}")),
            });
        }
        Ok(Stream {
            stream,
            read,
            free,
            _library: library,
        })
    }
}

pub fn open(chosen: Option<&str>, mut hearing: Hearing) -> Result<Source, Refused> {
    let mut stream = stream(chosen)?;
    let stopped = Arc::new(AtomicBool::new(false));
    let stopping = stopped.clone();
    thread::Builder::new()
        .name("althar-microphone".into())
        .spawn(move || {
            let mut samples = [0f32; FRAME];
            while !stopped.load(Ordering::Relaxed) {
                if !stream.read(&mut samples) {
                    hearing.lost();
                    return;
                }
                hearing.heard(&samples, RATE);
            }
        })
        .map_err(|why| Refused::Broken(why.to_string()))?;
    Ok(Box::new(Stopping(stopping)))
}

const READY: c_int = 4;
const FAILED: c_int = 5;
const RUNNING: c_int = 0;
/// Only where it runs already.
const NO_AUTOSPAWN: c_int = 1;
/// How long the server is waited for: a list, which is asked again.
const LIST_WITHIN: Duration = Duration::from_secs(3);

/// The start of `pa_source_info`, all that is read of it.
#[repr(C)]
struct SourceInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
}

type Pointer = *mut c_void;
type Of<R> = unsafe extern "C" fn(Pointer) -> R;
type OnSource = unsafe extern "C" fn(Pointer, *const SourceInfo, c_int, Pointer);

unsafe extern "C" fn on_source(_: Pointer, info: *const SourceInfo, end: c_int, into: Pointer) {
    if end != 0 || info.is_null() || into.is_null() {
        return;
    }
    // SAFETY: the server's list, whose strings live as long as this call, and `into` the list `microphones` holds.
    let (info, into) = unsafe { (&*info, &mut *into.cast::<Vec<Microphone>>()) };
    let said = |text: *const c_char| {
        (!text.is_null()).then(|| {
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        })
    };
    // What a speaker plays is a source too, and no microphone.
    if let Some(id) = said(info.name).filter(|id| !id.ends_with(".monitor")) {
        let label = said(info.description).unwrap_or_else(|| id.clone());
        into.push(Microphone { id, label });
    }
}

/// The microphones there are; none where there is no server to ask.
pub fn microphones() -> Vec<Microphone> {
    list().unwrap_or_default()
}

fn list() -> Result<Vec<Microphone>, Refused> {
    let library = library("libpulse.so.0")?;
    let mut found: Vec<Microphone> = Vec::new();
    let by = Instant::now() + LIST_WITHIN;
    // SAFETY: the functions' types are the headers', everything made is let go before the library is, and `found` outlives
    // the loop that fills it.
    unsafe {
        let loop_new: unsafe extern "C" fn() -> Pointer = function(&library, "pa_mainloop_new")?;
        let loop_free: Of<()> = function(&library, "pa_mainloop_free")?;
        let loop_api: Of<Pointer> = function(&library, "pa_mainloop_get_api")?;
        let iterate: unsafe extern "C" fn(Pointer, c_int, *mut c_int) -> c_int =
            function(&library, "pa_mainloop_iterate")?;
        let context_new: unsafe extern "C" fn(Pointer, *const c_char) -> Pointer =
            function(&library, "pa_context_new")?;
        let connect: unsafe extern "C" fn(Pointer, *const c_char, c_int, *const c_void) -> c_int =
            function(&library, "pa_context_connect")?;
        let state: Of<c_int> = function(&library, "pa_context_get_state")?;
        let disconnect: Of<()> = function(&library, "pa_context_disconnect")?;
        let context_unref: Of<()> = function(&library, "pa_context_unref")?;
        let ask: unsafe extern "C" fn(Pointer, OnSource, Pointer) -> Pointer =
            function(&library, "pa_context_get_source_info_list")?;
        let asked: Of<c_int> = function(&library, "pa_operation_get_state")?;
        let operation_unref: Of<()> = function(&library, "pa_operation_unref")?;

        let main = loop_new();
        if main.is_null() {
            return Ok(found);
        }
        let context = context_new(loop_api(main), c"Althar".as_ptr());
        if !context.is_null() {
            // Whether to go on: turns the loop, and waits a moment where it had nothing to do.
            let turn = || {
                let turned = iterate(main, 0, null_mut());
                if turned == 0 {
                    thread::sleep(Duration::from_millis(1));
                }
                turned >= 0 && Instant::now() < by
            };
            let mut going = connect(context, null(), NO_AUTOSPAWN, null()) >= 0;
            while going && state(context) < READY {
                going = turn();
            }
            if going && state(context) < FAILED {
                let asking = ask(context, on_source, (&raw mut found).cast());
                if !asking.is_null() {
                    while asked(asking) == RUNNING && state(context) == READY && turn() {}
                    operation_unref(asking);
                }
            }
            disconnect(context);
            context_unref(context);
        }
        loop_free(main);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use althar_client::dictation::Records;

    use super::*;
    use crate::dictation::recording::Recording;

    /// Against a real server, where a run has one: `ALTHAR_TEST_MICROPHONE` names a source of it that plays a tone.
    #[test]
    fn hears_a_real_servers_microphone() {
        let Ok(source) = std::env::var("ALTHAR_TEST_MICROPHONE") else {
            return;
        };
        let found = microphones();
        assert!(
            found
                .iter()
                .any(|one| one.id == source && !one.label.is_empty()),
            "{found:?}"
        );
        assert!(found.iter().all(|one| !one.id.ends_with(".monitor")));
        for chosen in [Some(&*source), None, Some("no-such-microphone")] {
            let (tell, frames) = mpsc::channel();
            let recording = Recording::start(open, chosen, Box::new(()), move |frame| {
                let _ = tell.send(frame);
            })
            .map(Box::new)
            .unwrap();
            let loud = (0..100).any(|_| {
                (frames.recv_timeout(Duration::from_secs(10)).unwrap().rms - 0.35).abs() < 0.1
            });
            assert!(loud, "{chosen:?} hears nothing");
            assert!(!recording.stop().is_empty());
        }
    }
}
