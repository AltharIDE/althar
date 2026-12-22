//! Where new tasks' folders go, chosen in Settings › Work on this computer (DEV-145, Electron's
//! `main/places/taskFolders.ts` and its part of `places.ts`). In order: `ALTHAR_WORKTREES` where the environment sets it,
//! the folder the person chose where it can be used now, else the platform's default. A chosen folder that can't be used
//! now, as on a drive not connected, is never made: new tasks' folders go to the default meanwhile, and back to the
//! chosen one once it can be again. Folders already made stay where they are: the store holds their paths, and the row
//! says how many are left in each earlier place.
//!
//! Althar makes a folder named Althar in the one the person picks, so a folder of their own (their code, their
//! Documents, a drive's top) is never taken as Althar's: only a pick named Althar that is empty, or holds Althar's mark,
//! is used as it is. Every look here touches the disk, so none is made on the window's thread.

use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use althar_words::words;
use serde_json::{Value, json};

use super::repositories::shown_at;
use crate::preferences::Preferences;

/// The file Althar leaves in a folder it made for task folders (the runtime's `TASK_FOLDERS_MARK`): a pick of it later is
/// known as Althar's, and the runtime uses it only with it.
pub const MARK: &str = ".althar-task-folders";
/// The folder's own name Althar makes in a pick.
const NAME: &str = "Althar";
/// How many earlier places are remembered.
const EARLIER: usize = 5;

/// Where programs a command runs on are kept in the home folder, which a sandboxed command may read (the runtime's
/// `TOOLCHAINS`): no place for task folders.
const TOOLCHAINS: [&str; 13] = [
    ".bun",
    ".nvm",
    ".volta",
    ".fnm",
    ".local/share/fnm",
    ".local/share/mise",
    ".asdf",
    ".deno",
    ".cargo/bin",
    ".rustup",
    ".pyenv",
    ".local/bin",
    ".gitconfig",
];

/// Who decided where they go: the environment, the person, the platform; or a Flatpak, where only its own folder can be
/// used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Environment,
    Setting,
    Default,
    Sandboxed,
}

/// Why the chosen folder can't be used now: new tasks' folders go to the default meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Missing,
    Unwritable,
}

/// Where new tasks' folders go, as the window shows it. Paths shown are from ~ under home off Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskFolders {
    /// The folder the person chose, else where they go: its full path, which opens it.
    pub folder: PathBuf,
    /// The same, as the person knows the place.
    pub shown: String,
    /// What the row's control says: the folder above it, then its own name (Home › Althar, Studio SSD › Althar).
    pub crumbs: (String, String),
    /// Where new tasks' folders go now, which is the default where the chosen one can't be used.
    pub in_use: String,
    /// Where the platform keeps them: what Use the default goes back to.
    pub default_folder: String,
    /// Its crumbs, so the row shows it at once as the person goes back to it.
    pub default_crumbs: (String, String),
    pub from: From,
    pub problem: Option<Problem>,
    /// The free space of its disk, in bytes; none where it couldn't be read.
    pub free: Option<u64>,
    /// Earlier places that still hold tasks' folders, each with how many.
    pub earlier: Vec<(String, usize)>,
}

/// A path as two are told apart on this system's usual disks: a case doesn't, on macOS and Windows.
fn folded(path: &Path) -> PathBuf {
    // Its `.` and `..` worked out, as Node's `path.relative` works them out.
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    if cfg!(any(target_os = "macos", windows)) {
        PathBuf::from(plain.to_string_lossy().to_lowercase())
    } else {
        plain
    }
}

/// Whether `path` is `folder` or inside it.
pub fn inside(path: &Path, folder: &Path) -> bool {
    folded(path).starts_with(folded(folder))
}

fn same(one: &Path, other: &Path) -> bool {
    folded(one) == folded(other)
}

/// A path with every link along it followed, as the disk has it; as given where it isn't there (yet).
fn real(path: &Path) -> PathBuf {
    canonical(path).unwrap_or_else(|| path.to_owned())
}

