//! A Mac's and Windows' microphones, by cpal, and whether the system lets Althar use one.

use std::str::FromStr;

use althar_client::dictation::{Microphone, Refused};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, DeviceId, ErrorKind, FromSample, SampleFormat, SizedSample};

use crate::dictation::recording::{Hearing, Source};

#[cfg(target_os = "macos")]
pub use mac::{ask, permission};
#[cfg(not(target_os = "macos"))]
pub use pc::{ask, permission};

fn refused(why: &cpal::Error) -> Refused {
    match why.kind() {
        ErrorKind::PermissionDenied => Refused::Denied,
        ErrorKind::DeviceNotAvailable => Refused::Missing,
        _ => Refused::Broken(why.to_string()),
    }
}

/// The microphones there are.
pub fn microphones() -> Vec<Microphone> {
    let Ok(devices) = cpal::default_host().input_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|device| {
            Some(Microphone {
                id: device.id().ok()?.to_string(),
                label: device.description().ok()?.name().to_owned(),
            })
        })
        .collect()
}

pub fn open(chosen: Option<&str>, hearing: Hearing) -> Result<Source, Refused> {
    let host = cpal::default_host();
    let device = match chosen {
        Some(id) => (DeviceId::from_str(id).ok()).and_then(|id| host.device_by_id(&id)),
        None => host.default_input_device(),
    }
    .ok_or(Refused::Missing)?;
    let format = device
        .default_input_config()
        .map_err(|why| refused(&why))?
        .sample_format();
    match format {
        SampleFormat::F32 => hear::<f32>(&device, hearing),
        SampleFormat::I16 => hear::<i16>(&device, hearing),
        SampleFormat::I32 => hear::<i32>(&device, hearing),
        SampleFormat::U8 => hear::<u8>(&device, hearing),
        other => Err(Refused::Broken(format!("a microphone's {other} samples"))),
    }
}

fn hear<T>(device: &Device, hearing: Hearing) -> Result<Source, Refused>
where
    T: SizedSample + 'static,
    f32: FromSample<T>,
{
    let config = (device.default_input_config())
        .map_err(|why| refused(&why))?
        .config();
    let (channels, rate) = (usize::from(config.channels).max(1), config.sample_rate);
    // Heard on the audio's thread, and lost on whichever one the system says so on.
    let hearing = std::sync::Arc::new(std::sync::Mutex::new(hearing));
    let losing = hearing.clone();
    let mut mono = Vec::new();
    let stream = device
        .build_input_stream::<T, _, _>(
            config,
            move |samples: &[T], _| {
                mono.clear();
                mono.extend(samples.chunks_exact(channels).map(|moment| {
                    let sum: f32 = moment
                        .iter()
                        .map(|sample| <f32 as FromSample<T>>::from_sample_(*sample))
                        .sum();
                    sum / channels as f32
                }));
                let mut hearing = hearing.lock().unwrap_or_else(|poison| poison.into_inner());
                hearing.heard(&mono, rate);
            },
            move |why| {
                // What it goes on after (a glitch, a thread without its priority) loses nothing.
                if matches!(
                    why.kind(),
                    ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
                ) {
                    let hearing = losing.lock().unwrap_or_else(|poison| poison.into_inner());
                    hearing.lost();
                }
            },
            None,
        )
        .map_err(|why| refused(&why))?;
    stream.play().map_err(|why| refused(&why))?;
    Ok(Box::new(stream))
}

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::mpsc;

    use althar_client::dictation::Permission;
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: &'static NSString;
    }

    /// `AVAuthorizationStatus`.
    pub fn permission() -> Permission {
        // SAFETY: AVCaptureDevice's own class method, which takes a media type and gives an NSInteger, on any thread.
        let status: isize = unsafe {
            msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio]
        };
        match status {
            0 => Permission::Ask,
            3 => Permission::Granted,
            _ => Permission::Denied,
        }
    }

    /// Has macOS ask the person, once ever, and waits for what they say.
    pub fn ask() -> bool {
        let (answer, answered) = mpsc::channel();
        let said = RcBlock::new(move |allowed: Bool| {
            let _ = answer.send(allowed.as_bool());
        });
        // SAFETY: as above; the block is copied by the call, and may be called on any thread, as a channel's sender is.
        let () = unsafe {
            msg_send![
                class!(AVCaptureDevice),
                requestAccessForMediaType: AVMediaTypeAudio,
                completionHandler: &*said
            ]
        };
        answered.recv().unwrap_or(false)
    }
}

#[cfg(not(target_os = "macos"))]
mod pc {
    use althar_client::dictation::Permission;
    use windows::Devices::Enumeration::{DeviceAccessInformation, DeviceAccessStatus, DeviceClass};

    /// Whether Windows lets desktop apps use the microphone.
    pub fn permission() -> Permission {
        let status = DeviceAccessInformation::CreateFromDeviceClass(DeviceClass::AudioCapture)
            .and_then(|access| access.CurrentStatus());
        match status {
            Ok(DeviceAccessStatus::DeniedByUser | DeviceAccessStatus::DeniedBySystem) => {
                Permission::Denied
            }
            _ => Permission::Granted,
        }
    }

    pub fn ask() -> bool {
        permission() == Permission::Granted
    }
}
