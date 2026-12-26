//! What the window asks of the app itself (`althar_window::host::Host`, the renderer's `window.althar`): folders from the
//! system's picker, the repositories found where people keep code, each handed over as a grant and never by its path; the
//! app's preferences a screen changes; and pages for the person's browser.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_client::HERE;
use althar_client::elsewhere::model::WslFolder;
use althar_kit::theme::{Appearance, Contrast, Laid, Theme};
use althar_shell::attention::notify::Allowed;
use althar_shell::edge;
use althar_shell::places::attachments::{Refused, measure};
use althar_shell::places::pictures;
use althar_shell::places::repositories::{
    FoundIds, clone_place_for, code_home, find_repositories, places_for, shown_at, still_found,
};
use althar_shell::places::task_folders::{Root, Starts};
use althar_shell::preferences::AppPreferences;
use althar_shell::preferences::consent::do_not_track;
use althar_shell::preferences::flags::HeldFlags;
use althar_shell::preferences::language::languages_offered;
use althar_shell::report::bundle::Picture;
use althar_shell::report::{LARGEST_PNG, Sent, Via, WIDEST_SENT};
use althar_shell::runtime::{Runtime, ToRuntime};
use althar_shell::services::{Services, packaged};
use althar_shell::system::clipboard::token_in;
use althar_shell::system::icons;
use althar_shell::system::keyring_asks;
use althar_shell::system::open::{open_external, open_folder};
use althar_shell::system::sounds::{SOUNDS, alert_sounds, play_sound};
use althar_shell::windows::contrast::ContrastTheme;
use althar_shell::windows::external::{outside_address, thread_link_address};
use althar_shell::windows::scheme::Scheme;
use althar_shell::workspaces::wsl::paths::{WslFolders, wsl_path_of};
use althar_window::features::workspaces::connect::ConnectHost;
use althar_window::host::{
    AddedFrom, AppIconChoice, ClonePlace, EdgePlace, EdgeRoom, Feature, FoundRepositories,
    FoundRepository, Host, ImageRefused, NotificationsShown, OpenedReport, PickFor, PictureKept,
    ReportChoices, SentReport, StoragePlace, TaskFoldersHost, UpdateGlance, WelcomeMilestone,
    WorkerCopies,
};
use althar_window::shared::account::cloud_account::{
    CLOUD_PICTURE_BYTES, Picture as Portrait, choose_picture_words,
};
use althar_window::shared::computers::worker_host::WorkersHost;
use althar_window::shared::items::files::{Attached, Why};
use althar_window::shared::items::images::{PictureType, ReadImage, picture_url};
use althar_window::shared::window::accent::{Rgb, laid_accent};
use althar_window::shared::window::preferences::Preferences;
use althar_words::words;
use base64::Engine as _;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{
    App, AsyncApp, PathPromptOptions, PromptButton, PromptLevel, Task, WindowAppearance,
};
use serde_json::Value;

use crate::chrome::Chrome;
use crate::elsewhere::{AppWorkspaces, Elsewhere};
use crate::pictures::Sent as SentPictures;
use crate::task_folders::AppTaskFolders;
use crate::updating::{Done, UpdateAsk};
use crate::worker_copy::{AppWorkerCopies, asked};
use crate::workers::{AppWorkers, apart};

/// How long the runtime may take to grant a folder: it only keeps it, unless it is still starting.
const GRANT_WAIT: Duration = Duration::from_secs(30);

/// Where this launch keeps its data: what About › Storage shows.
pub struct DataPlaces {
    pub profile: PathBuf,
    pub logs: PathBuf,
}

/// The preferences as the window has them: those of the shell's it reads.
fn as_the_window_reads(now: &AppPreferences) -> Preferences {
    serde_json::to_value(now)
        .and_then(serde_json::from_value)
        .unwrap_or_default()
}

