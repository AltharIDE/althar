//! What the window asks of the app itself (`althar_window::host::Host`, the renderer's `window.althar`): folders from the
//! system's picker, the repositories found where people keep code, each handed over as a grant and never by its path; the
//! app's preferences a screen changes; and pages for the person's browser.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use althar_shell::places::repositories::{
    FoundIds, code_home, find_repositories, places_for, shown_at, still_found,
};
use althar_shell::preferences::consent::do_not_track;
use althar_shell::services::{Services, packaged};
use althar_shell::system::clipboard::token_in;
use althar_window::host::{FoundRepositories, FoundRepository, Host, PickFor};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{App, AsyncApp, PathPromptOptions};

/// How long the runtime may take to grant a folder: it only keeps it, unless it is still starting.
const GRANT_WAIT: Duration = Duration::from_secs(30);

pub struct AppHost {
    services: Arc<Services>,
    /// The repositories offered, by the id the window has for each: only these are granted by id.
    found: Arc<FoundIds>,
    cx: AsyncApp,
}

impl AppHost {
    pub fn new(services: Arc<Services>, cx: &App) -> AppHost {
        AppHost {
            services,
            found: Arc::new(FoundIds::default()),
            cx: cx.to_async(),
        }
    }

    /// Work that touches the disk or waits on the runtime, off the window's thread.
    fn behind<A: Send + 'static>(
        &self,
        work: impl FnOnce() -> A + Send + 'static,
    ) -> BoxedLocal<A> {
        let doing = self.cx.background_executor().spawn(async move { work() });
        doing.boxed_local()
    }
}

/// The folder the person picks: the one a spec said, in a test build, else the system's picker's.
fn picking(purpose: PickFor, cx: &AsyncApp) -> BoxedLocal<Option<PathBuf>> {
    #[cfg(feature = "test-hooks")]
    if let Some(chosen) = crate::hooks::chosen_folders() {
        return async move { chosen.into_iter().next() }.boxed_local();
    }
    let folders = words().main.app.folders;
    let options = PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(
            match purpose {
                PickFor::Project => folders.repository,
                PickFor::Account => folders.account,
            }
            .into(),
        ),
    };
    let picked = cx.update(|cx| cx.prompt_for_paths(options));
    async move {
        match picked.await {
            Ok(Ok(paths)) => paths?.into_iter().next(),
            Ok(Err(error)) => {
                eprintln!("the folder picker didn't open: {error}");
                None
            }
            Err(_) => None,
        }
    }
    .boxed_local()
}

impl Host for AppHost {
    fn app_version(&self) -> Option<String> {
        Some(env!("CARGO_PKG_VERSION").to_owned())
    }

    fn pick_folder(&self, purpose: PickFor) -> BoxedLocal<Option<String>> {
        let picked = picking(purpose, &self.cx);
        let (services, executor) = (self.services.clone(), self.cx.background_executor().clone());
        async move {
            let path = picked.await?;
            executor
                .spawn(async move { services.allow_folder(&path, GRANT_WAIT) })
                .await
        }
        .boxed_local()
    }

    fn grant_dropped(&self, path: PathBuf) -> BoxedLocal<Option<String>> {
        let services = self.services.clone();
        // Only a folder on disk gets a grant.
        self.behind(move || {
            path.is_dir()
                .then(|| services.allow_folder(&path, GRANT_WAIT))
                .flatten()
        })
    }

    fn find_repositories(&self) -> BoxedLocal<Option<FoundRepositories>> {
        let ids = self.found.clone();
        self.behind(move || {
            let home = code_home();
            let found = find_repositories(&places_for(&home, cfg!(target_os = "macos")));
            Some(FoundRepositories {
                looked_in: found
                    .looked_in
                    .iter()
                    .map(|place| shown_at(place, &home))
                    .collect(),
                repositories: found
                    .repositories
                    .iter()
                    .map(|one| FoundRepository {
                        id: ids.id_of(one),
                        name: one.name.clone(),
                        place: shown_at(&one.path, &home),
                        branch: one.branch.clone(),
                        worked: one.worked,
                    })
                    .collect(),
            })
        })
    }

    fn grant_found(&self, id: &str) -> BoxedLocal<Option<String>> {
        let (services, found) = (self.services.clone(), self.found.found(id));
        self.behind(move || services.allow_folder(&still_found(&found?)?, GRANT_WAIT))
    }

    fn open_page(&self, url: &str) {
        // The window opens web pages alone, in the person's browser.
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return;
        }
        if let Err(error) = althar_shell::system::open::open_external(url) {
            eprintln!("the browser didn't open: {error}");
        }
    }

    fn clipboard_token(&self) -> Option<String> {
        let copied = self.cx.update(|cx| cx.read_from_clipboard())?;
        token_in(&copied.text()?)
    }

    fn crash_reports(&self) -> bool {
        self.services.preferences().now().crash_reports
    }

    fn set_crash_reports(&self, on: bool) -> bool {
        match self.services.preferences().set("crashReports", on.into()) {
            Ok(now) => {
                self.services
                    .preference_changed("crashReports", &now, packaged());
                true
            }
            Err(_) => false,
        }
    }

    fn do_not_track(&self) -> bool {
        do_not_track(&|name| std::env::var(name).ok())
    }
}
