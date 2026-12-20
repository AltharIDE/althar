//! `foundations/device.ts`: what this computer is called on screen, by the system Althar runs on (a Mac, a PC with
//! Windows, or a computer with Linux) and where each keeps an app's count. The system never changes while the window is
//! open; the gallery draws on a Mac, as Storybook does ([`pretend`]). The keys of the system are in
//! [`keys`](super::keys).

use std::sync::atomic::{AtomicU8, Ordering};

use althar_words::{types::DeviceWords, words};

/// A system Althar runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Platform {
    Mac = 1,
    Windows,
    Linux,
}

impl Platform {
    /// As Node names it: darwin, win32, linux.
    pub fn node_name(self) -> &'static str {
        match self {
            Platform::Mac => "darwin",
            Platform::Windows => "win32",
            Platform::Linux => "linux",
        }
    }

    /// The system Node's name is, where Althar knows it; any other is a computer with Linux, as the web's words say.
    pub fn of(node_name: &str) -> Platform {
        match node_name {
            "darwin" => Platform::Mac,
            "win32" => Platform::Windows,
            _ => Platform::Linux,
        }
    }

    /// The system this build runs on.
    pub fn native() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }

    /// The words for its computers, read when asked, in the locale in use.
    pub fn words(self) -> &'static DeviceWords {
        let devices = &words().kit.foundations.devices;
        match self {
            Platform::Mac => &devices.mac,
            Platform::Windows => &devices.windows,
            Platform::Linux => &devices.linux,
        }
    }
}

/// The system drawn for, where something set it; else this build's own.
static PRETENDED: AtomicU8 = AtomicU8::new(0);

/// Draws as on another system from now on: the gallery draws on a Mac, as Storybook does, wherever it runs.
pub fn pretend(platform: Platform) {
    PRETENDED.store(platform as u8, Ordering::Relaxed);
}

/// The system Althar runs on.
pub fn platform() -> Platform {
    match PRETENDED.load(Ordering::Relaxed) {
        1 => Platform::Mac,
        2 => Platform::Windows,
        3 => Platform::Linux,
        _ => Platform::native(),
    }
}

/// The words for a system's computer, by Node's name for it.
pub fn device_words(platform: &str) -> &'static DeviceWords {
    Platform::of(platform).words()
}

/// The words for this computer.
pub fn device() -> &'static DeviceWords {
    platform().words()
}

#[cfg(test)]
mod tests {
    use super::{Platform, device_words};

    /// keys.test.ts' "this computer": named by the system the window runs on.
    #[test]
    fn this_computer_is_named_by_its_system() {
        assert_eq!(device_words("linux").this, "this computer");
        assert_eq!(device_words("win32").this, "this PC");
        assert_eq!(device_words("darwin").this, "this Mac");
        assert_eq!(Platform::Mac.words().this, "this Mac");
        assert_eq!(Platform::of("darwin").node_name(), "darwin");
    }
}
