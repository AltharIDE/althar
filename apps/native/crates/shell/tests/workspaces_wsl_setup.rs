//! Setting a workspace up in a WSL distro, as `apps/desktop/tests/main/workspaces/wslSetup.test.ts` tests it: a fake wsl.exe
//! (`setup::testing`) answers as a distro would, wsl.sh as root (its account, systemd, lingering) and ssh.sh's protocol as
//! the workspace's user, and the setup is followed until the workspace answers, through WSL's own troubles. Then the pieces
//! `wslParts.test.ts`'s last two tests have (systemd in wsl.conf, WSL's own troubles), and the scripts and command lines
//! `wslSetup.ts` makes, which the TS tests only reach through a whole setup.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_client::elsewhere::model::{SetupAction, SetupPhase, SetupTarget};
use althar_contract::transport::wsl::WslTarget;
use althar_shell::workspaces::setup::is_final;
use althar_shell::workspaces::setup::testing::{
    Answer, DEVICE, Fake, HOME, Harness, call, event, failing, finished, host_status, looked, ok,
    ran, release, said,
};
use althar_shell::workspaces::wsl::wsl_setup::{
    with_systemd, wsl_bootstrap, wsl_copy_in, wsl_login, wsl_root, wsl_trouble_of,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

#[test]
fn turns_systemd_on_in_a_distros_wsl_conf_keeping_the_rest_of_it_line_for_line() {
    assert_eq!(with_systemd(""), "[boot]\nsystemd=true\n");
    assert_eq!(
        with_systemd("[network]\nhostname=box\n"),
        "[network]\nhostname=box\n\n[boot]\nsystemd=true\n"
    );
    assert_eq!(
        with_systemd("[boot]\ncommand=echo hi\n[user]\ndefault=maya\n"),
        "[boot]\ncommand=echo hi\nsystemd=true\n[user]\ndefault=maya\n"
    );
    assert_eq!(
        with_systemd("[Boot]\r\nsystemd = false\r\n"),
        "[Boot]\nsystemd=true\n"
    );
    assert_eq!(
        with_systemd("[boot]\nsystemd=true\nsystemd=false\n"),
        "[boot]\nsystemd=true\n"
    );
}

#[test]
fn knows_wsls_own_troubles_by_their_codes_whichever_stream_says_them_and_nothing_else_as_one() {
    assert_eq!(
        wsl_trouble_of("Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND", ""),
        Some("WslDistroMissing")
    );
    let spread: String = "Error code: Wsl/WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED"
        .chars()
        .flat_map(|one| [one, '\0'])
        .collect();
    assert_eq!(wsl_trouble_of("", &spread), Some("WslNotInstalled"));
    assert_eq!(
        wsl_trouble_of("Error code: Wsl/Service/CreateInstance/E_ACCESSDENIED", ""),
        Some("WslWontStart")
    );
    assert_eq!(wsl_trouble_of("sh: 1: althar-host: not found", ""), None);
}

fn ubuntu(user: Option<&str>) -> WslTarget {
    WslTarget {
        distro: "Ubuntu".into(),
        user: user.map(str::to_owned),
    }
}

#[test]
fn pipes_the_bootstrap_to_the_distros_sh_as_its_user_and_wsl_sh_as_root_with_the_operation_set_before_it()
 {
    let user = wsl_bootstrap(&ubuntu(Some("althar")), "probe", &["1".into()]).unwrap();
    assert_eq!(
        user.args[..4],
        ["--distribution", "Ubuntu", "--user", "althar"]
    );
    // The user's systemd is found where it listens, whatever WSLg set.
    assert!(
        user.input
            .starts_with("export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\"")
    );
    assert!(user.input.contains("\nset -- 'probe' '1'\n"));
    let root = wsl_root(&ubuntu(None), "prepare", &["root".into()]).unwrap();
    assert_eq!(
        root.args[..4],
        ["--distribution", "Ubuntu", "--user", "root"]
    );
    assert!(root.input.starts_with("set -- 'prepare' 'root'\n"));
    assert!(
        wsl_root(&ubuntu(None), "wsl-conf", &[])
            .unwrap()
            .input
            .starts_with("set -- 'wsl-conf'\n")
    );
    assert!(wsl_bootstrap(&ubuntu(Some("../etc")), "probe", &[]).is_err());
}

#[test]
fn asks_who_the_distro_runs_as_and_copies_the_archive_in_through_mnt() {
    let login = wsl_login(&ubuntu(None)).unwrap();
    assert_eq!(
        login[login.len() - 3..],
        ["/bin/sh", "-c", "id -un && id -u"]
    );
    let copy = wsl_copy_in(
        &ubuntu(None),
        "C:\\scratch\\a.tar.gz",
        "/home/althar/up/archive.partial",
    )
    .unwrap();
    assert_eq!(
        copy[copy.len() - 2..],
        ["C:\\scratch\\a.tar.gz", "/home/althar/up/archive.partial"]
    );
}

type Answers = Vec<(&'static str, Vec<Answer>)>;

fn ubuntu_target() -> SetupTarget {
    SetupTarget::Wsl(WslTarget {
        distro: "Ubuntu".into(),
        user: None,
    })
}

/// wsl.exe's own words, as an older WSL prints them: UTF-16, read as UTF-8, a NUL after every character.
fn utf16(text: &str) -> String {
    text.chars().flat_map(|one| [one, '\0']).collect()
}

/// Ubuntu as installed: root its default user, systemd on, a workspace made in it from a download.
fn goes_through() -> Answers {
    let r = release();
    vec![
        ("login", vec![ok("root\n0\n")]),
        (
            "root prepare",
            vec![ok(&[
                event("setup", "done", json!({ "login": "althar" })),
                event("look", "done", json!({ "login": "althar", "linger": true })),
            ]
            .join("\n"))],
        ),
        ("probe", vec![ok(&looked(json!({ "login": "althar" })))]),
        (
            "status",
            vec![
                failing(
                    1,
                    &event("setup", "failed", json!({ "code": "SetupNotFound" })),
                ),
                ok(&host_status("done", &finished())),
            ],
        ),
        (
            "install",
            vec![ok(&[
                looked(json!({ "login": "althar" })),
                event(
                    "get",
                    "started",
                    json!({ "bytes": 0, "totalBytes": r.bytes }),
                ),
                event(
                    "get",
                    "done",
                    json!({ "bytes": r.bytes, "totalBytes": r.bytes }),
                ),
                event("setup", "started", json!({ "detached": true })),
            ]
            .join("\n"))],
        ),
    ]
}

fn with(over: Answers) -> Answers {
    let mut base = goes_through();
    for (key, list) in over {
        base.retain(|(existing, _)| *existing != key);
        base.push((key, list));
    }
    base
}

fn distro(answers: Answers) -> Harness {
    Harness::new(Fake::new(answers, true))
}

#[test]
fn sets_a_distro_up_through_wsl_exe_making_it_a_user_of_its_own_where_its_default_is_root_keeping_it_running_until_the_workspace_answers()
 {
    let at = distro(goes_through());
    at.setups
        .start(SetupTarget::Wsl(WslTarget {
            distro: "Ubuntu".into(),
            user: None,
        }))
        .unwrap();
    // At once, before the distro says anything.
    let first = at.told()[0].clone().unwrap();
    assert_eq!(
        (first.phase, first.at, first.target),
        (SetupPhase::Running, 0, ubuntu_target())
    );
    let done = at.settled(SetupPhase::Done);
    // The workspace runs as althar, which wsl.sh made: the target follows, so its connection logs in as it.
    assert_eq!(
        done.target,
        SetupTarget::Wsl(WslTarget {
            distro: "Ubuntu".into(),
            user: Some("althar".into())
        })
    );
    assert!(done.made_user);
    assert_eq!(done.at, 5);
    assert_eq!(done.version.as_deref(), Some("0.14.2"));
    let identity = done.identity.clone().unwrap();
    assert_eq!(
        (
            identity.workspace_id.as_str(),
            identity.host_device_id.as_str()
        ),
        (HOME, DEVICE)
    );
    // Kept running while Althar is open, so WSL doesn't stop it between the steps.
    assert_eq!(*at.fake.kept.lock().unwrap(), ["Ubuntu"]);
    // wsl.sh as root, then ssh.sh as the user it made: never as root, and never through ssh.
    assert_eq!(
        at.fake.operations()[..3],
        ["login", "root prepare", "probe"]
    );
    assert!(
        at.fake.asked_of("root prepare")[0]
            .input
            .as_deref()
            .unwrap()
            .starts_with("set -- 'prepare' 'root'\n")
    );
    let probe = &at.fake.asked_of("probe")[0];
    assert_eq!(
        probe.args[..4],
        ["--distribution", "Ubuntu", "--user", "althar"]
    );
    // The user's systemd is found where it listens, whatever WSLg set.
    assert!(
        probe
            .input
            .as_deref()
            .unwrap()
            .starts_with("export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\"")
    );
    // What it ran, to show: wsl.exe's lines, not ssh's.
    assert_eq!(done.log[0], "$ wsl --distribution Ubuntu");
    assert!(
        done.log
            .iter()
            .any(|line| line.starts_with("$ wsl --distribution Ubuntu --user althar"))
    );
    assert!(!done.log.iter().any(|line| line.starts_with("$ ssh")));
}

#[test]
fn stops_on_systemd_off_with_no_try_again_and_turns_it_on_in_wsl_conf_and_restarts_the_distro_when_the_person_asks()
 {
    let prepared = goes_through().remove(1).1.remove(0);
    let at = distro(with(vec![
        (
            "root prepare",
            vec![
                failing(1, &event("look", "failed", json!({ "code": "NoSystemd" }))),
                prepared,
            ],
        ),
        (
            "root wsl-conf",
            vec![ok(
                "[network]\nhostname=box\n[boot]\nsystemd=false\ncommand=echo hi\n",
            )],
        ),
        (
            "root systemd",
            vec![ok(&event("setup", "done", json!({ "systemd": true })))],
        ),
        ("terminate", vec![ok("")]),
    ]));
    at.setups.start(ubuntu_target()).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("NoSystemd"));
    assert_eq!(failed.at, 1);
    // Try again can't help: the distro must be started again with systemd on, which is the person's to say.
    assert!(is_final(&failed.target, failed.problem.as_deref()));
    at.setups.act(SetupAction::Systemd);
    let done = at.settled(SetupPhase::Done);
    assert_eq!(done.systemd, Some(true));
    // wsl.conf kept line for line, systemd turned on in [boot] in place of what it said.
    let written = at.fake.asked_of("root systemd")[0].input.clone().unwrap();
    let encoded = written
        .strip_prefix("set -- 'systemd' '")
        .and_then(|rest| rest.split('\'').next())
        .unwrap();
    assert_eq!(
        String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap(),
        "[network]\nhostname=box\n[boot]\nsystemd=true\ncommand=echo hi\n"
    );
    // Restarted after it's written, before it's made ready again.
    let operations = at.fake.operations();
    let first = |name: &str| operations.iter().position(|one| one == name).unwrap();
    let last = |name: &str| operations.iter().rposition(|one| one == name).unwrap();
    assert!(first("terminate") > first("root systemd"));
    assert!(last("root prepare") > first("terminate"));
    assert_eq!(
        at.fake.asked_of("terminate")[0].args,
        ["--terminate", "Ubuntu"]
    );
    // Its keeper let go before the distro stops, so the one kept as it starts again is new rather than the one going.
    assert_eq!(*at.fake.let_goes.lock().unwrap(), ["Ubuntu"]);
    assert!(first("let go") < first("terminate"));
    assert_eq!(at.fake.kept.lock().unwrap().last().unwrap(), "Ubuntu");
}

#[test]
fn says_wsls_own_troubles_by_wsls_codes_read_from_its_utf_16_words_with_try_again_only_where_it_can_help()
 {
    let trouble = |stderr: &str| {
        let at = distro(vec![("login", vec![said(1, "", &utf16(stderr))])]);
        at.setups.start(ubuntu_target()).unwrap();
        at.settled(SetupPhase::Failed)
    };
    let missing = trouble(
        "There is no distribution with the supplied name.\r\nError code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND\r\n",
    );
    assert_eq!(missing.problem.as_deref(), Some("WslDistroMissing"));
    assert_eq!(missing.at, 0);

    let failed = trouble(
        "WSL2 requires an update to its kernel component.\r\nError code: Wsl/Service/CreateInstance/HCS_E_HYPERV_NOT_INSTALLED\r\n",
    );
    assert_eq!(failed.problem.as_deref(), Some("WslNotInstalled"));
    assert!(is_final(&failed.target, failed.problem.as_deref()));

    // A distro that won't start: Try again, once WSL is restarted, may well help.
    let stopped = trouble("Error code: Wsl/Service/E_UNEXPECTED\r\n");
    assert_eq!(stopped.problem.as_deref(), Some("WslWontStart"));
    assert!(!is_final(&stopped.target, stopped.problem.as_deref()));
}

#[test]
fn copies_althar_host_in_from_this_pc_by_itself_where_the_distro_cant_download_it_checked_the_same()
{
    // The distro has no setup until althar-host is copied in and installed from there.
    let uploaded = Arc::new(AtomicBool::new(false));
    let (asked, installing) = (uploaded.clone(), uploaded.clone());
    let at = distro(with(vec![
        (
            "status",
            vec![call(move |_, _| {
                if asked.load(Ordering::SeqCst) {
                    ran(0, &host_status("done", &finished()), "")
                } else {
                    ran(1, &event("setup", "failed", json!({ "code": "SetupNotFound" })), "")
                }
            })],
        ),
        (
            "install",
            vec![call(move |_, options| {
                let looked = looked(json!({ "login": "althar" }));
                if !options.input.as_deref().unwrap_or("").contains("'install' 'upload'") {
                    return ran(
                        1,
                        &[
                            looked,
                            event("get", "started", json!({ "bytes": 0, "totalBytes": 1 })),
                            event("get", "failed", json!({ "code": "CannotDownload" })),
                        ]
                        .join("\n"),
                        "",
                    );
                }
                installing.store(true, Ordering::SeqCst);
                ran(
                    0,
                    &[looked, event("setup", "started", json!({ "detached": true }))].join("\n"),
                    "",
                )
            })],
        ),
        (
            "prepare-upload",
            vec![ok(&[
                looked(json!({ "login": "althar" })),
                event(
                    "get",
                    "started",
                    json!({ "uploadId": "Ab12Cd34", "uploadPath": "/home/althar/up/archive.partial" }),
                ),
            ]
            .join("\n"))],
        ),
        ("copy", vec![ok("")]),
    ]));
    at.setups.start(ubuntu_target()).unwrap();
    let done = at.settled(SetupPhase::Done);
    // No one asked: in a distro, a download that can't be had is copied from this PC at once.
    assert!(done.upload);
    let copy = &at.fake.asked_of("copy")[0];
    assert_eq!(
        copy.args[copy.args.len() - 2..],
        [
            Path::new("/scratch/0")
                .join("althar-host.tar.gz")
                .to_string_lossy(),
            "/home/althar/up/archive.partial".into()
        ]
    );
    let last = at.fake.asked_of("install").pop().unwrap();
    assert!(
        last.input
            .unwrap()
            .contains(&format!("'install' 'upload' '{}'", release().sha256))
    );
}

#[test]
fn refuses_a_distro_by_a_name_wsl_could_never_have_and_a_setup_in_wsl_off_windows() {
    let at = distro(goes_through());
    assert!(
        at.setups
            .start(SetupTarget::Wsl(WslTarget {
                distro: "../etc".into(),
                user: None
            }))
            .is_err()
    );
    let off_windows = Harness::new(Fake::new(goes_through(), false));
    assert!(off_windows.setups.start(ubuntu_target()).is_err());
}