/// Shows the windows light or dark, as Settings › Appearance says: `light`, `dark`, or as the system is.
pub fn show_appearance(chosen: &str, cx: &mut App) {
    let given = match chosen {
        "light" => Some(Appearance::Light),
        "dark" => Some(Appearance::Dark),
        _ => None,
    };
    // A Mac's own parts, its menus, dialogs and pickers, are as Althar is (Electron's `nativeTheme.themeSource`); given
    // back to the system before it is asked what it is.
    cx.set_window_appearance(given.map(|given| match given {
        Appearance::Light => WindowAppearance::Light,
        Appearance::Dark => WindowAppearance::Dark,
    }));
    let shows = given.unwrap_or_else(|| Appearance::of(cx.window_appearance()));
    Theme::set(shows, cx);
}

/// Shows every window in the colours of the person's contrast theme, or as they chose here where none is on.
pub fn show_contrast(theme: Option<ContrastTheme>, cx: &mut App) {
    let colour = |rgb: althar_shell::windows::desktop::Rgb| {
        let channel = |channel: u8| f32::from(channel) / 255.;
        althar_tokens::Rgba::new(channel(rgb.r), channel(rgb.g), channel(rgb.b), 1.)
    };
    let contrast = theme.map(|theme| Contrast {
        canvas: colour(theme.window),
        text: colour(theme.text),
        link: colour(theme.link),
        gray: colour(theme.gray),
        highlight: colour(theme.highlight),
        highlight_text: colour(theme.highlight_text),
    });
    Theme::contrast(contrast, cx);
}

/// Lays the system's accent over Althar's while Settings › Appearance says so and it keeps contrast (`SystemAccent.tsx`):
/// `system`, or Althar's own.
pub fn show_accent(source: &str, accent: Option<Rgb>, cx: &mut App) {
    let laid = laid_accent(source, accent).map(|tokens| Laid {
        light: tokens.light.into_iter().collect(),
        dark: tokens.dark.into_iter().collect(),
    });
    Theme::lay(laid, cx);
}

/// Shows a preference's value in every window.
type Shows = Rc<dyn Fn(&str, &mut App)>;

/// Shows the windows as the desktop's colour scheme says (Linux's portal): dark only where it prefers dark.
pub fn show_scheme(scheme: Scheme, cx: &mut App) {
    let shows = match scheme {
        Scheme::Dark => Appearance::Dark,
        Scheme::Light | Scheme::NoPreference => Appearance::Light,
    };
    Theme::set(shows, cx);
}

/// What the person's new language does to the app, set once its windows can be made again in it.
pub struct ChangesLanguage(pub OnLanguage);
type OnLanguage = Rc<dyn Fn(&str, &mut App)>;

impl gpui_kit::Global for ChangesLanguage {}

/// Who hears something move, while they stand.
type Hearers = Rc<RefCell<Vec<Weak<dyn Fn()>>>>;
/// What of the app the window's asks reach, beside its services.
pub struct Reaches {
    /// What reads the pictures of this computer's workspace.
    pub pictures: Arc<dyn gpui_kit::http_client::HttpClient>,
    pub flags: Arc<HeldFlags>,
    pub runtime: Arc<Runtime>,
    /// The desktop's word on Althar's windows, the system's accent among it.
    pub chrome: Rc<Chrome>,
    pub updates: async_channel::Sender<UpdateAsk>,
    /// Each time what a window shows of Althar's update changed.
    pub update_changes: async_channel::Receiver<()>,
    /// Accounts went off: workspaces reached through Althar's relay are dialed again at their own address alone.
    pub relays_off: Rc<dyn Fn()>,
    /// The workspaces elsewhere: a folder in a WSL distro is offered as a project there.
    pub elsewhere: Rc<Elsewhere>,
}

/// What grants the folders picked and dropped, one in a WSL distro known by its grant as the distro's (`folders.ts`).
#[derive(Clone)]
struct Granting {
    services: Arc<Services>,
    held: Arc<WslFolders>,
    in_distros: Arc<Mutex<HashMap<String, WslFolder>>>,
}

impl Granting {
    fn allow(&self, path: &Path) -> Option<String> {
        let grant = self.services.allow_folder(path, GRANT_WAIT)?;
        if let Some((distro, there)) = in_distro(path) {
            let folder = self.held.hold(&distro, &there);
            let mut known = self.in_distros.lock().unwrap_or_else(|p| p.into_inner());
            known.insert(grant.clone(), folder);
        }
        Some(grant)
    }
}