fn canonical(path: &Path) -> Option<PathBuf> {
    let found = fs::canonicalize(path).ok()?;
    // Windows says it in its verbatim form, which nobody typed.
    let plain = found.to_string_lossy();
    Some(match plain.strip_prefix(r"\\?\") {
        Some(plain) if !plain.starts_with("UNC") => PathBuf::from(plain),
        _ => found,
    })
}

fn writable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: a NUL-terminated path, only read.
        unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        fs::metadata(path).is_ok_and(|found| !found.permissions().readonly())
    }
}

/// Whether a folder is in a git repository: a .git beside it or above it, as git itself looks.
fn in_repository(path: &Path) -> bool {
    path.ancestors().any(|at| at.join(".git").exists())
}

fn names_in(folder: &Path) -> Option<Vec<std::ffi::OsString>> {
    let held = fs::read_dir(folder).ok()?;
    Some(held.filter_map(|one| Some(one.ok()?.file_name())).collect())
}

/// Where a pick puts task folders: the pick itself where it is Althar's (named Althar, and empty or marked), else a
/// folder named Althar in it.
pub fn folder_in(pick: &Path) -> PathBuf {
    let own = pick.file_name().is_some_and(|name| name == NAME)
        && names_in(pick).is_some_and(|held| held.is_empty() || held.iter().any(|one| one == MARK));
    if own {
        pick.to_owned()
    } else {
        pick.join(NAME)
    }
}

/// Whether a folder carries Althar's mark as a file of its own: a link named like it isn't Althar's.
fn marked(folder: &Path) -> bool {
    fs::symlink_metadata(folder.join(MARK)).is_ok_and(|found| found.is_file())
}

/// Whether a folder is where the disk has it: neither it nor any folder above it a link, as a folder Althar approved
/// must stay.
fn itself(folder: &Path) -> bool {
    canonical(folder).is_some_and(|found| same(&found, folder))
}

/// What a pick is checked against.
pub struct Around<'a> {
    pub home: &'a Path,
    /// Althar's profile, never a place for task folders.
    pub profile: &'a Path,
    /// Where task folders have gone before, the default among them: a pick there is Althar's own.
    pub known: &'a [PathBuf],
}

/// The folder a pick would put task folders in; or why it can't take them, in a line the person reads. Refused: a folder
/// Althar can't write to, one in a git repository, one in Althar's profile or a toolchain's folder its coordinator may
/// read (ADR-058), one that already holds what isn't Althar's, and an Althar folder in it that is a link, which could
/// lead anywhere. Every check is on the folder as the disk has it, links followed, and the folder given back is that
/// one. A place task folders went before is spared only the check for what isn't Althar's, and only where it is still
/// itself.
pub fn check_pick(picked: &Path, around: &Around) -> Result<PathBuf, String> {
    let t = words().main.app.task_folders;
    let refused = |why: &str| Err(why.to_owned());
    if !picked.is_dir() {
        return refused(t.gone);
    }
    let pick = real(picked);
    let named = folder_in(&pick);
    if fs::symlink_metadata(&named).is_ok_and(|found| found.is_symlink()) {
        return Err(t.link(&named.to_string_lossy()));
    }
    let folder = real(&named);
    let (profile, home) = (real(around.profile), real(around.home));
    if !writable(&pick) {
        return refused(t.unwritable);
    }
    if inside(&folder, &profile) || inside(&profile, &folder) {
        return refused(t.own_data);
    }
    if TOOLCHAINS
        .iter()
        .any(|toolchain| inside(&folder, &real(&home.join(toolchain))))
    {
        return refused(t.toolchain);
    }
    // From the folder itself where it is there already, else from the pick it will be made in.
    if in_repository(if folder.exists() { &folder } else { &pick }) {
        return refused(t.repository);
    }
    let holds = names_in(&folder).is_some_and(|held| !held.is_empty());
    let before = || {
        (around.known.iter())
            .filter(|one| same(one, &folder))
            .any(|one| itself(one))
    };
    if holds && !marked(&folder) && !before() {
        return Err(t.holds_files(&folder.to_string_lossy()));
    }
    Ok(folder)
}

/// Makes the folder, with Althar's mark in it, so it is known as Althar's if it's picked again.
pub fn make_folder(folder: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut mark = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(folder.join(MARK))?;
    mark.write_all(
        "Task folders Althar made. Althar puts each task’s copy of its repositories here.\n"
            .as_bytes(),
    )
}

