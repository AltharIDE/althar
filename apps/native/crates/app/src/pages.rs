//! The app's web content (docs/plans/native.md, Webviews): one [`Web`] for every window, its helper started as the
//! first page opens and stopped a little after the last, CEF fetched into the profile's `web` folder the first time
//! (`althar_web::install`), through the shell's network (the system's proxy and certificates).
//!
//! What opens a page today is the test hooks' `page open` (hooks.rs); the runtime's tools reach pages through the
//! control channel once its page messages are typed in the contract (docs/plans/native.md, Processes), driving them
//! with [`althar_web::web::Devtools`] as Electron's main drove `webContents.debugger`.

use std::path::{Path, PathBuf};

use althar_web::install::{CDN, Installer, this_pin, url_of};
use althar_web::process::Launch;
use althar_web::web::Web;
use althar_web_view::PageView;
use althar_window::views::ThreadScreen;
use gpui_kit::{App, AppContext, Entity, Global};

/// The app's web content.
pub struct Pages {
    pub web: Web,
    /// Where CEF is fetched to and its profiles kept.
    pub data: PathBuf,
}

impl Global for Pages {}

/// Sets up web content for the profile; nothing starts until a page opens.
pub fn set_up(profile: &Path, cx: &mut App) {
    let data = profile.to_owned();
    let cache = data.join("web").join("cache");
    let program = Launch::beside_this(PathBuf::new(), PathBuf::new()).program;
    let web = Web::new(program, cache, std::process::id().to_string());
    let pages = Pages { web, data };
    if let Some(installer) = pages.installer()
        && let Some(dir) = installer.installed()
    {
        pages.web.set_cef(dir);
    }
    cx.set_global(pages);
}

impl Pages {
    /// What fetches CEF, where this platform has one.
    pub fn installer(&self) -> Option<Installer> {
        let pin = this_pin()?.clone();
        let cdn = std::env::var("ALTHAR_CEF_CDN").unwrap_or_else(|_| CDN.to_owned());
        let agent = althar_shell::net::agent_for(&url_of(&cdn, &pin), None);
        Some(Installer {
            data: self.data.clone(),
            pin,
            cdn,
            agent,
        })
    }
}

/// Opens a page beside the conversation on show, for its owner's profile.
pub fn open_beside(
    thread: &Entity<ThreadScreen>,
    url: String,
    owner: Option<String>,
    cx: &mut App,
) -> Entity<PageView> {
    let pages = cx.global::<Pages>();
    let web = pages.web.clone();
    let installer = pages.installer();
    let page = cx.new(|cx| PageView::new(web, url, owner, installer, cx));
    let shown = page.clone().into();
    thread.update(cx, |thread, cx| thread.set_beside(Some(shown), cx));
    page
}
