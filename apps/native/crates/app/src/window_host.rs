//! What the window asks of the app itself (`althar_window::host::Host`, the renderer's `window.althar`): folders from the
//! system's picker, the repositories found where people keep code, each handed over as a grant and never by its path; the
//! app's preferences a screen changes; and pages for the person's browser.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_kit::theme::{Appearance, Theme};
use althar_shell::attention::notify::Allowed;
use althar_shell::places::attachments::{Refused, measure};
use althar_shell::places::pictures;
use althar_shell::places::repositories::{
    FoundIds, code_home, find_repositories, places_for, shown_at, still_found,
};
use althar_shell::preferences::AppPreferences;
use althar_shell::preferences::consent::do_not_track;
use althar_shell::preferences::language::languages_offered;
use althar_shell::services::{Services, packaged};
use althar_shell::system::clipboard::token_in;
use althar_shell::system::open::open_external;
use althar_shell::system::sounds::{SOUNDS, alert_sounds, play_sound};
use althar_window::host::{
    AddedFrom, FoundRepositories, FoundRepository, Host, ImageRefused, NotificationsShown, PickFor,
    StoragePlace,
};
use althar_window::shared::items::files::{Attached, Why};
use althar_window::shared::items::images::{PictureType, ReadImage, picture_url};
use althar_window::shared::window::preferences::Preferences;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{App, AsyncApp, PathPromptOptions};
use serde_json::Value;

/// How long the runtime may take to grant a folder: it only keeps it, unless it is still starting.
const GRANT_WAIT: Duration = Duration::from_secs(30);

/// Where this launch keeps its data: what About › Storage shows.
pub struct DataPlaces {
    pub profile: PathBuf,
    pub logs: PathBuf,
    pub worktrees: PathBuf,
}

/// The preferences as the window has them: those of the shell's it reads.
fn as_the_window_reads(now: &AppPreferences) -> Preferences {
    serde_json::to_value(now)
        .and_then(serde_json::from_value)
        .unwrap_or_default()
}

/// Shows the windows light or dark, as Settings › Appearance says: `light`, `dark`, or as the system is.
pub fn show_appearance(chosen: &str, cx: &mut App) {
    let shows = match chosen {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::of(cx.window_appearance()),
    };
    Theme::set(shows, cx);
}

pub struct AppHost {
    services: Arc<Services>,
    places: DataPlaces,
    /// The repositories offered, by the id the window has for each: only these are granted by id.
    found: Arc<FoundIds>,
    cx: AsyncApp,
}