/// The distro and the path there of a folder Windows reaches through WSL's share.
fn in_distro(path: &Path) -> Option<(String, String)> {
    (path.to_str().filter(|_| cfg!(windows))).and_then(wsl_path_of)
}

pub struct AppHost {
    services: Arc<Services>,
    granting: Granting,
    reaches: Reaches,
    /// Where new tasks' folders go, chosen in Settings.
    task_root: Arc<Root>,
    /// The workers added and asked over SSH, for every window.
    workers: Rc<AppWorkers>,
    places: DataPlaces,
    /// The repositories offered, by the id the window has for each: only these are granted by id.
    found: Arc<FoundIds>,
    /// What the window reads to send, which it draws from its own bytes until the store has them.
    sent: SentPictures,
    /// The edge, once the app has started it.
    edge: ToldEdge,
    /// Who hears the update move, while they stand.
    update_heard: Hearers,
    _update: Task<()>,
    cx: AsyncApp,
}

/// The edge as the window's settings ask it, told once the app has started it, after the window's host is made.
pub type ToldEdge = Rc<std::cell::OnceCell<Weak<crate::edge::Edge>>>;

impl AppHost {
    pub fn new(
        services: Arc<Services>,
        places: DataPlaces,
        sent: SentPictures,
        reaches: Reaches,
        task_root: Starts,
        edge: ToldEdge,
        cx: &App,
    ) -> AppHost {
        let update_heard = Hearers::default();
        let (hears, moves) = (update_heard.clone(), reaches.update_changes.clone());
        let _update = cx.spawn(async move |cx| {
            while moves.recv().await.is_ok() {
                let told: Vec<Rc<dyn Fn()>> = {
                    let mut hears = hears.borrow_mut();
                    hears.retain(|one| one.strong_count() > 0);
                    hears.iter().filter_map(Weak::upgrade).collect()
                };
                for one in told {
                    one();
                }
                // About, which reads it as it draws, says it as it stands now.
                cx.update(|cx| cx.refresh_windows());
            }
        });
        AppHost {
            task_root: Arc::new(Root::new(task_root)),
            workers: AppWorkers::new(&places.profile, services.clone(), cx),
            edge,
            update_heard,
            _update,
            granting: Granting {
                services: services.clone(),
                held: reaches.elsewhere.folders.clone(),
                in_distros: Arc::default(),
            },
            services,
            reaches,
            places,
            found: Arc::new(FoundIds::default()),
            sent,
            cx: cx.to_async(),
        }
    }

