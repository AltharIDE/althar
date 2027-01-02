//! What system this computer runs, as it names itself: Ubuntu 24.04.1 LTS, macOS 26.1 (`systemName`,
//! packages/runtime/src/api/clients/workspaceFolders.ts).

/// The system by its name and version, read from the disk where it says it there.
#[cfg(target_os = "linux")]
pub fn system_name() -> String {
    let said = std::fs::read_to_string("/etc/os-release").ok();
    let pretty = said.as_deref().and_then(pretty_name);
    pretty.map_or_else(|| format!("Linux {}", release()), str::to_owned)
}

/// The system by its name and version, read from the disk where it says it there.
#[cfg(target_os = "macos")]
pub fn system_name() -> String {
    let said = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
        .unwrap_or_default();
    product_version(&said).map_or_else(|| "macOS".to_owned(), |version| format!("macOS {version}"))
}

/// The system by its name and version, read from the disk where it says it there.
#[cfg(windows)]
pub fn system_name() -> String {
    format!("Windows {}", release())
}

#[cfg(target_os = "linux")]
fn release() -> String {
    rustix::system::uname()
        .release()
        .to_string_lossy()
        .into_owned()
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn release() -> String {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

    let mut said = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(size_of::<OSVERSIONINFOW>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: it fills the struct it is given, whose size the struct says. It never fails.
    unsafe { RtlGetVersion(&raw mut said) };
    let OSVERSIONINFOW {
        dwMajorVersion: major,
        dwMinorVersion: minor,
        dwBuildNumber: build,
        ..
    } = said;
    format!("{major}.{minor}.{build}")
}

/// `/^PRETTY_NAME="?([^"\n]+)"?$/m`, of `/etc/os-release`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn pretty_name(said: &str) -> Option<&str> {
    said.split('\n').find_map(|line| {
        let name = line.strip_prefix("PRETTY_NAME=")?;
        let name = name.strip_prefix('"').unwrap_or(name);
        let name = name.strip_suffix('"').unwrap_or(name);
        (!name.is_empty() && !name.contains('"')).then_some(name)
    })
}

/// `/<key>ProductVersion<\/key>\s*<string>([^<]+)<\/string>/`, of macOS's own list of what it is.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn product_version(said: &str) -> Option<&str> {
    let (_, after) = said.split_once("<key>ProductVersion</key>")?;
    let (version, _) = after
        .trim_start()
        .strip_prefix("<string>")?
        .split_once("</string>")?;
    (!version.is_empty() && !version.contains('<')).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::{pretty_name, product_version, system_name};

    #[test]
    fn a_system_is_named_as_it_names_itself() {
        assert!(!system_name().is_empty());
        let said = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nID=ubuntu\n";
        assert_eq!(pretty_name(said), Some("Ubuntu 24.04.1 LTS"));
        assert_eq!(pretty_name("PRETTY_NAME=Alpine\n"), Some("Alpine"));
        assert_eq!(pretty_name("ID=arch\nPRETTY_NAME=\"\"\n"), None);
        let said = "<key>ProductName</key><string>macOS</string>\n\t<key>ProductVersion</key>\n\t<string>26.1</string>";
        assert_eq!(product_version(said), Some("26.1"));
        assert_eq!(product_version("<key>ProductName</key>"), None);
    }
}
