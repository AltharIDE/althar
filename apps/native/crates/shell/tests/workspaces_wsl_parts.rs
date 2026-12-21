//! WSL's parts in the shell, as `apps/desktop/tests/main/workspaces/wslParts.test.ts` tests them: its distros read from
//! the registry and wsl.exe, a Windows path named as a folder in a distro, and the keeper that holds a distro running
//! while Althar is open. The TS's last two tests (systemd in wsl.conf, WSL's own troubles) are setup's, in
//! `workspaces_wsl_setup.rs`. The TS's `of({ id })` (a non-string is no id) is the type's here, not a test.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use althar_client::elsewhere::model::{WslDistro, WslLook};
use althar_shell::workspaces::run::{Cancel, Ran};
use althar_shell::workspaces::wsl::distros::{
    Installed, LXSS, WindowsRun, distros_in, is_tool_distro, look_at_wsl, running_in,
};
use althar_shell::workspaces::wsl::keeper::{Kept, StartKeeper, WslKeepers};
use althar_shell::workspaces::wsl::paths::{WslFolders, where_in_distro, wsl_path_of};

fn root() -> String {
    LXSS.replace("HKCU", "HKEY_CURRENT_USER")
}

const DEBIAN_VERSION: &str =
    "    DistributionName    REG_SZ    Debian\r\n    Version    REG_DWORD    0x2";

/// `reg query <Lxss> /s`, as reg.exe prints it: Ubuntu the default on WSL 2, Debian stopped, an old Ubuntu on WSL 1,
/// Docker's own, and one being installed.
fn reg() -> String {
    let root = root();
    [
        String::new(),
        root.clone(),
        "    DefaultDistribution    REG_SZ    {7a1b2c3d-0000-4000-8000-000000000001}".into(),
        "    DefaultVersion    REG_DWORD    0x2".into(),
        String::new(),
        format!("{root}\\{{3f9e0000-0000-4000-8000-000000000002}}"),
        "    State    REG_DWORD    0x1".into(),
        "    DistributionName    REG_SZ    Debian".into(),
        "    Version    REG_DWORD    0x2".into(),
        "    BasePath    REG_SZ    C:\\Users\\maya\\AppData\\Local\\Packages\\Debian\\LocalState"
            .into(),
        String::new(),
        format!("{root}\\{{7A1B2C3D-0000-4000-8000-000000000001}}"),
        "    State    REG_DWORD    0x1".into(),
        "    DistributionName    REG_SZ    Ubuntu".into(),
        "    Version    REG_DWORD    0x2".into(),
        String::new(),
        format!("{root}\\{{11110000-0000-4000-8000-000000000003}}"),
        "    State    REG_DWORD    0x1".into(),
        "    DistributionName    REG_SZ    Ubuntu-20.04".into(),
        "    Version    REG_DWORD    0x1".into(),
        String::new(),
        format!("{root}\\{{22220000-0000-4000-8000-000000000004}}"),
        "    State    REG_DWORD    0x1".into(),
        "    DistributionName    REG_SZ    docker-desktop".into(),
        "    Version    REG_DWORD    0x2".into(),
        String::new(),
        format!("{root}\\{{33330000-0000-4000-8000-000000000005}}"),
        "    State    REG_DWORD    0x3".into(),
        "    DistributionName    REG_SZ    kali-linux".into(),
        String::new(),
    ]
    .join("\r\n")
}

fn installed(name: &str, version: u8, default: bool) -> Installed {
    Installed {
        name: name.into(),
        version,
        default,
    }
}

fn distro(name: &str, version: u8, default: bool, running: bool) -> WslDistro {
    WslDistro {
        name: name.into(),
        version,
        running,
        default,
    }
}

fn ran(code: i32, stdout: &str, stderr: &str) -> Ran {
    Ran {
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
        timed_out: false,
    }
}

/// A fake reg.exe and wsl.exe, noting each call as the TS's `vi.fn` does.
type Call = (String, Vec<String>, Option<HashMap<String, String>>);
struct Fake<'a> {
    calls: RefCell<Vec<Call>>,
    answer: Box<dyn Fn(&str) -> Ran + 'a>,
}

