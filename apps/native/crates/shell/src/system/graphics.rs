//! Which of a Linux computer's graphics drivers the window has loaded.
//!
//! To list the cards there are, Vulkan's loader opens every driver installed, and holds each for as long as the app
//! runs: Mesa's packages install one for every maker, 12 MB of them for cards that aren't there. The loader is told to
//! pass over those whose card this computer hasn't, before it is asked anything; one it isn't known for sure to lack
//! is loaded as before.

use std::ffi::{OsStr, OsString};
use std::path::Path;

/// What the loader reads the drivers to pass over from, by their manifests' names (1.3.234 and later; an older one
/// loads them all).
const PASSED_OVER: &str = "VK_LOADER_DRIVERS_DISABLE";

/// What says which drivers to load, where the person or their distribution does: theirs is left as it is.
const SAID: [&str; 5] = [
    PASSED_OVER,
    "VK_LOADER_DRIVERS_SELECT",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
];

/// Mesa's drivers for the cards of one maker, by their manifests, and the maker as a card's PCI address says it.
const MAKERS: [(&str, &[&str]); 4] = [
    ("0x10de", &["nouveau_icd*"]),
    ("0x1002", &["radeon_icd*"]),
    ("0x8086", &["intel_icd*", "intel_hasvk_icd*"]),
    // A virtual machine's.
    ("0x1af4", &["virtio_icd*", "gfxstream_vk_icd*"]),
];

/// The drivers to pass over where `class` (`/sys/class`) says which cards there are; none where it can't be read. `pc`:
/// whether its processor is x86-64's.
fn absent(class: &Path, pc: bool) -> Vec<&'static str> {
    if !class.is_dir() {
        return Vec::new();
    }
    let mut makers = Vec::new();
    // With no card at all, the folder isn't there either.
    match std::fs::read_dir(class.join("drm")) {
        Ok(cards) => {
            for card in cards.flatten() {
                // Its connectors stand beside it, by its name and theirs (`card0-DP-1`).
                let name = card.file_name().to_string_lossy().into_owned();
                let number = name.strip_prefix("card").unwrap_or_default();
                if number.is_empty() || !number.bytes().all(|digit| digit.is_ascii_digit()) {
                    continue;
                }
                let device = card.path().join("device");
                match std::fs::read_to_string(device.join("vendor")) {
                    Ok(maker) => makers.push(maker.trim().to_ascii_lowercase()),
                    // On no PCI bus. A PC's is the screen its firmware set up, or a virtual machine's, which none of
                    // these drivers draws on; a board's own may be any of theirs.
                    Err(_) if pc => {}
                    Err(_) => return Vec::new(),
                }
            }
        }
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Vec::new(),
    }
    let passed = MAKERS
        .iter()
        .filter(|(maker, _)| !makers.iter().any(|one| one == maker))
        .flat_map(|(_, drivers)| drivers.iter().copied());
    // Apple's cards are in Apple's own computers, none of them x86-64's.
    let apple = pc.then_some("asahi_icd*");
    passed.chain(apple).collect()
}

/// Has the loader pass over the drivers of cards this computer hasn't.
///
/// # Safety
///
/// Sets a variable of the environment: nothing else may run yet.
pub unsafe fn load_only_its_drivers() {
    if SAID.iter().any(|name| std::env::var_os(name).is_some()) {
        return;
    }
    let absent = absent(Path::new("/sys/class"), cfg!(target_arch = "x86_64"));
    if !absent.is_empty() {
        // SAFETY: the caller's.
        unsafe { std::env::set_var(PASSED_OVER, absent.join(",")) };
        OURS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

static OURS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a variable of the environment is what the app told its own loader, which nothing it starts should hear.
pub fn is_ours(name: &OsStr) -> bool {
    name == PASSED_OVER && OURS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The environment the app was started in, for what it starts.
pub fn given() -> impl Iterator<Item = (OsString, OsString)> {
    std::env::vars_os().filter(|(name, _)| !is_ours(name))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::absent;

    fn card(class: &std::path::Path, name: &str, maker: Option<&str>) {
        let device = class.join("drm").join(name).join("device");
        fs::create_dir_all(&device).unwrap();
        if let Some(maker) = maker {
            fs::write(device.join("vendor"), format!("{maker}\n")).unwrap();
        }
    }

    #[test]
    fn the_drivers_of_cards_that_are_there_are_loaded() {
        let sys = tempfile::tempdir().unwrap();
        card(sys.path(), "card0", Some("0x8086"));
        card(sys.path(), "card1", Some("0x10de"));
        card(sys.path(), "card1-DP-1", None);
        let passed = absent(sys.path(), true);
        assert!(passed.contains(&"radeon_icd*") && passed.contains(&"virtio_icd*"));
        assert!(
            !passed
                .iter()
                .any(|one| one.starts_with("intel") || one.starts_with("nouveau"))
        );
        // The processor's own is never among them, nor one of a maker's not known here.
        assert!(
            !passed
                .iter()
                .any(|one| one.starts_with("lvp") || one.starts_with("nvidia"))
        );
    }

    #[test]
    fn with_no_card_none_of_theirs_is() {
        let sys = tempfile::tempdir().unwrap();
        assert!(absent(sys.path(), true).contains(&"nouveau_icd*"));
    }

    #[test]
    fn where_the_card_isnt_known_all_are() {
        let sys = tempfile::tempdir().unwrap();
        card(sys.path(), "card0", None);
        assert!(absent(sys.path(), false).is_empty(), "a board's own");
        assert!(
            absent(sys.path(), true).contains(&"radeon_icd*"),
            "a PC's plain screen"
        );
        assert!(absent(&sys.path().join("nowhere"), true).is_empty());
    }
}
