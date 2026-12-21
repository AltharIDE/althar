//! What this computer is called on screen, by the system Althar runs on (`shared/words/device.ts`, which the renderer
//! reads from the kit's `foundations/device.ts`): the words are `words().kit.foundations.devices`.

use althar_words::{types::DeviceWords, words};

/// A system Althar runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    /// The system Node's name is, where Althar knows it; any other is a computer with Linux, as the web's words say.
    pub fn of(node_name: &str) -> Platform {
        match node_name {
            "darwin" => Platform::Mac,
            "win32" => Platform::Windows,
            _ => Platform::Linux,
        }
    }

    pub fn native() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }

    pub fn words(self) -> &'static DeviceWords {
        let devices = &words().kit.foundations.devices;
        match self {
            Platform::Mac => &devices.mac,
            Platform::Windows => &devices.windows,
            Platform::Linux => &devices.linux,
        }
    }
}

/// The system Althar runs on.
pub fn platform() -> Platform {
    Platform::native()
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
    use super::device_words;

    #[test]
    fn names_each_system_s_computer() {
        assert_eq!(device_words("darwin").this, "this Mac");
        assert_eq!(device_words("linux").this, "this computer");
        assert_eq!(device_words("win32").this, "this PC");
    }
}