impl AppHost {
    pub fn new(services: Arc<Services>, places: DataPlaces, cx: &App) -> AppHost {
        AppHost {
            services,
            places,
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

    fn read_image(
        &self,
        name: &str,
        from: AddedFrom,
    ) -> BoxedLocal<Result<ReadImage, ImageRefused>> {
        let name = name.to_owned();
        self.behind(move || {
            let bytes = match from {
                AddedFrom::Bytes(bytes) => bytes.to_vec(),
                AddedFrom::Path(path) => {
                    let found = std::fs::metadata(&path).map_err(|_| ImageRefused::Unreadable)?;
                    if found.len() > pictures::INPUT_LIMIT {
                        return Err(ImageRefused::TooLarge);
                    }
                    std::fs::read(&path).map_err(|_| ImageRefused::Unreadable)?
                }
            };
            let read = pictures::read(bytes).map_err(|why| match why {
                pictures::Refused::TooLarge => ImageRefused::TooLarge,
                pictures::Refused::Unsupported => ImageRefused::Unsupported,
            })?;
            Ok(ReadImage {
                name,
                media_type: match read.kind {
                    pictures::Kind::Png => PictureType::Png,
                    pictures::Kind::Jpeg => PictureType::Jpeg,
                    pictures::Kind::Gif => PictureType::Gif,
                    pictures::Kind::Webp => PictureType::Webp,
                },
                src: picture_url(&read.digest, true),
                data: read.data,
                digest: read.digest,
                bytes: read.bytes,
                width: read.size.map(|(width, _)| f64::from(width)),
                height: read.size.map(|(_, height)| f64::from(height)),
            })
        })
    }

    fn attach(&self, path: PathBuf) -> BoxedLocal<Option<Attached>> {
        let services = self.services.clone();
        self.behind(move || {
            let name = path.file_name()?.to_string_lossy().into_owned();
            let refused = |why| {
                Some(Attached::Refused {
                    name: name.clone(),
                    why,
                })
            };
            let measured = match measure(&path) {
                Ok(measured) => measured,
                Err(Refused::TooLarge) => return refused(Why::TooLarge),
                Err(Refused::TooManyFiles) => return refused(Why::TooManyFiles),
                Err(Refused::Unreadable) => return refused(Why::Unreadable),
            };
            let Some(grant) = services.allow_folder(&path, GRANT_WAIT) else {
                return refused(Why::Unreadable);
            };
            Some(Attached::Ok {
                grant,
                folder: measured.entries.is_some(),
                bytes: measured.bytes as f64,
                entries: measured.entries.map(|entries| entries as f64),
                name,
            })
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
        if let Err(error) = open_external(url) {
            eprintln!("the browser didn't open: {error}");
        }
    }

    fn clipboard_token(&self) -> Option<String> {
        let copied = self.cx.update(|cx| cx.read_from_clipboard())?;
        token_in(&copied.text()?)
    }

    fn preferences(&self) -> Preferences {
        as_the_window_reads(&self.services.preferences().now())
    }

    fn set_preference(&self, key: &str, value: Value) -> BoxedLocal<Option<Preferences>> {
        // Light or dark shows at once, as every change does; where it isn't kept, what was is put back below.
        if key == "appearance" {
            self.cx
                .update(|cx| show_appearance(value.as_str().unwrap_or_default(), cx));
        }
        let (services, key) = (self.services.clone(), key.to_owned());
        let appearance = key == "appearance";
        let keeping = self.behind(move || {
            let kept = services.preferences().set(&key, value);
            match kept {
                Ok(now) => {
                    services.preference_changed(&key, &now, packaged());
                    Some(as_the_window_reads(&now))
                }
                Err(why) => {
                    eprintln!("a preference wasn't kept: {why}");
                    None
                }
            }
        });
        let (services, cx) = (self.services.clone(), self.cx.clone());
        async move {
            let kept = keeping.await;
            if appearance && kept.is_none() {
                let was = as_the_window_reads(&services.preferences().now()).appearance;
                cx.update(|cx| show_appearance(&was, cx));
            }
            kept
        }
        .boxed_local()
    }

    fn languages(&self) -> Vec<String> {
        languages_offered().into_iter().map(str::to_owned).collect()
    }

    fn sounds(&self) -> Vec<String> {
        alert_sounds(Path::new(SOUNDS), cfg!(target_os = "macos"))
    }

    fn play_sound(&self, sound: &str) {
        let sound = sound.to_owned();
        self.cx
            .background_executor()
            .spawn(async move {
                let _ = play_sound(&sound, Path::new(SOUNDS), cfg!(target_os = "macos"));
            })
            .detach();
    }

    fn awake_refused(&self) -> bool {
        self.services.attention().awake_refused()
    }

    fn notifications(&self) -> Option<NotificationsShown> {
        let state = self.services.attention().notifications_state();
        state.settings.then_some(match state.notifications {
            Allowed::Allowed => NotificationsShown::Allowed,
            Allowed::Refused => NotificationsShown::Refused,
            Allowed::Unknown => NotificationsShown::Unknown,
        })
    }

    fn open_notification_settings(&self) {
        self.services.attention().notifications_settings();
    }

    fn test_notification(&self) -> bool {
        self.services.attention().notifications_test();
        true
    }

    fn storage_places(&self) -> Vec<(StoragePlace, String)> {
        let said = |path: &Path| path.to_string_lossy().into_owned();
        vec![
            (StoragePlace::Profile, said(&self.places.profile)),
            (StoragePlace::Logs, said(&self.places.logs)),
            (StoragePlace::Worktrees, said(&self.places.worktrees)),
        ]
    }

    fn show_storage(&self, place: StoragePlace) -> Result<(), String> {
        let path = match place {
            StoragePlace::Profile => &self.places.profile,
            StoragePlace::Logs => &self.places.logs,
            StoragePlace::Worktrees => &self.places.worktrees,
        };
        open_external(&path.to_string_lossy()).map_err(|error| error.to_string())
    }

    fn do_not_track(&self) -> bool {
        do_not_track(&|name| std::env::var(name).ok())
    }
}