    /// Asks an update of the app, over once the app lets go of its end.
    fn of_update(&self, ask: impl FnOnce(Done) -> UpdateAsk) -> BoxedLocal<()> {
        let (done, over) = async_channel::bounded(1);
        let _ = self.reaches.updates.try_send(ask(done));
        async move {
            let _ = over.recv().await;
        }
        .boxed_local()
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

/// The person's own home, whatever folder a spec has code looked for in.
fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// The system's picker for one folder, saying nothing of its own yet: what `picking` opens.
pub fn a_folder() -> PathPromptOptions {
    PathPromptOptions {
        directories: true,
        ..Default::default()
    }
}

/// The folders the person picks: those a spec said, in a test build, else the system's picker's; none where they cancel.
pub fn picking(options: PathPromptOptions, cx: &AsyncApp) -> BoxedLocal<Vec<PathBuf>> {
    #[cfg(feature = "test-hooks")]
    if let Some(chosen) = crate::hooks::chosen_folders() {
        let most = if options.multiple { chosen.len() } else { 1 };
        return async move { chosen.into_iter().take(most).collect() }.boxed_local();
    }
    asked_for(options, cx)
}

/// What the system's picker gives for `options`: none where the person cancels. It opens once it's waited for: a press asks
/// while it holds the app, which can't be taken again until it's done.
fn asked_for(options: PathPromptOptions, cx: &AsyncApp) -> BoxedLocal<Vec<PathBuf>> {
    let mut cx = cx.clone();
    async move {
        let picked = cx.update(|cx| cx.prompt_for_paths(options));
        match picked.await {
            Ok(Ok(paths)) => paths.unwrap_or_default(),
            Ok(Err(error)) => {
                eprintln!("the folder picker didn't open: {error}");
                let said = words().main.app.folders;
                let ok = [PromptButton::ok(words().main.app.updates.ok)];
                let (level, why) = (PromptLevel::Critical, said.unopened_detail);
                asked(level, said.unopened, why, &ok, &mut cx).await;
                Vec::new()
            }
            Err(_) => Vec::new(),
        }
    }
    .boxed_local()
}

/// The person's picture in a file, its kind by its name as a browser says it. One larger than the cloud takes is refused
/// by its size, so it isn't read; one that can't be read is of no kind, which is refused in words too.
fn portrait_at(path: &Path) -> Portrait {
    portrait_read(path).unwrap_or_default()
}

fn portrait_read(path: &Path) -> Option<Portrait> {
    let size = usize::try_from(std::fs::metadata(path).ok()?.len()).ok()?;
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let ending = ending.to_ascii_lowercase();
    let media_type = match ending.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "",
    };
    let body_base64 = if size > CLOUD_PICTURE_BYTES || media_type.is_empty() {
        String::new()
    } else {
        base64::engine::general_purpose::STANDARD.encode(std::fs::read(path).ok()?)
    };
    Some(Portrait {
        media_type: media_type.to_owned(),
        size,
        shown: format!("data:{media_type};base64,{body_base64}"),
        body_base64,
    })
}

/// Opens an address read already in the person's browser.
pub(crate) fn browse(address: Option<String>) {
    if let Some(address) = address
        && let Err(error) = open_external(&address)
    {
        eprintln!("the browser didn't open: {error}");
    }
}

/// A place as the person knows it, from ~: `path` has its links followed, as their home may not.
fn shown_real(path: &Path, home: &Path) -> String {
    let real = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_owned());
    shown_at(path, if path.starts_with(&real) { &real } else { home })
}

impl AppHost {
    /// Asks for one folder, and gives what `then` makes of it off the window's thread.
    fn pick_one<A: Send + 'static>(
        &self,
        options: PathPromptOptions,
        then: impl FnOnce(&Granting, &Path) -> Option<A> + Send + 'static,
    ) -> BoxedLocal<Option<A>> {
        let picked = picking(options, &self.cx);
        let (granting, executor) = (self.granting.clone(), self.cx.background_executor().clone());
        async move {
            let path = picked.await.into_iter().next()?;
            executor.spawn(async move { then(&granting, &path) }).await
        }
        .boxed_local()
    }
}

/// How long what a report was asked from takes to close (the quick settings' panel), so its picture is without it.
const SETTLES: std::time::Duration = std::time::Duration::from_millis(300);

/// The window's pixels as they go with a report: a PNG, no wider than one is sent.
fn picture_of(image: image::RgbaImage) -> Option<Picture> {
    let (width, height) = image.dimensions();
    let image = if width > WIDEST_SENT {
        let height = (u64::from(height) * u64::from(WIDEST_SENT) / u64::from(width)) as u32;
        image::imageops::resize(
            &image,
            WIDEST_SENT,
            height.max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        image
    };
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(image.as_raw()))
        .ok()?;
    // The Worker takes no more: one too large goes as a JPEG.
    if bytes.len() > LARGEST_PNG {
        let opaque = image::DynamicImage::ImageRgba8(image).into_rgb8();
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85)
            .encode_image(&opaque)
            .ok()?;
        return Some(Picture {
            bytes,
            kind: "image/jpeg",
        });
    }
    Some(Picture {
        bytes,
        kind: "image/png",
    })
}

impl Host for AppHost {
    fn draws(&self, cx: &mut App) {
        cx.set_http_client(self.reaches.pictures.clone());
    }

    fn opened(&self) {
        // The keyring's own question, which would have stood over the window as it opened.
        keyring_asks::opened();
    }

    fn welcome_usage(&self, milestone: WelcomeMilestone) {
        let usage = self.services.usage();
        match milestone {
            WelcomeMilestone::Step(step) => usage.welcome("step", Some(step), None),
            WelcomeMilestone::Project { way, created } => {
                let outcome = if created { "created" } else { "not_created" };
                usage.welcome("project", Some(way), Some(outcome));
            }
            WelcomeMilestone::Completed => usage.welcome("completed", None, None),
        }
    }