impl<'a> Fake<'a> {
    fn new(answer: impl Fn(&str) -> Ran + 'a) -> Fake<'a> {
        Fake {
            calls: RefCell::default(),
            answer: Box::new(answer),
        }
    }

    fn run(&self, program: &str, args: &[String], options: &WindowsRun<'_>) -> Ran {
        self.calls
            .borrow_mut()
            .push((program.into(), args.to_vec(), options.environment.clone()));
        (self.answer)(program)
    }
}

fn environment() -> HashMap<String, String> {
    HashMap::from([("SystemRoot".to_owned(), "C:\\Windows".to_owned())])
}

#[test]
fn reads_wsls_distros_from_the_registry_installed_ones_the_default_first_each_by_its_own_wsl_version_tools_own_left_out()
 {
    assert_eq!(
        distros_in(&reg()),
        vec![
            installed("Ubuntu", 2, true),
            installed("Debian", 2, false),
            installed("Ubuntu-20.04", 1, false),
        ]
    );
    assert!(is_tool_distro("docker-desktop-data"));
    assert!(is_tool_distro("rancher-desktop"));
    assert!(!is_tool_distro("Ubuntu"));
    // A distro without its own version is on WSL's default: 1, where the PC was set to it.
    let old = reg()
        .replace(
            "DefaultVersion    REG_DWORD    0x2",
            "DefaultVersion    REG_DWORD    0x1",
        )
        .replace(DEBIAN_VERSION, "    DistributionName    REG_SZ    Debian");
    let found = distros_in(&old);
    assert_eq!(
        found
            .iter()
            .find(|one| one.name == "Debian")
            .map(|one| one.version),
        Some(1)
    );
    // Nothing under the key: WSL with no distro yet.
    assert_eq!(distros_in(&format!("\r\n{}\r\n", root())), vec![]);
}

#[test]
fn reads_which_distros_run_from_wsl_exe_in_either_of_its_encodings_and_nothing_from_what_it_says_where_none_do()
 {
    let known = ["Ubuntu".to_owned(), "Debian".to_owned()];
    assert_eq!(running_in(b"Ubuntu\r\n", &known), vec!["Ubuntu"]);
    // An older WSL prints UTF-16, with a byte-order mark.
    let utf16: Vec<u8> = "\u{FEFF}Ubuntu\r\nDebian\r\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(running_in(&utf16, &known), vec!["Ubuntu", "Debian"]);
    assert!(running_in(b"There are no running distributions.\r\n", &known).is_empty());
}

#[test]
fn looks_at_wsl_only_on_windows_through_reg_exe_and_wsl_exe_and_takes_a_read_that_fails_as_wsl_not_there()
 {
    let cancel = Cancel::new();
    let env = environment();
    let fake = Fake::new(|program| {
        if program.ends_with("reg.exe") {
            ran(0, &reg(), "")
        } else {
            ran(0, "Ubuntu\r\n", "")
        }
    });
    let run =
        |program: &str, args: &[String], options: &WindowsRun<'_>| fake.run(program, args, options);
    assert_eq!(look_at_wsl(&run, &cancel, &env, false), WslLook::default());
    assert!(fake.calls.borrow().is_empty());

    let look = look_at_wsl(&run, &cancel, &env, true);
    assert_eq!(
        look,
        WslLook {
            installed: true,
            distros: vec![
                distro("Ubuntu", 2, true, true),
                distro("Debian", 2, false, false),
                distro("Ubuntu-20.04", 1, false, false),
            ],
        }
    );
    let calls = fake.calls.borrow();
    assert_eq!(calls[0].0, "C:\\Windows\\System32\\reg.exe");
    assert_eq!(calls[0].1, ["query", LXSS, "/s"]);
    // wsl.exe asked only which run, told to speak UTF-8: never for its list, which would offer to install WSL.
    assert_eq!(calls[1].0, "C:\\Windows\\System32\\wsl.exe");
    assert_eq!(calls[1].1, ["--list", "--running", "--quiet"]);
    assert_eq!(
        calls[1]
            .2
            .as_ref()
            .and_then(|e| e.get("WSL_UTF8"))
            .map(String::as_str),
        Some("1")
    );
    drop(calls);

    let none = Fake::new(|_| {
        ran(
            1,
            "",
            "ERROR: The system was unable to find the specified registry key or value.",
        )
    });
    let run_none =
        |program: &str, args: &[String], options: &WindowsRun<'_>| none.run(program, args, options);
    assert_eq!(
        look_at_wsl(&run_none, &cancel, &env, true),
        WslLook::default()
    );
    // A distro list, and wsl.exe failing to say which run: they're all said as stopped, not as missing.
    let quiet = Fake::new(|program| {
        if program.ends_with("reg.exe") {
            ran(0, &reg(), "")
        } else {
            ran(1, "", "Wsl/E_UNEXPECTED")
        }
    });
    let run_quiet = |program: &str, args: &[String], options: &WindowsRun<'_>| {
        quiet.run(program, args, options)
    };
    assert!(
        look_at_wsl(&run_quiet, &cancel, &env, true)
            .distros
            .iter()
            .all(|one| !one.running)
    );
}

