//! ALSA's microphones, where no PulseAudio or PipeWire answers, as Chromium goes on to them: by its library's plain C
//! functions (`pcm.h`, `control.h`), opened as they're needed.

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::ptr::null_mut;

use althar_client::dictation::{Microphone, RATE, Refused};
use libloading::Library;

use super::reading;
use super::system::{function, library};
use crate::dictation::recording::{Hearing, Source};

const CAPTURE: c_int = 1;
const FLOAT: c_int = if cfg!(target_endian = "little") {
    14
} else {
    15
};
const INTERLEAVED: c_int = 3;
/// How much the card may hold for us, in microseconds: a stall of ours up to it loses nothing.
const HELD: c_uint = 500_000;

type Pointer = *mut c_void;
type Open = unsafe extern "C" fn(*mut Pointer, *const c_char, c_int, c_int) -> c_int;
type SetParams =
    unsafe extern "C" fn(Pointer, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type Read = unsafe extern "C" fn(Pointer, Pointer, c_ulong) -> c_long;
type Recover = unsafe extern "C" fn(Pointer, c_int, c_int) -> c_int;
type Close = unsafe extern "C" fn(Pointer) -> c_int;

/// An open microphone, with the library its functions are in.
struct Pcm {
    pcm: Pointer,
    read: Read,
    recover: Recover,
    close: Close,
    _library: Library,
}

// SAFETY: it is only ever used by the one thread that has it; the library's API asks no more.
unsafe impl Send for Pcm {}

impl Pcm {
    /// Waits for the next moment: false where the microphone went.
    fn read(&mut self, samples: &mut [f32]) -> bool {
        let mut had = 0;
        while had < samples.len() {
            let left = &mut samples[had..];
            // SAFETY: the microphone is this one's, and the buffer as long as it is said to be; any bits are an f32.
            let read =
                unsafe { (self.read)(self.pcm, left.as_mut_ptr().cast(), left.len() as c_ulong) };
            match usize::try_from(read) {
                Ok(read) => had += read,
                // After a stall, or the computer's sleep, it goes on.
                // SAFETY: the same.
                Err(_) if unsafe { (self.recover)(self.pcm, read as c_int, 1) } >= 0 => {}
                Err(_) => return false,
            }
        }
        true
    }
}

impl Drop for Pcm {
    fn drop(&mut self) {
        // SAFETY: made by snd_pcm_open, and closed once.
        unsafe { (self.close)(self.pcm) };
    }
}

fn refused(error: c_int) -> Refused {
    match -error {
        libc::EACCES | libc::EPERM => Refused::Denied,
        libc::ENOENT | libc::ENODEV | libc::ENXIO => Refused::Missing,
        error => Refused::Broken(std::io::Error::from_raw_os_error(error).to_string()),
    }
}

fn pcm(chosen: Option<&str>) -> Result<Pcm, Refused> {
    let library = library("libasound.so.2")?;
    let name = CString::new(chosen.unwrap_or("default")).map_err(|_| Refused::Missing)?;
    // SAFETY: the functions' types are pcm.h's, and every pointer lives past the call.
    unsafe {
        let open: Open = function(&library, "snd_pcm_open")?;
        let set: SetParams = function(&library, "snd_pcm_set_params")?;
        let (read, recover, close) = (
            function(&library, "snd_pcm_readi")?,
            function(&library, "snd_pcm_recover")?,
            function(&library, "snd_pcm_close")?,
        );
        let mut opened = null_mut();
        let error = open(&mut opened, name.as_ptr(), CAPTURE, 0);
        if error < 0 {
            return Err(refused(error));
        }
        let pcm = Pcm {
            pcm: opened,
            read,
            recover,
            close,
            _library: library,
        };
        // One channel at our rate, which ALSA makes of what the card gives.
        match set(pcm.pcm, FLOAT, INTERLEAVED, 1, RATE, 1, HELD) {
            error if error < 0 => Err(refused(error)),
            _ => Ok(pcm),
        }
    }
}

pub fn open(chosen: Option<&str>, hearing: Hearing) -> Result<Source, Refused> {
    let mut pcm = pcm(chosen)?;
    reading(move |samples| pcm.read(samples), hearing)
}

/// The microphones there are, one for each card that has any.
pub fn microphones() -> Vec<Microphone> {
    list().unwrap_or_default()
}

fn list() -> Result<Vec<Microphone>, Refused> {
    let library = library("libasound.so.2")?;
    let mut found = Vec::new();
    // SAFETY: the functions' types are control.h's; the list ends with a null, and it and each word of it are freed once.
    unsafe {
        let hints: unsafe extern "C" fn(c_int, *const c_char, *mut *mut Pointer) -> c_int =
            function(&library, "snd_device_name_hint")?;
        let hint: unsafe extern "C" fn(Pointer, *const c_char) -> *mut c_char =
            function(&library, "snd_device_name_get_hint")?;
        let free: unsafe extern "C" fn(*mut Pointer) -> c_int =
            function(&library, "snd_device_name_free_hint")?;
        let said = |device: Pointer, what: &CStr| {
            let said = hint(device, what.as_ptr());
            (!said.is_null()).then(|| {
                let text = CStr::from_ptr(said).to_string_lossy().into_owned();
                libc::free(said.cast());
                text
            })
        };
        let mut devices: *mut Pointer = null_mut();
        if hints(-1, c"pcm".as_ptr(), &mut devices) < 0 || devices.is_null() {
            return Ok(found);
        }
        let mut at = devices;
        while !(*at).is_null() {
            let (name, about, way) = (said(*at, c"NAME"), said(*at, c"DESC"), said(*at, c"IOID"));
            found.extend(microphone(name, about, way.as_deref()));
            at = at.add(1);
        }
        free(devices);
    }
    Ok(found)
}

/// A device as a microphone, where it is one: each card is listed many ways, and `sysdefault` is the one that takes any
/// rate and may be heard by several programs at once.
fn microphone(
    name: Option<String>,
    about: Option<String>,
    way: Option<&str>,
) -> Option<Microphone> {
    let id = name.filter(|name| name.starts_with("sysdefault:"))?;
    // Neither way said is both.
    if way == Some("Output") {
        return None;
    }
    // The card and its device, then what this way of using it is.
    let label = about
        .as_deref()
        .and_then(|about| about.lines().next())
        .unwrap_or(&id)
        .to_owned();
    Some(Microphone { id, label })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use althar_client::dictation::Records;

    use super::*;
    use crate::dictation::{microphone, recording::Recording};

    #[test]
    fn a_card_is_listed_once_and_only_where_it_hears() {
        let some = |text: &str| Some(text.to_owned());
        let about = "HDA Intel PCH, ALC257 Analog\nDefault Audio Device";
        assert_eq!(
            microphone(some("sysdefault:CARD=PCH"), some(about), None),
            Some(Microphone {
                id: "sysdefault:CARD=PCH".into(),
                label: "HDA Intel PCH, ALC257 Analog".into(),
            })
        );
        assert_eq!(
            microphone(some("sysdefault:CARD=HDMI"), some(about), Some("Output")),
            None
        );
        for other in ["null", "default", "hw:CARD=PCH,DEV=0"] {
            assert_eq!(microphone(some(other), None, Some("Input")), None);
        }
    }

    /// Against ALSA's own library, where the run gives it a configuration whose `tone` reads a tone from a file
    /// (`ALSA_CONFIG_PATH`), and no PulseAudio answers: `ALTHAR_TEST_ALSA` is said beside it.
    #[test]
    fn hears_through_the_real_library() {
        if std::env::var_os("ALTHAR_TEST_ALSA").is_none() {
            return;
        }
        for chosen in [Some("tone"), None, Some("no-such-microphone")] {
            let (tell, frames) = mpsc::sync_channel(4);
            let recording =
                Recording::start(microphone::open, chosen, Box::new(()), move |frame| {
                    let _ = tell.try_send(frame);
                })
                .map(Box::new)
                .unwrap();
            let heard = frames.recv_timeout(Duration::from_secs(10)).unwrap();
            assert!((heard.rms - 0.35).abs() < 0.1, "{chosen:?}: {}", heard.rms);
            assert!(!recording.stop().is_empty());
        }
    }
}