/// Why a chosen folder can't take new tasks' folders now, as the runtime decides it (`usableRoot`): not there with
/// Althar's mark, or not written in; none where it can. A drive not connected can't, and neither can its mount point's
/// empty folder, which has no mark.
pub fn trouble_with(folder: &Path) -> Option<Problem> {
    let is_folder = fs::symlink_metadata(folder).is_ok_and(|found| found.is_dir());
    if !is_folder || !itself(folder) || !marked(folder) {
        return Some(Problem::Missing);
    }
    (!writable(folder)).then_some(Problem::Unwritable)
}

/// The free space of the disk a folder is on, measured where it is or, not made yet, at the nearest folder above it that
/// is.
pub fn free_at(folder: &Path) -> Option<u64> {
    folder.ancestors().find_map(free_on)
}

#[cfg(unix)]
fn free_on(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt as _;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut found = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: a NUL-terminated path, and room for what the call writes, read only where it says it wrote it.
    let found = unsafe {
        (libc::statvfs(path.as_ptr(), found.as_mut_ptr()) == 0).then(|| found.assume_init())?
    };
    #[allow(
        clippy::unnecessary_cast,
        clippy::useless_conversion,
        reason = "the counts are narrower on some systems"
    )]
    Some(found.f_bavail as u64 * found.f_frsize as u64)
}

#[cfg(windows)]
fn free_on(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: a NUL-terminated path, and room for the one count asked for.
    let read = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (read != 0).then_some(free)
}

/// How many tasks' folders a place holds: `<place>/<project>/<task>`, leaving out what Althar keeps beside them (dot
/// folders).
pub fn tasks_in(folder: &Path) -> usize {
    let folders = |of: &Path| -> Vec<PathBuf> {
        let held = fs::read_dir(of).into_iter().flatten().flatten();
        held.filter(|one| {
            one.file_type().is_ok_and(|kind| kind.is_dir())
                && !one.file_name().to_string_lossy().starts_with('.')
        })
        .map(|one| one.path())
        .collect()
    };
    folders(folder)
        .iter()
        .map(|project| folders(project).len())
        .sum()
}

/// The earlier places Althar remembers, newest first, with the one just left added: each once, never the one in use, at
/// most five.
pub fn earlier_with(earlier: &[PathBuf], left: &Path, now: &Path) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::new();
    for one in std::iter::once(left).chain(earlier.iter().map(PathBuf::as_path)) {
        if !same(one, now) && !kept.iter().any(|other| same(other, one)) {
            kept.push(one.to_owned());
        }
    }
    kept.truncate(EARLIER);
    kept
}

/// What the row's control says of a folder: the folder above it, then its own name; Home for the home folder, a drive's
/// letter for its top.
pub fn crumbs_of(path: &Path, home: &Path) -> (String, String) {
    let said = |path: &Path| path.to_string_lossy().into_owned();
    let name = path
        .file_name()
        .map_or_else(|| said(path), |name| name.to_string_lossy().into_owned());
    let parent = path.parent().unwrap_or(path);
    if same(parent, home) {
        return (words().main.app.task_folders.home.to_owned(), name);
    }
    let above = match parent.file_name() {
        Some(above) => above.to_string_lossy().into_owned(),
        None if cfg!(windows) => said(parent).trim_end_matches(['/', '\\']).to_owned(),
        None => said(parent),
    };
    (above, name)
}

/// What the app starts with: where the platform keeps them, or the environment says, and who the person is here.
#[derive(Clone, Debug)]
pub struct Starts {
    pub home: PathBuf,
    /// `ALTHAR_WORKTREES`, where it is set.
    pub env: Option<PathBuf>,
    /// In a Flatpak, which keeps them beside its profile and offers no other.
    pub sandboxed: bool,
    /// Where they go with nothing chosen.
    pub fallback: PathBuf,
    /// The folder chosen, as read before the runtime started.
    pub chosen: Option<PathBuf>,
}

/// Where new tasks' folders go, kept in desktop.json: one change of place at a time.
pub struct Root {
    starts: Starts,
    chosen: Mutex<Option<PathBuf>>,
}