#[test]
fn names_a_folder_in_a_distro_from_the_windows_path_it_was_picked_by_either_way_wsl_spells_it_and_refuses_one_that_climbs_out()
 {
    let of = |path: &str| wsl_path_of(path);
    let some = |distro: &str, path: &str| Some((distro.to_owned(), path.to_owned()));
    assert_eq!(
        of("\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api"),
        some("Ubuntu", "/home/maya/code/api")
    );
    assert_eq!(
        of("\\\\wsl$\\Debian\\srv\\site\\"),
        some("Debian", "/srv/site")
    );
    assert_eq!(
        of("//wsl.localhost/Ubuntu-24.04/root"),
        some("Ubuntu-24.04", "/root")
    );
    assert_eq!(of("\\\\WSL.LOCALHOST\\Ubuntu"), some("Ubuntu", "/"));
    assert_eq!(of("\\\\wsl.localhost\\Ubuntu\\home\\..\\etc"), None);
    assert_eq!(of("\\\\wsl.localhost\\..\\x"), None);
    assert_eq!(of("C:\\Users\\maya\\code"), None);
    assert_eq!(of("\\\\server\\share\\code"), None);
    assert_eq!(where_in_distro("/home/maya/code/api"), "~/code/api");
    assert_eq!(where_in_distro("/root"), "~");
    assert_eq!(where_in_distro("/srv/site"), "/srv/site");
}

#[test]
fn holds_a_folder_picked_in_a_distro_by_an_id_the_window_is_given_never_its_path_and_knows_only_the_ids_it_gave()
 {
    let folders = WslFolders::new();
    let held = folders.hold("Ubuntu", "/home/maya/code/api");
    let hex = held.id.strip_prefix("wslfolder_").expect("its prefix");
    assert!(
        hex.len() == 32
            && hex
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    );
    assert_eq!(
        (
            held.distro.as_str(),
            held.name.as_str(),
            held.place.as_str()
        ),
        ("Ubuntu", "api", "~/code/api")
    );
    // The same folder twice: the same id.
    assert_eq!(folders.hold("Ubuntu", "/home/maya/code/api").id, held.id);
    assert_eq!(
        folders.of(&held.id),
        Some(("Ubuntu".to_owned(), "/home/maya/code/api".to_owned()))
    );
    assert_eq!(folders.of("wslfolder_made_up"), None);
    // A distro's root is named after the distro.
    assert_eq!(folders.hold("Debian", "/").name, "Debian");
}

struct Started {
    distro: String,
    alive: bool,
    stopped: bool,
    listeners: Vec<Box<dyn FnOnce() + Send>>,
}

struct FakeKept(Arc<Mutex<Started>>);

impl Kept for FakeKept {
    fn alive(&self) -> bool {
        self.0.lock().unwrap().alive
    }
    fn stop(&self) {
        let mut one = self.0.lock().unwrap();
        one.stopped = true;
        one.alive = false;
    }
    fn ended(&self, listener: Box<dyn FnOnce() + Send>) {
        self.0.lock().unwrap().listeners.push(listener);
    }
}

/// Ends a started keeper as `wsl --terminate` would, and tells whoever listens.
fn end(one: &Arc<Mutex<Started>>) {
    let listeners = {
        let mut one = one.lock().unwrap();
        one.alive = false;
        std::mem::take(&mut one.listeners)
    };
    for listener in listeners {
        listener();
    }
}

#[test]
fn keeps_one_keeper_a_distro_starts_another_where_its_distro_stopped_under_it_and_stops_them_all_as_althar_quits()
 {
    let started: Arc<Mutex<Vec<Arc<Mutex<Started>>>>> = Arc::default();
    let record = started.clone();
    let start: StartKeeper = Box::new(move |distro| {
        let one = Arc::new(Mutex::new(Started {
            distro: distro.to_owned(),
            alive: true,
            stopped: false,
            listeners: Vec::new(),
        }));
        record.lock().unwrap().push(one.clone());
        Ok(Arc::new(FakeKept(one)) as Arc<dyn Kept>)
    });
    let keepers = WslKeepers::new(start);
    let names = || -> Vec<String> {
        started
            .lock()
            .unwrap()
            .iter()
            .map(|one| one.lock().unwrap().distro.clone())
            .collect()
    };
    let nth = |at: usize| started.lock().unwrap()[at].clone();

    keepers.keep("Ubuntu");
    keepers.keep("Ubuntu");
    assert_eq!(names(), ["Ubuntu"]);
    assert!(keepers.keeps("Ubuntu"));
    // `wsl --terminate` ends it: the next keep starts another.
    end(&nth(0));
    assert!(!keepers.keeps("Ubuntu"));
    keepers.keep("Ubuntu");
    keepers.keep("Debian");
    assert_eq!(names(), ["Ubuntu", "Ubuntu", "Debian"]);
    // Forgotten: its keeper goes, the other stays.
    keepers.release("Debian");
    assert!(nth(2).lock().unwrap().stopped);
    assert!(keepers.keeps("Ubuntu"));
    keepers.stop();
    assert!(nth(1).lock().unwrap().stopped);
    // Quitting: nothing new is kept.
    keepers.keep("Ubuntu");
    assert_eq!(started.lock().unwrap().len(), 3);
}
