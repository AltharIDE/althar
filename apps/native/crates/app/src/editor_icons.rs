//! An editor's icon as Finder draws it, by its id, for Settings › Editor on a Mac (apps/desktop/src/main/system/system.ts,
//! `althar:editor-picture`, and runtime/editors.ts, `bundleOf`). Elsewhere an editor is drawn by its first letter.

use std::path::{Path, PathBuf};

use althar_window::shared::items::images::PICTURE_SCHEME;

/// The editors Althar knows, each by its bundle in /Applications or ~/Applications.
const BUNDLES: [(&str, &str); 13] = [
    ("cursor", "Cursor.app"),
    ("vscode", "Visual Studio Code.app"),
    ("windsurf", "Windsurf.app"),
    ("zed", "Zed.app"),
    ("sublime", "Sublime Text.app"),
    ("idea", "IntelliJ IDEA.app"),
    ("webstorm", "WebStorm.app"),
    ("pycharm", "PyCharm.app"),
    ("goland", "GoLand.app"),
    ("rustrover", "RustRover.app"),
    ("xcode", "Xcode.app"),
    ("nova", "Nova.app"),
    ("bbedit", "BBEdit.app"),
];
const FINDER: &str = "/System/Library/CoreServices/Finder.app";

/// Where an editor is on a Mac, by its id; none for one Althar doesn't know, or that isn't there.
fn bundle_of(id: &str, home: &Path, there: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    if id == "finder" {
        return Some(FINDER.into());
    }
    let (_, app) = BUNDLES.iter().find(|(known, _)| *known == id)?;
    [Path::new("/Applications").into(), home.join("Applications")]
        .into_iter()
        .map(|folder| folder.join(app))
        .find(|path| there(path))
}

/// The address an editor's icon is drawn from; none off a Mac, or where the editor isn't found.
pub fn address_of(id: &str, home: &Path) -> Option<String> {
    (cfg!(target_os = "macos") && bundle_of(id, home, Path::exists).is_some())
        .then(|| format!("{PICTURE_SCHEME}://editor/{id}"))
}

/// The icon at an address of one, as a PNG: none where the address is another's, and no bytes where none can be drawn.
pub fn at(address: &str) -> Option<Option<Vec<u8>>> {
    let (_, id) = address.split_once("://editor/")?;
    let home = crate::places::Places::here().home;
    Some(bundle_of(id, &home, Path::exists).and_then(|path| drawn(&path)))
}

/// The icon Finder draws a file with, 128 pixels wide or the next size up it has.
#[cfg(target_os = "macos")]
fn drawn(path: &Path) -> Option<Vec<u8>> {
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSString};

    autoreleasepool(|_| {
        // The app itself where this is a link to it, as Xcode's is where several are kept: a link's own has an arrow on it.
        let path = path.canonicalize().ok()?;
        let path = NSString::from_str(path.to_str()?);
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
        let all = NSBitmapImageRep::imageRepsWithData(&*icon.TIFFRepresentation()?);
        let sizes = (all.iter()).filter_map(|one| one.downcast::<NSBitmapImageRep>().ok());
        let mut sizes = sizes.collect::<Vec<_>>();
        sizes.sort_by_key(|one| one.pixelsWide());
        let fits = sizes.iter().find(|one| one.pixelsWide() >= 128);
        let one = fits.or(sizes.last())?;
        // SAFETY: a PNG takes no properties it needs.
        let png = unsafe {
            one.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        Some(png.to_vec())
    })
}

#[cfg(not(target_os = "macos"))]
fn drawn(_path: &Path) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editor_is_found_in_either_folder_a_mac_keeps_apps_in_and_finder_in_its_own() {
        let home = Path::new("/Users/robin");
        let own = Path::new("/Users/robin/Applications/Zed.app");
        assert_eq!(
            bundle_of("zed", home, |_| true),
            Some("/Applications/Zed.app".into())
        );
        assert_eq!(bundle_of("zed", home, |path| path == own), Some(own.into()));
        assert_eq!(bundle_of("zed", home, |_| false), None);
        assert_eq!(bundle_of("finder", home, |_| false), Some(FINDER.into()));
        assert_eq!(bundle_of("../../secret", home, |_| true), None);
        assert_eq!(at("althar-picture://still/finder"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finder_draws_its_own_icon_large_enough() {
        let png = drawn(Path::new(FINDER)).expect("Finder's icon");
        let picture = image::load_from_memory(&png).expect("a PNG");
        assert!(picture.width() >= 128, "{}", picture.width());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_to_an_app_is_drawn_as_the_app_without_a_links_arrow() {
        let link = std::env::temp_dir().join(format!("althar-link-{}.app", std::process::id()));
        std::os::unix::fs::symlink(FINDER, &link).expect("a link");
        let drawn_by_link = drawn(&link);
        std::fs::remove_file(&link).expect("the link gone");
        assert!(drawn_by_link.is_some());
        assert!(drawn_by_link == drawn(Path::new(FINDER)));
    }
}