    fn app_version(&self) -> Option<String> {
        Some(env!("ALTHAR_VERSION").to_owned())
    }

    fn licences(&self) -> Option<Rc<dyn Fn()>> {
        let notices = althar_shell::resources::notices().filter(|notices| notices.is_file())?;
        Some(Rc::new(move || {
            if let Err(why) = open_external(&notices.to_string_lossy()) {
                eprintln!("The licences couldn't be opened: {why}");
            }
        }))
    }

    fn pick_folder(&self, purpose: PickFor) -> BoxedLocal<Option<String>> {
        let folders = words().main.app.folders;
        let options = match purpose {
            PickFor::Project => PathPromptOptions {
                message: Some(folders.repository.into()),
                ..a_folder()
            },
            // An account's folder is often hidden, as ~/.codex-work is: those show too.
            PickFor::Account => PathPromptOptions {
                message: Some(folders.account.into()),
                directory: Some(home()),
                hidden: true,
                ..a_folder()
            },
        };
        self.pick_one(options, |granting, path| granting.allow(path))
    }

    fn pick_folders(&self) -> BoxedLocal<Vec<String>> {
        let options = PathPromptOptions {
            multiple: true,
            message: Some(words().main.app.folders.project_folders.into()),
            ..a_folder()
        };
        let picked = picking(options, &self.cx);
        let (granting, executor) = (self.granting.clone(), self.cx.background_executor().clone());
        async move {
            let paths = picked.await;
            executor
                .spawn(async move {
                    paths
                        .iter()
                        .filter_map(|path| granting.allow(path))
                        .collect()
                })
                .await
        }
        .boxed_local()
    }

    fn pick_place(&self, name: &str) -> BoxedLocal<Option<String>> {
        let folders = words().main.app.folders;
        let message = if name.is_empty() {
            folders.place.to_owned()
        } else {
            folders.place_named(name)
        };
        let options = PathPromptOptions {
            title: Some(folders.place_title.into()),
            message: Some(message.into()),
            prompt: Some(folders.make_here.into()),
            directory: Some(home()),
            ..a_folder()
        };
        self.pick_one(options, |granting, path| granting.allow(path))
    }

