//! A workspace updated from its window, as `apps/desktop/tests/main/workspaces/workspaceUpdate.test.ts` tests it, with a
//! fake program run in the place of ssh and wsl.exe. Not ported from there: its last group ('whether an update would help
//! an older workspace', `newestHostVersion` and `releaseMakesProjects`, which test release.rs and the shared model).
//! `updateRowsEdges.test.ts` and `updateStopped.test.tsx` test the window's React rows and view, not update.ts.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use althar_client::elsewhere::model::{
    Reach, RemoteWorkspace, UpdateChange, WorkspaceUpdateCheck, WorkspaceUpdated,
};
use althar_contract::transport::https::HttpsTarget;
use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;
use althar_shell::workspaces::release::{
    HOST_RELEASE_KEYS, HostRelease, Product, authenticate_release,
};
use althar_shell::workspaces::run::{Cancel, Ran, RunOptions};
use althar_shell::workspaces::update::{
    Installed, WorkspaceUpdates, change_of, problem_of, updated_from,
};

fn ran(code: Option<i32>, stdout: &str, stderr: &str) -> Ran {
    Ran {
        code,
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        timed_out: false,
    }
}

fn runner() -> RemoteWorkspace {
    RemoteWorkspace {
        id: "h1".to_owned(),
        name: "runner-1".to_owned(),
        workspace_id: format!("home_{}", "1".repeat(32)),
        reach: Reach::Ssh {
            ssh: SshTarget {
                target: "althar@runner-1".to_owned(),
                ..SshTarget::default()
            },
        },
    }
}

fn ubuntu() -> RemoteWorkspace {
    RemoteWorkspace {
        id: "h2".to_owned(),
        name: "Ubuntu".to_owned(),
        workspace_id: format!("home_{}", "2".repeat(32)),
        reach: Reach::Wsl {
            wsl: WslTarget {
                distro: "Ubuntu".to_owned(),
                user: Some("althar".to_owned()),
            },
        },
    }
}

/// The real, published host manifests for linux-x64, as downloaded from their GitHub releases, authenticated under the
/// pinned key.
fn published(version: &str) -> HostRelease {
    let bytes = std::fs::read(format!(
        "{}/../../../desktop/tests/fixtures/althar-host-{version}-linux-x64.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the published manifest");
    let keys: Vec<String> = HOST_RELEASE_KEYS
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    let at = "2026-11-25T22:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond();
    authenticate_release(&bytes, &keys, "x64", at, Product::Host).unwrap()
}

/// What a workspace on a release says of itself (`release-info --json`): what its manifest says.
fn info_of(release: &HostRelease) -> String {
    serde_json::json!({
        "version": release.version,
        "updaterProtocol": 1,
        "apiVersion": release.api_version,
        "storage": release.storage,
        "platform": "linux",
        "arch": "x64",
    })
    .to_string()
}

fn installed_of(release: &HostRelease) -> Installed {
    Installed {
        version: release.version.clone(),
        api_version: release.api_version,
        storage: release.storage.clone(),
        arch: "x64".to_owned(),
    }
}

fn same_data() -> HostRelease {
    HostRelease {
        version: "0.1.1".to_owned(),
        ..published("0.1.0")
    }
}

struct Call {
    program: PathBuf,
    args: Vec<String>,
    environment: Option<HashMap<String, String>>,
}

/// A workspace on 0.1.0: asked what it runs, it says; asked to update, `update` answers.
struct WorkspaceOn {
    calls: Mutex<Vec<Call>>,
    update: Box<dyn Fn() -> Ran + Send + Sync>,
    info: String,
}

fn workspace_on(update: impl Fn() -> Ran + Send + Sync + 'static) -> WorkspaceOn {
    WorkspaceOn {
        calls: Mutex::default(),
        update: Box::new(update),
        info: info_of(&published("0.1.0")),
    }
}

impl WorkspaceOn {
    fn run(&self, program: &Path, args: &[String], options: RunOptions<'_>) -> Ran {
        self.calls.lock().unwrap().push(Call {
            program: program.to_path_buf(),
            args: args.to_vec(),
            environment: options.environment,
        });
        if args
            .last()
            .is_some_and(|last| last.contains("release-info"))
        {
            ran(Some(0), &format!("{}\n", self.info), "")
        } else {
            (self.update)()
        }
    }

    fn update_calls(&self) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| {
                call.args
                    .last()
                    .is_some_and(|last| last.contains(" update --apply"))
            })
            .count()
    }

    fn last_of(&self, index: usize) -> String {
        self.calls.lock().unwrap()[index]
            .args
            .last()
            .unwrap()
            .clone()
    }

    fn last_call(&self) -> String {
        self.calls
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .args
            .last()
            .unwrap()
            .clone()
    }
}

