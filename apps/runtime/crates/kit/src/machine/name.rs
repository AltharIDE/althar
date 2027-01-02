//! What this computer calls itself on its network, as Node says it (`os.hostname()`): the name a profile's device is
//! first given (packages/runtime/src/store/instance/instance.ts).

/// This computer's name; empty where it doesn't say.
#[cfg(unix)]
pub fn name() -> String {
    rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned()
}

/// This computer's name; empty where it doesn't say.
#[cfg(windows)]
pub fn name() -> String {
    use windows_sys::Win32::System::SystemInformation::{
        ComputerNameDnsHostname, GetComputerNameExW,
    };

    // A host's name is at most 63 long, and one set by a policy at most 255, with its nul.
    let mut said = [0_u16; 256];
    let mut length = 256_u32;
    // SAFETY: it writes at most `length` of `said`, which it is told, and says how many it wrote.
    let answered =
        unsafe { GetComputerNameExW(ComputerNameDnsHostname, said.as_mut_ptr(), &raw mut length) };
    let written = usize::try_from(length).unwrap_or(0).min(said.len());
    if answered == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&said[..written])
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_computer_says_its_name() {
        assert!(!super::name().is_empty());
    }
}