    fn clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        let services = self.services.clone();
        self.behind(move || {
            let home = code_home();
            let places = places_for(&home, cfg!(target_os = "macos"));
            let path = clone_place_for(&find_repositories(&places), &places)?;
            Some(ClonePlace {
                grant: services.allow_folder(&path, GRANT_WAIT)?,
                place: shown_real(&path, &home),
            })
        })
    }

    fn pick_clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        let folders = words().main.app.folders;
        let options = PathPromptOptions {
            title: Some(folders.clone_title.into()),
            message: Some(folders.clone.into()),
            prompt: Some(folders.clone_here.into()),
            directory: Some(code_home()),
            ..a_folder()
        };
        self.pick_one(options, |granting, path| {
            Some(ClonePlace {
                grant: granting.allow(path)?,
                place: shown_at(path, &code_home()),
            })
        })
    }

    fn open_folder_access(&self) {
        if cfg!(target_os = "macos")
            && let Err(error) = open_external(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
            )
        {
            eprintln!("the system's settings didn't open: {error}");
        }
    }

    fn grant_dropped(&self, path: PathBuf) -> BoxedLocal<Option<String>> {
        let granting = self.granting.clone();
        // Only a folder on disk gets a grant. A distro's folder is one as WSL has it: its file share isn't asked.
        self.behind(move || {
            (in_distro(&path).is_some() || path.is_dir())
                .then(|| granting.allow(&path))
                .flatten()
        })
    }

    fn wsl_folder(&self, grant: &str) -> Option<WslFolder> {
        let known = self.granting.in_distros.lock();
        known.unwrap_or_else(|p| p.into_inner()).get(grant).cloned()
    }

    fn distros(&self) -> Option<Rc<dyn ConnectHost>> {
        let elsewhere = self.reaches.elsewhere.clone();
        let owner = elsewhere.owner_of(HERE)?;
        Some(Rc::new(AppWorkspaces { elsewhere, owner }))
    }

    fn read_image(
        &self,
        name: &str,
        from: AddedFrom,
    ) -> BoxedLocal<Result<ReadImage, ImageRefused>> {
        let (name, sent) = (name.to_owned(), self.sent.clone());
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
            sent.remember(&read.digest, read.sent());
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

    fn pick_portrait(&self) -> BoxedLocal<Option<Portrait>> {
        let prompt = choose_picture_words();
        let options = PathPromptOptions {
            files: true,
            prompt: Some(prompt.into()),
            ..Default::default()
        };
        let picked = asked_for(options, &self.cx);
        let executor = self.cx.background_executor().clone();
        async move {
            let path = picked.await.into_iter().next()?;
            Some(executor.spawn(async move { portrait_at(&path) }).await)
        }
        .boxed_local()
    }

    fn read_portrait(&self, path: PathBuf) -> BoxedLocal<Option<Portrait>> {
        self.behind(move || Some(portrait_at(&path)))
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

    fn save_picture(&self, address: &str, name: &str) -> BoxedLocal<PictureKept> {
        crate::save_picture::save(
            address.to_owned(),
            name.to_owned(),
            self.reaches.pictures.clone(),
            self.cx.clone(),
        )
        .boxed_local()
    }

    fn open_page(&self, url: &str) {
        // Web pages alone, and plain http on this computer only.
        browse(outside_address(url));
    }

    fn open_thread_link(&self, url: &str) {
        browse(thread_link_address(url));
    }

    fn clipboard_token(&self) -> Option<String> {
        let copied = self.cx.update(|cx| cx.read_from_clipboard())?;
        token_in(&copied.text()?)
    }

    fn preferences(&self) -> Preferences {
        as_the_window_reads(&self.services.preferences().now())
    }

    fn set_preference(&self, key: &str, value: Value) -> BoxedLocal<Option<Preferences>> {
        // Light or dark, and whose accent, show at once, as every change does; where it isn't kept, what was is put back
        // below.
        let shows: Option<Shows> = match key {
            "appearance" => Some(Rc::new(show_appearance)),
            "accent" => {
                let chrome = self.reaches.chrome.clone();
                Some(Rc::new(move |source, cx| {
                    show_accent(source, chrome.accent(), cx)
                }))
            }
            _ => None,
        };
        if let Some(shows) = shows.clone() {
            // A press holds the app while it is heard: shown as soon as it lets go, before the next frame.
            let wanted = value.as_str().unwrap_or_default().to_owned();
            let cx = self.cx.clone();
            (self.cx.foreground_executor())
                .spawn(async move { cx.update(|cx| shows(&wanted, cx)) })
                .detach();
        }
        let (services, key) = (self.services.clone(), key.to_owned());
        let (accent, language) = (key == "accent", key == "language");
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
            if let Some(shows) = shows
                && kept.is_none()
            {
                let was = as_the_window_reads(&services.preferences().now());
                let was = if accent { was.accent } else { was.appearance };
                cx.update(|cx| shows(&was, cx));
            }
            if language && let Some(kept) = &kept {
                let setting = kept.language.clone();
                // Once what asked has heard it is kept: its window is made again.
                cx.update(|cx| {
                    cx.defer(move |cx| {
                        let changes = cx.try_global::<ChangesLanguage>();
                        if let Some(changes) = changes.map(|changes| changes.0.clone()) {
                            changes(&setting, cx);
                        }
                    })
                });
            }
            kept
        }
        .boxed_local()
    }

    fn clear_pages(&self) -> Option<BoxedLocal<bool>> {
        Some(self.behind(crate::pages::clears_all()?))
    }

    fn system_accent(&self) -> Option<Rgb> {
        self.reaches.chrome.accent()
    }

    fn languages(&self) -> Vec<String> {
        languages_offered().into_iter().map(str::to_owned).collect()
    }

    fn sounds(&self) -> Vec<String> {
        alert_sounds(Path::new(SOUNDS), cfg!(target_os = "macos"))
    }

    fn edge(&self) -> Option<(EdgeRoom, EdgePlace)> {
        let (notch, tray) = self.edge.get()?.upgrade()?.room();
        let place = match edge::read_edge(&self.places.profile) {
            edge::EdgePlace::Island => EdgePlace::Island,
            edge::EdgePlace::Menu => EdgePlace::Menu,
        };
        Some((EdgeRoom { notch, tray }, place))
    }

    fn set_edge(&self, place: EdgePlace) -> BoxedLocal<bool> {
        let profile = self.places.profile.clone();
        let place = match place {
            EdgePlace::Island => edge::EdgePlace::Island,
            EdgePlace::Menu => edge::EdgePlace::Menu,
        };
        let keeping = self.behind(move || edge::write_edge(&profile, place).is_ok());
        let (told, cx) = (self.edge.clone(), self.cx.clone());
        async move {
            let kept = keeping.await;
            if kept && let Some(edge) = told.get().and_then(Weak::upgrade) {
                cx.update(|cx| edge.apply(cx));
            }
            kept
        }
        .boxed_local()
    }

    fn app_icon(&self) -> Option<String> {
        icons::has_dock().then(|| {
            icons::read_app_icon(&self.places.profile, althar_kit::clock::now()).to_owned()
        })
    }

    fn editor_picture(&self, editor: &str) -> Option<String> {
        crate::editor_icons::address_of(editor, &crate::places::Places::here().home)
    }

    fn app_icons(&self) -> Vec<AppIconChoice> {
        // By the window's clock, as Electron's page reads its own.
        let now = althar_kit::clock::now();
        (icons::APP_ICONS.into_iter())
            .filter(|icon| icons::is_offered(icon, now))
            .filter_map(|id| {
                Some(AppIconChoice {
                    id,
                    picture: crate::dock::picture(id)?,
                })
            })
            .collect()
    }

    fn set_app_icon(&self, icon: &str) -> BoxedLocal<bool> {
        let (profile, icon) = (self.places.profile.clone(), icon.to_owned());
        let (shown, cx) = (icon.clone(), self.cx.clone());
        let keeping = self
            .behind(move || icons::set_app_icon(&profile, &icon, jiff::Timestamp::now()).is_ok());
        async move {
            let kept = keeping.await;
            if kept {
                cx.update(|cx| crate::dock::wear(&shown, cx));
            }
            kept
        }
        .boxed_local()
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

    fn update(&self) -> Option<UpdateGlance> {
        let glance = self.services.updates().glance()?;
        Some(UpdateGlance {
            ready: glance.ready,
            working: glance.working,
            restarting: glance.restarting,
            failed: glance.failed,
        })
    }

    fn online(&self) -> bool {
        self.services.is_online()
    }

    fn hear_update(&self, told: Weak<dyn Fn()>) {
        self.update_heard.borrow_mut().push(told);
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
            (StoragePlace::Worktrees, said(&self.task_root.now())),
        ]
    }

    fn show_storage(&self, place: StoragePlace) -> BoxedLocal<Result<(), String>> {
        let path = match place {
            StoragePlace::Profile => self.places.profile.clone(),
            StoragePlace::Logs => self.places.logs.clone(),
            StoragePlace::Worktrees => self.task_root.now(),
        };
        // Off the window's thread, as the system may be long to say whether it opened.
        apart(move || open_folder(&path).map_err(|error| error.to_string()))
    }

    fn feature(&self, feature: Feature) -> bool {
        match feature {
            Feature::Accounts => self.reaches.flags.now().accounts,
        }
    }

    fn changes_features(&self) -> bool {
        self.reaches.flags.handed().dev
    }

    fn set_feature(&self, feature: Feature, on: bool) -> BoxedLocal<bool> {
        let (flags, runtime) = (self.reaches.flags.clone(), self.reaches.runtime.clone());
        let keeping = self.behind(move || match flags.set(feature.as_str(), &on.into()) {
            Ok(now) => {
                // Acted on at once, in the runtime.
                runtime.post(ToRuntime::Accounts { on: now.accounts });
                true
            }
            Err(error) => {
                eprintln!("a feature flag wasn't kept: {error:?}");
                false
            }
        });
        let (relays_off, cx) = (self.reaches.relays_off.clone(), self.cx.clone());
        async move {
            let kept = keeping.await;
            if kept && !on {
                relays_off();
            }
            if kept {
                // Every window shows it, not only the one it was changed in.
                cx.update(|cx| cx.refresh_windows());
            }
            kept
        }
        .boxed_local()
    }

    fn open_report(&self, context: Value) -> BoxedLocal<Option<OpenedReport>> {
        let (services, mut cx) = (self.services.clone(), self.cx.clone());
        async move {
            // What was pressed to ask for it has gone by then: the picture is of what the person was looking at.
            cx.background_executor().timer(SETTLES).await;
            let window = cx.update(|cx| cx.active_window().or(cx.windows().first().copied()));
            let from = window.map_or(0, |window| window.window_id().as_u64());
            let shot = match window {
                Some(window) => crate::picture::of(window, &mut cx).await,
                None => None,
            };
            let opening = cx.background_executor().spawn(async move {
                let picture = shot.and_then(picture_of);
                let screenshot = picture.as_ref().map(|picture| {
                    let bytes = base64::engine::general_purpose::STANDARD.encode(&picture.bytes);
                    format!("data:{};base64,{bytes}", picture.kind)
                });
                let opened = services.reports().open(from, &context, picture);
                OpenedReport {
                    report_id: opened.report_id,
                    email: opened.email,
                    by_mail: opened.via == Via::Mail,
                    screenshot,
                }
            });
            Some(opening.await)
        }
        .boxed_local()
    }

    fn report_preview(&self, report_id: &str) -> BoxedLocal<Option<Value>> {
        let (services, id) = (self.services.clone(), report_id.to_owned());
        self.behind(move || services.reports().preview(&id).ok())
    }

    fn send_report(&self, report_id: &str, choices: ReportChoices) -> BoxedLocal<SentReport> {
        let (services, id) = (self.services.clone(), report_id.to_owned());
        self.behind(move || {
            let given = serde_json::to_value(choices).unwrap_or_default();
            match services.reports().send(&id, &given) {
                Sent::Sent => SentReport::Sent,
                Sent::Saved { file } => SentReport::Saved(file),
                Sent::Failed { reason } => SentReport::Failed(Some(reason)),
            }
        })
    }

    fn close_report(&self, report_id: &str) {
        self.services.reports().close(report_id);
    }

    fn check_update(&self) -> BoxedLocal<()> {
        self.of_update(UpdateAsk::Check)
    }

    fn restart_into_update(&self) -> BoxedLocal<()> {
        self.of_update(UpdateAsk::Restart)
    }

    fn worker_copies(&self) -> Option<Rc<dyn WorkerCopies>> {
        Some(Rc::new(AppWorkerCopies {
            cx: self.cx.clone(),
        }))
    }

    fn task_folders(&self) -> Option<Rc<dyn TaskFoldersHost>> {
        Some(Rc::new(AppTaskFolders {
            root: self.task_root.clone(),
            services: self.services.clone(),
            runtime: self.reaches.runtime.clone(),
            cx: self.cx.clone(),
        }))
    }

    fn workers(&self) -> Option<Rc<dyn WorkersHost>> {
        Some(self.workers.clone())
    }

    fn do_not_track(&self) -> bool {
        do_not_track(&|name| std::env::var(name).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_too_large_for_a_report_goes_as_a_jpeg_and_any_other_as_it_was_drawn() {
        let plain = image::RgbaImage::from_pixel(40, 30, image::Rgba([250, 250, 246, 255]));
        assert_eq!(picture_of(plain).unwrap().kind, "image/png");
        // Noise, which no PNG makes smaller.
        let mut state = 7u32;
        let noise = image::RgbaImage::from_fn(1600, 1000, |_, _| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [_, r, g, b] = state.to_be_bytes();
            image::Rgba([r, g, b, 255])
        });
        let picture = picture_of(noise).unwrap();
        assert_eq!(picture.kind, "image/jpeg");
        assert!(picture.bytes.len() < 4_000_000, "{}", picture.bytes.len());
    }
}