/// Updates over a fake workspace, the newest release as given.
fn updates<'a>(
    on: &'a WorkspaceOn,
    program: &str,
    latest: &'a (dyn Fn(&str, &Cancel, Duration) -> Result<HostRelease, String> + Sync),
) -> WorkspaceUpdates<'a> {
    let run: &'a (dyn Fn(&Path, &[String], RunOptions<'_>) -> Ran + Sync) = Box::leak(Box::new(
        move |p: &Path, a: &[String], o: RunOptions<'_>| on.run(p, a, o),
    ));
    WorkspaceUpdates::new(run, PathBuf::from(program), latest, Cancel::new())
}

fn data_check() -> WorkspaceUpdateCheck {
    WorkspaceUpdateCheck {
        from: "0.1.0".to_owned(),
        to: "0.2.0".to_owned(),
        change: UpdateChange::Data,
    }
}

const NO_NEWER: &str = "There’s no newer Althar for runner-1 yet.";
const UNSAID: &str = "The update changes how runner-1 stores its data, and Althar couldn’t look at it first. Try again.";

#[test]
fn is_updated_once_the_workspaces_own_updater_says_it_applied_the_release() {
    assert_eq!(
        updated_from(
            &ran(
                Some(0),
                "{\"id\":\"u1\",\"state\":\"applied\",\"version\":\"0.42.0\"}\n",
                ""
            ),
            "runner-1"
        ),
        Ok(WorkspaceUpdated::Applied {
            version: Some("0.42.0".to_owned())
        })
    );
}

#[test]
fn says_plainly_why_it_didnt_no_newer_release_ssh_the_updaters_own_words_or_too_long() {
    let said =
        |code, stdout: &str, stderr: &str| updated_from(&ran(code, stdout, stderr), "runner-1");
    assert_eq!(
        said(
            Some(0),
            "{\"state\":\"current\",\"version\":\"0.41.0\"}",
            ""
        ),
        Err(NO_NEWER.to_owned())
    );
    assert_eq!(
        said(
            Some(255),
            "",
            "althar@runner-1: Permission denied (publickey)."
        ),
        Err("SSH couldn’t sign in to runner-1.".to_owned())
    );
    assert_eq!(
        said(
            Some(255),
            "",
            "ssh: connect to host runner-1 port 22: Connection refused"
        ),
        Err("Couldn’t reach runner-1 over SSH.".to_owned())
    );
    assert_eq!(
        said(
            Some(1),
            "",
            "debug1: x\nThis release changes the API or stored-data format.\n"
        ),
        Err(UNSAID.to_owned())
    );
    // The words are the release it runs, which may say home, from before workspaces were called so.
    for place in ["home", "workspace"] {
        assert_eq!(
            said(
                Some(1),
                "",
                &format!("This release moves the {place}’s data to a new format.\n")
            ),
            Err(UNSAID.to_owned())
        );
        assert_eq!(
            said(
                Some(1),
                "",
                &format!("This release serves API version 3, and this {place} serves 2.\n")
            ),
            Err("runner-1’s update needs a newer Althar app. Update this app first.".to_owned())
        );
    }
    assert!(said(None, "", "").unwrap_err().contains("took too long"));
}

/// Opens once, and stays open.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: std::sync::Condvar,
}

