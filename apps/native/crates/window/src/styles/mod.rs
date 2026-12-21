//! The window's own CSS modules (`apps/desktop/src/renderer`'s `*.module.css`), as `apps/native/scripts/css.ts`
//! compiles them (`compiled.txt`): read by the kit's engine as the kit's are (`el(&STYLES, "class")`), each by its path
//! under `apps/desktop/src` (`renderer/features/workspaces/ManageWorkspaces.module.css`), and ranked after every one of
//! the kit's, in the order the window's bundle loads them, so a screen's rule wins over a kit part's of the same
//! specificity, as it does in Electron's window.

use althar_kit::css::sheet::{self, Module};

const COMPILED: &str = include_str!("compiled.txt");

/// Adds the window's sheets to the engine's, once, before any screen draws.
pub fn register() {
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    REGISTERED.call_once(|| sheet::register(COMPILED));
}

/// A screen's CSS module, by its path under `apps/desktop/src/renderer`:
/// `static STYLES: Module = styles::module("features/workspaces/ManageWorkspaces.module.css");`
pub const fn module(path: &'static str) -> Module {
    Module::new(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every one of the window's sheets is read whole, each selector and condition, ranked after the kit's.
    #[test]
    fn reads_every_sheet_of_the_window_after_the_kits() {
        register();
        let kits_last = sheet::paths()
            .into_iter()
            .filter(|path| !path.starts_with("renderer/"))
            .filter_map(|path| sheet::sheet(path).map(|sheet| sheet.rank))
            .max()
            .unwrap_or_default();
        let mut unread = Vec::new();
        let mut read = 0;
        for path in sheet::paths()
            .into_iter()
            .filter(|path| path.starts_with("renderer/"))
        {
            let sheet = sheet::sheet(path).expect(path);
            read += 1;
            unread.extend(sheet.unread.iter().map(|what| format!("{path}: {what}")));
            assert!(sheet.rank > kits_last, "{path} stands after the kit's");
        }
        assert_eq!(read, 56, "the renderer's 56 modules");
        assert!(
            unread.is_empty(),
            "{} unread:\n{}",
            unread.len(),
            unread.join("\n")
        );
    }
}