impl Root {
    pub fn new(starts: Starts) -> Root {
        Root {
            chosen: Mutex::new(starts.chosen.clone()),
            starts,
        }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Option<PathBuf>> {
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where a new task's folder goes now.
    pub fn now(&self) -> PathBuf {
        self.root(self.held().as_deref())
    }

    fn root(&self, chosen: Option<&Path>) -> PathBuf {
        match (&self.starts.env, chosen) {
            (Some(env), _) => env.clone(),
            (None, Some(chosen)) if trouble_with(chosen).is_none() => chosen.to_owned(),
            _ => self.starts.fallback.clone(),
        }
    }

    /// As the window shows it, `earlier` the places left before. Reading changes nothing: the runtime checks the chosen
    /// folder itself as it makes each task's folder. It waits for a change under way, so it never answers with a place
    /// already left.
    pub fn state(&self, earlier: &[PathBuf]) -> TaskFolders {
        let held = self.held();
        self.state_of(held.as_deref(), earlier)
    }

    fn state_of(&self, chosen: Option<&Path>, earlier: &[PathBuf]) -> TaskFolders {
        let starts = &self.starts;
        // Home as given and as the disk has it, links followed (a Mac's /var is /private/var): a folder under either is
        // shown from ~.
        let real_home = real(&starts.home);
        let home_of = |path: &Path| -> PathBuf {
            if inside(path, &real_home) {
                real_home.clone()
            } else {
                starts.home.clone()
            }
        };
        let show = |path: &Path| {
            if cfg!(windows) {
                path.to_string_lossy().into_owned()
            } else {
                shown_at(path, &home_of(path))
            }
        };
        let crumbs = |path: &Path| crumbs_of(path, &home_of(path));
        let chosen = chosen.filter(|_| starts.env.is_none());
        let problem = chosen.and_then(trouble_with);
        let folder = self.root(chosen);
        let shown = chosen.map_or_else(|| folder.clone(), Path::to_owned);
        TaskFolders {
            shown: show(&shown),
            crumbs: crumbs(&shown),
            in_use: show(&folder),
            default_folder: show(&starts.fallback),
            default_crumbs: crumbs(&starts.fallback),
            from: match chosen {
                _ if starts.env.is_some() => From::Environment,
                _ if starts.sandboxed => From::Sandboxed,
                None => From::Default,
                Some(_) => From::Setting,
            },
            problem,
            free: match problem {
                Some(Problem::Missing) => None,
                _ => free_at(&shown),
            },
            earlier: (earlier.iter())
                .filter(|one| !same(one, &folder) && !same(one, &shown))
                .map(|one| (show(one), tasks_in(one)))
                .filter(|(_, count)| *count > 0)
                .collect(),
            folder: shown,
        }
    }

    /// Why no other can be chosen: the environment says where, or this is a Flatpak.
    pub fn set_outside(&self) -> Option<String> {
        let outside = self.starts.env.is_some() || self.starts.sandboxed;
        outside.then(|| words().main.app.task_folders.set_outside.to_owned())
    }

    /// Takes the folder the person picked: checked, made with Althar's mark, and kept. A refusal says why in a line.
    pub fn choose(
        &self,
        picked: &Path,
        preferences: &Preferences,
        told: impl FnOnce(Option<&Path>),
    ) -> Result<TaskFolders, String> {
        if let Some(why) = self.set_outside() {
            return Err(why);
        }
        let mut known = vec![self.starts.fallback.clone(), self.now()];
        known.extend(earlier_in(preferences));
        known.extend(self.held().clone());
        let profile = preferences.profile();
        let folder = check_pick(
            picked,
            &Around {
                home: &self.starts.home,
                profile: &profile,
                known: &known,
            },
        )?;
        make_folder(&folder).map_err(|error| error.to_string())?;
        self.keep(Some(folder), preferences, told)
    }

    /// Keeps the person's choice, none for the default, with the place left among the earlier ones, and says it (`told`)
    /// before another change begins; then the state as it now stands.
    pub fn keep(
        &self,
        next: Option<PathBuf>,
        preferences: &Preferences,
        told: impl FnOnce(Option<&Path>),
    ) -> Result<TaskFolders, String> {
        let mut held = self.held();
        let left = self.root(held.as_deref());
        let now = next.as_deref().unwrap_or(&self.starts.fallback);
        let earlier = earlier_with(&earlier_in(preferences), &left, now);
        let said = |path: &PathBuf| Value::String(path.to_string_lossy().into_owned());
        let keep = |key: &str, value: Value| {
            preferences
                .keep(key, value)
                .map_err(|refused| refused.to_string())
        };
        keep(
            "taskFoldersEarlier",
            json!(earlier.iter().map(said).collect::<Vec<_>>()),
        )?;
        keep("taskFolders", next.as_ref().map_or(Value::Null, said))?;
        *held = next;
        told(held.as_deref());
        Ok(self.state_of(held.as_deref(), &earlier))
    }
}

/// The places left before, as desktop.json keeps them.
pub fn earlier_in(preferences: &Preferences) -> Vec<PathBuf> {
    (preferences.now().task_folders_earlier)
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Disk {
        dir: tempfile::TempDir,
    }

    impl Disk {
        fn new() -> Disk {
            let dir = tempfile::tempdir().unwrap();
            for folder in ["home/Projects", "profile", "drive"] {
                fs::create_dir_all(dir.path().join(folder)).unwrap();
            }
            Disk { dir }
        }

        fn at(&self, path: &str) -> PathBuf {
            // Part by part, so what is said of it has the system's own separators.
            path.split('/')
                .fold(real(self.dir.path()), |at, part| at.join(part))
        }

        fn check(&self, picked: &str, known: &[PathBuf]) -> Result<PathBuf, String> {
            let around = Around {
                home: &self.at("home"),
                profile: &self.at("profile"),
                known,
            };
            check_pick(&self.at(picked), &around)
        }

        fn root(&self, chosen: Option<&str>) -> Root {
            Root::new(Starts {
                home: self.at("home"),
                env: None,
                sandboxed: false,
                fallback: self.at("home/Althar"),
                chosen: chosen.map(|chosen| self.at(chosen)),
            })
        }

        fn preferences(&self) -> std::sync::Arc<Preferences> {
            let profile = self.at("profile");
            Preferences::read(move || profile.clone())
        }
    }

    #[test]
    fn puts_them_in_a_folder_of_althars_own_in_the_pick_or_the_pick_itself_where_it_is_althars() {
        let disk = Disk::new();
        assert_eq!(disk.check("drive", &[]), Ok(disk.at("drive/Althar")));
        // Made and marked, it is taken as it is.
        make_folder(&disk.at("drive/Althar")).unwrap();
        assert_eq!(disk.check("drive/Althar", &[]), Ok(disk.at("drive/Althar")));
        fs::create_dir_all(disk.at("home/Althar")).unwrap();
        assert_eq!(disk.check("home/Althar", &[]), Ok(disk.at("home/Althar")));
    }

    #[test]
    fn refuses_a_pick_that_cant_take_them_and_says_why() {
        let t = words().main.app.task_folders;
        let disk = Disk::new();
        assert_eq!(disk.check("gone", &[]), Err(t.gone.to_owned()));
        assert_eq!(disk.check("profile", &[]), Err(t.own_data.to_owned()));
        fs::create_dir_all(disk.at("home/.bun")).unwrap();
        assert_eq!(disk.check("home/.bun", &[]), Err(t.toolchain.to_owned()));
        fs::create_dir_all(disk.at("home/Projects/tide/.git")).unwrap();
        fs::create_dir_all(disk.at("home/Projects/tide/src")).unwrap();
        assert_eq!(
            disk.check("home/Projects/tide/src", &[]),
            Err(t.repository.to_owned())
        );
        // A folder named Althar that holds what isn't Althar's: spared only where task folders went before.
        fs::create_dir_all(disk.at("drive/Althar/mine")).unwrap();
        let holds = disk.at("drive").join("Althar");
        assert_eq!(
            disk.check("drive", &[]),
            Err(t.holds_files(&holds.to_string_lossy()))
        );
        assert_eq!(disk.check("drive", std::slice::from_ref(&holds)), Ok(holds));
    }

    #[cfg(unix)]
    #[test]
    fn follows_no_link_named_like_its_own_folder() {
        let disk = Disk::new();
        std::os::unix::fs::symlink(disk.at("home/Projects"), disk.at("drive/Althar")).unwrap();
        let named = disk.at("drive/Althar");
        assert_eq!(
            disk.check("drive", &[]),
            Err(words().main.app.task_folders.link(&named.to_string_lossy()))
        );
        assert_eq!(trouble_with(&named), Some(Problem::Missing));
    }

    #[test]
    fn goes_to_the_default_while_the_chosen_one_isnt_there_with_its_mark_and_says_so() {
        let disk = Disk::new();
        let root = disk.root(Some("drive/Althar"));
        let away = root.state(&[]);
        assert_eq!(
            (away.from, away.problem, away.free),
            (From::Setting, Some(Problem::Missing), None)
        );
        assert_eq!(away.in_use, away.default_folder);
        assert_eq!(away.crumbs, ("drive".to_owned(), "Althar".to_owned()));
        make_folder(&disk.at("drive/Althar")).unwrap();
        assert_eq!(root.now(), disk.at("drive/Althar"));
        let back = root.state(&[]);
        assert_eq!((back.problem, &back.in_use), (None, &back.shown));
        assert!(back.free.is_some());
    }

    #[test]
    fn keeps_a_choice_tells_it_and_remembers_the_places_left_with_what_they_still_hold() {
        let disk = Disk::new();
        let (root, preferences) = (disk.root(None), disk.preferences());
        assert_eq!(root.state(&[]).from, From::Default);
        fs::create_dir_all(disk.at("home/Althar/tide/task-1")).unwrap();
        fs::create_dir_all(disk.at("home/Althar/tide/.kept")).unwrap();
        let mut told = None;
        let chosen = root
            .choose(&disk.at("drive"), &preferences, |now| {
                told = now.map(Path::to_owned);
            })
            .unwrap();
        assert_eq!(told, Some(disk.at("drive/Althar")));
        assert_eq!(chosen.from, From::Setting);
        assert_eq!(chosen.earlier.len(), 1);
        assert_eq!(chosen.earlier[0].1, 1);
        // Read as the next launch reads it.
        let kept = disk.preferences().now();
        assert_eq!(kept.task_folders.map(PathBuf::from), told);
        assert_eq!(kept.task_folders_earlier.len(), 1);
        let back = root.keep(None, &preferences, |now| assert!(now.is_none()));
        let back = back.unwrap();
        assert_eq!((back.from, back.earlier.len()), (From::Default, 0));
    }

    #[test]
    fn offers_no_other_where_the_environment_says_where_or_in_a_flatpak() {
        let disk = Disk::new();
        let told = Root::new(Starts {
            env: Some(disk.at("drive")),
            fallback: disk.at("drive"),
            home: disk.at("home"),
            sandboxed: false,
            chosen: Some(disk.at("home/Althar")),
        });
        let state = told.state(&[]);
        assert_eq!(
            (state.from, state.folder),
            (From::Environment, disk.at("drive"))
        );
        assert!(
            told.choose(&disk.at("home"), &disk.preferences(), |_| {})
                .is_err()
        );
    }

    #[test]
    fn remembers_each_earlier_place_once_never_the_one_in_use_and_five_at_most() {
        let places = |names: &[&str]| -> Vec<PathBuf> { names.iter().map(PathBuf::from).collect() };
        let earlier = places(&["/a", "/b", "/c", "/d", "/e", "/f"]);
        assert_eq!(
            earlier_with(&earlier, Path::new("/c"), Path::new("/a")),
            places(&["/c", "/b", "/d", "/e", "/f"])
        );
    }

    #[test]
    fn says_a_folder_by_the_one_above_it_and_home_for_the_persons_own() {
        let home = words().main.app.task_folders.home;
        let crumbs = |path: &str| crumbs_of(Path::new(path), Path::new("/home/a"));
        assert_eq!(crumbs("/home/a/Althar"), (home.into(), "Althar".into()));
        assert_eq!(crumbs("/media/ssd/Althar"), ("ssd".into(), "Althar".into()));
        assert_eq!(crumbs("/Althar").1, "Althar");
    }
}