impl Gate {
    fn wait(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
    }
    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

fn wait_until(condition: impl Fn() -> bool) {
    for _ in 0..500 {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never came about");
}

#[test]
fn runs_the_workspaces_own_update_over_the_ssh_its_connection_uses_once_for_each_workspace_however_often_its_asked()
 {
    let gate = std::sync::Arc::new(Gate::default());
    let waiting = gate.clone();
    let on = workspace_on(move || {
        waiting.wait();
        ran(Some(0), "{\"state\":\"applied\"}", "")
    });
    let asked = AtomicUsize::new(0);
    let release = same_data();
    let latest = |_: &str, _: &Cancel, _: Duration| {
        asked.fetch_add(1, Ordering::SeqCst);
        Ok(release.clone())
    };
    let updates =
        updates(&on, "/app/bin/althar-host-ssh", &latest).api_version(release.api_version);
    let applied = Ok(WorkspaceUpdated::Applied { version: None });
    std::thread::scope(|scope| {
        let first = scope.spawn(|| updates.update(&runner(), None));
        wait_until(|| on.update_calls() == 1);
        let second = scope.spawn(|| updates.update(&runner(), None));
        std::thread::sleep(Duration::from_millis(150));
        gate.open();
        assert_eq!(first.join().unwrap(), applied);
        assert_eq!(second.join().unwrap(), applied);
    });
    assert_eq!(on.update_calls(), 1);
    // The ssh the window's connection runs, as given: here the Flatpak's; first asked what it runs.
    let programs: Vec<PathBuf> = on
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|call| call.program.clone())
        .collect();
    assert_eq!(programs, vec![PathBuf::from("/app/bin/althar-host-ssh"); 2]);
    assert!(on.last_of(0).contains("release-info --json"));
    assert!(on.last_of(1).contains("update --apply --wait --json"));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    // Done, the next ask runs again, the newest release's manifest kept from the last.
    assert_eq!(updates.update(&runner(), None), applied);
    assert_eq!(on.update_calls(), 2);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[test]
fn makes_the_window_the_owner_of_a_workspace_it_updated_over_ssh_and_of_none_it_didnt_update_or_reached_otherwise()
 {
    let claimed = Mutex::new(Vec::<String>::new());
    let claim = |workspace: &RemoteWorkspace, _: &Cancel| {
        claimed.lock().unwrap().push(workspace.id.clone())
    };
    let release = same_data();
    let latest = |_: &str, _: &Cancel, _: Duration| Ok(release.clone());
    let applied_on = workspace_on(|| ran(Some(0), "{\"state\":\"applied\"}", ""));
    let applied = updates(&applied_on, "ssh", &latest)
        .wsl(PathBuf::from("wsl.exe"))
        .claim(&claim)
        .api_version(release.api_version);
    let done = Ok(WorkspaceUpdated::Applied { version: None });
    assert_eq!(applied.update(&runner(), None), done);
    assert_eq!(*claimed.lock().unwrap(), ["h1"]);
    assert_eq!(applied.update(&ubuntu(), None), done);
    let current_on = workspace_on(|| ran(Some(0), "{\"state\":\"current\"}", ""));
    let none = updates(&current_on, "ssh", &latest)
        .claim(&claim)
        .api_version(release.api_version);
    assert!(
        none.update(&runner(), None)
            .unwrap_err()
            .contains("no newer")
    );
    assert_eq!(*claimed.lock().unwrap(), ["h1"]);
}

#[test]
fn updates_a_workspace_in_a_wsl_distro_through_wsl_exe_as_its_user_with_nothing_of_windows_own_environment()
 {
    let on = workspace_on(|| ran(Some(0), "{\"state\":\"applied\"}", ""));
    let wsl = "C:\\Windows\\System32\\wsl.exe";
    let release = same_data();
    let latest = |_: &str, _: &Cancel, _: Duration| Ok(release.clone());
    let through = updates(&on, "ssh", &latest)
        .wsl(PathBuf::from(wsl))
        .api_version(release.api_version);
    assert_eq!(
        through.update(&ubuntu(), None),
        Ok(WorkspaceUpdated::Applied { version: None })
    );
    {
        let calls = on.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        for call in calls.iter() {
            assert_eq!(call.program, PathBuf::from(wsl));
            assert_eq!(
                call.args[..9],
                [
                    "--distribution",
                    "Ubuntu",
                    "--user",
                    "althar",
                    "--cd",
                    "~",
                    "--exec",
                    "/bin/sh",
                    "-c"
                ]
            );
            let environment = call.environment.as_ref().unwrap();
            assert_eq!(environment.get("WSL_UTF8").map(String::as_str), Some("1"));
        }
    }
    assert!(on.last_of(0).contains("release-info --json"));
    assert!(on.last_of(1).contains("update --apply --wait --json"));
    // Off Windows there's no wsl.exe to reach it by.
    let elsewhere = updates(&on, "ssh", &latest).api_version(release.api_version);
    assert!(elsewhere.check(&ubuntu()).unwrap_err().contains("Ubuntu"));
}

#[test]
fn asks_before_0_1_0_to_0_2_0_which_moves_the_data_and_then_lets_the_workspaces_updater_apply_it() {
    let (from, to) = (published("0.1.0"), published("0.2.0"));
    // The published pair: one API, two storage formats.
    assert_eq!([from.api_version, to.api_version], [1, 1]);
    assert_ne!(from.storage, to.storage);
    assert_eq!(change_of(&installed_of(&from), &to, 1), data_check());

    let on = workspace_on(|| ran(Some(0), "{\"state\":\"applied\",\"version\":\"0.2.0\"}", ""));
    let latest = |_: &str, _: &Cancel, _: Duration| Ok(to.clone());
    let updates = updates(&on, "/usr/bin/ssh", &latest).api_version(1);
    assert_eq!(updates.check(&runner()), Ok(data_check()));
    // Not accepted: nothing runs on the workspace but the look.
    assert_eq!(
        updates.update(&runner(), None),
        Ok(WorkspaceUpdated::Confirm {
            check: data_check()
        })
    );
    // Accepted for another release: asked again.
    assert!(matches!(
        updates.update(&runner(), Some("0.1.9")),
        Ok(WorkspaceUpdated::Confirm { .. })
    ));
    assert_eq!(on.update_calls(), 0);
    // Accepted: the workspace's own updater, told the change is approved.
    assert_eq!(
        updates.update(&runner(), Some("0.2.0")),
        Ok(WorkspaceUpdated::Applied {
            version: Some("0.2.0".to_owned())
        })
    );
    assert!(
        on.last_call()
            .contains("update --apply --allow-incompatible --wait --json")
    );
}

#[test]
fn never_approves_a_release_of_an_api_this_app_doesnt_speak_and_says_what_to_do() {
    let newer = HostRelease {
        version: "0.3.0".to_owned(),
        api_version: 2,
        ..published("0.2.0")
    };
    let on = workspace_on(|| ran(Some(0), "{\"state\":\"applied\"}", ""));
    let latest = |_: &str, _: &Cancel, _: Duration| Ok(newer.clone());
    let updates = updates(&on, "/usr/bin/ssh", &latest).api_version(1);
    assert_eq!(updates.check(&runner()).unwrap().change, UpdateChange::Api);
    assert_eq!(
        updates.update(&runner(), Some("0.3.0")),
        Err("Althar 0.3.0 for runner-1 needs a newer Althar app. Update this app first, then runner-1.".to_owned())
    );
    assert_eq!(on.update_calls(), 0);
    // A release no newer than what it runs changes nothing.
    let running = Installed {
        version: "0.3.0".to_owned(),
        api_version: 1,
        storage: "a".to_owned(),
        arch: "x64".to_owned(),
    };
    assert_eq!(change_of(&running, &newer, 1).change, UpdateChange::None);
}

#[test]
fn updates_as_it_would_where_it_cant_look_first_and_the_workspaces_refusal_says_to_try_again() {
    let on = workspace_on(|| {
        ran(
            Some(1),
            "",
            "This release changes the API or stored-data format. Apply it explicitly.\n",
        )
    });
    let latest = |_: &str, _: &Cancel, _: Duration| Err::<HostRelease, _>("offline".to_owned());
    let logged = Mutex::new(Vec::<String>::new());
    let log = |line: &str| logged.lock().unwrap().push(line.to_owned());
    let updates = updates(&on, "/usr/bin/ssh", &latest).log(&log);
    assert_eq!(updates.update(&runner(), None), Err(UNSAID.to_owned()));
    assert!(on.last_call().contains("update --apply --wait --json"));
    assert!(
        logged
            .lock()
            .unwrap()
            .contains(&"What updating runner-1 changes couldn’t be found out: offline".to_owned())
    );
}

#[test]
fn says_in_a_short_line_what_the_workspaces_updater_found_went_wrong() {
    let kept = " The installed release is unchanged.";
    let problem = |said: &str| problem_of(said, "runner-1");
    // What runner-1 said: its updater, 0.1.0, says only that the download didn't complete.
    assert_eq!(
        problem(
            "The host update could not be downloaded completely. The installed release is unchanged; try again when the update source is available."
        ),
        "runner-1 couldn’t download the update."
    );
    // Later updaters say what failed.
    assert_eq!(
        problem(&format!("DNS didn’t answer for api.github.com.{kept}")),
        "runner-1’s DNS didn’t answer for api.github.com."
    );
    assert_eq!(
        problem(&format!("Couldn’t connect to github.com.{kept}")),
        "runner-1 couldn’t connect to github.com."
    );
    assert_eq!(
        problem(&format!("github.com took too long to answer.{kept}")),
        "github.com took too long to answer runner-1."
    );
    assert_eq!(
        problem(&format!(
            "api.github.com is limiting requests from this computer. Try again in an hour.{kept}"
        )),
        "api.github.com is limiting requests from runner-1. Try again in an hour."
    );
    assert_eq!(
        problem(&format!("api.github.com answered with HTTP 404.{kept}")),
        "api.github.com answered runner-1 with HTTP 404."
    );
    assert_eq!(
        problem(
            "No authenticated host release is available from the configured update source. The installed host is unchanged."
        ),
        "runner-1 found no update it could take."
    );
    assert_eq!(
        problem(
            "The downloaded host release does not match its authenticated digest and size. It will not be installed."
        ),
        "The update runner-1 downloaded was damaged. Nothing changed."
    );
    // Anything else: its first sentence.
    assert_eq!(
        problem(
            "An update or recovery transaction owns this installation. Downloading will resume after it is resolved."
        ),
        "An update or recovery transaction owns this installation."
    );
}

#[test]
fn asks_a_0_1_0_workspace_again_where_its_download_failed_and_logs_what_the_workspace_said_in_full()
{
    let failed = || {
        ran(
            Some(1),
            "",
            "The host update could not be downloaded completely. The installed release is unchanged; try again when the update source is available.\n",
        )
    };
    let release = same_data();
    let latest = |_: &str, _: &Cancel, _: Duration| Ok(release.clone());
    let answers = Mutex::new(VecDeque::from([
        failed(),
        failed(),
        ran(Some(0), "{\"state\":\"current\",\"version\":\"0.1.0\"}", ""),
    ]));
    let asked = std::sync::Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let on = workspace_on(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        answers.lock().unwrap().pop_front().unwrap()
    });
    let logged = Mutex::new(Vec::<String>::new());
    let log = |line: &str| logged.lock().unwrap().push(line.to_owned());
    let updates = updates(&on, "/usr/bin/ssh", &latest)
        .log(&log)
        .api_version(release.api_version);
    // Through, it says what the workspace found: nothing newer.
    assert_eq!(updates.update(&runner(), None), Err(NO_NEWER.to_owned()));
    assert_eq!(asked.load(Ordering::SeqCst), 3);
    assert!(logged.lock().unwrap().iter().any(|line| line.contains(
        "Updating runner-1 stopped (exit 1): The host update could not be downloaded completely."
    )));

    // Three times at most, then its line.
    let always = std::sync::Arc::new(AtomicUsize::new(0));
    let counted = always.clone();
    let on = workspace_on(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        failed()
    });
    let again = self::updates(&on, "/usr/bin/ssh", &latest).api_version(release.api_version);
    assert_eq!(
        again.update(&runner(), None),
        Err("runner-1 couldn’t download the update.".to_owned())
    );
    assert_eq!(always.load(Ordering::SeqCst), 3);

    // What trying again won't change is said at once.
    let other = std::sync::Arc::new(AtomicUsize::new(0));
    let counted = other.clone();
    let on = workspace_on(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        ran(
            Some(1),
            "",
            "An update or recovery transaction owns this installation.",
        )
    });
    let once = self::updates(&on, "/usr/bin/ssh", &latest).api_version(release.api_version);
    assert_eq!(
        once.update(&runner(), None),
        Err("An update or recovery transaction owns this installation.".to_owned())
    );
    assert_eq!(other.load(Ordering::SeqCst), 1);
}

/// A workspace paired by its code has no way in to update it by: it says so, and runs nothing.
#[test]
fn a_paired_workspace_isnt_updated_from_its_window() {
    let on = workspace_on(|| unreachable!("nothing is run"));
    let latest = |_: &str, _: &Cancel, _: Duration| unreachable!("no release is looked for");
    let paired = RemoteWorkspace {
        reach: Reach::Https {
            https: HttpsTarget {
                origin: "https://studio.example.com:8443".to_owned(),
                workspace_id: format!("home_{}", "1".repeat(32)),
                device_id: format!("dev_{}", "3".repeat(32)),
                tls_key_pin: "ab".repeat(32),
                relays: None,
                tls_certificate: None,
            },
        },
        ..runner()
    };
    assert_eq!(
        updates(&on, "ssh", &latest).check(&paired),
        Err("Only a workspace reached over SSH updates from its window.".to_owned())
    );
}
