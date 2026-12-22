//! Setting a workspace up over SSH, as `apps/desktop/tests/main/workspaces/workspaceSetup.test.ts` tests it: a fake OpenSSH
//! (`setup::testing`) answers each operation as a server would, and the setup is followed until the workspace answers,
//! through its troubles. Not ported here: the file's last three tests (a release authenticated under a pinned key, found
//! on GitHub, found for the API the app speaks) test `release.ts`, whose tests are `workspaces_release.rs`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use althar_client::elsewhere::model::{HostKey, SetupAction, SetupPhase, SetupTarget};
use althar_contract::transport::ssh::SshTarget;
use althar_shell::workspaces::release::ReleaseProblem;
use althar_shell::workspaces::setup::logged_in_with;
use althar_shell::workspaces::setup::testing::{
    Answer, DEVICE, Fake, HOME, Harness, call, event, failing, fingerprint, finished, host_status,
    looked, ok, ran, release, said, wait_for,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

const SAVED: &str = "/profile/home-setup.json";

fn blob(text: &str) -> String {
    STANDARD.encode(text)
}

type Answers = Vec<(&'static str, Vec<Answer>)>;

fn not_found() -> String {
    event("setup", "failed", json!({ "code": "SetupNotFound" }))
}

fn go(target: &str) -> SetupTarget {
    SetupTarget::Ssh(SshTarget {
        target: target.to_owned(),
        ..SshTarget::default()
    })
}

fn go_on(target: &str, port: u16) -> SetupTarget {
    SetupTarget::Ssh(SshTarget {
        target: target.to_owned(),
        port: Some(port),
        ..SshTarget::default()
    })
}

/// A server that sets a workspace up from a download, by what it is asked.
fn goes_through() -> Answers {
    let r = release();
    vec![
        ("probe", vec![ok(&looked(json!({})))]),
        (
            "status",
            vec![
                failing(1, &not_found()),
                ok(&host_status("done", &finished())),
            ],
        ),
        (
            "install",
            vec![ok(&[
                looked(json!({})),
                event(
                    "get",
                    "started",
                    json!({ "bytes": 0, "totalBytes": r.bytes }),
                ),
                event(
                    "get",
                    "progress",
                    json!({ "bytes": 20_000_000, "totalBytes": r.bytes }),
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

/// The server as given, over what goes through.
fn with(over: Answers) -> Answers {
    let mut base = goes_through();
    for (key, list) in over {
        base.retain(|(existing, _)| *existing != key);
        base.push((key, list));
    }
    base
}

fn server(answers: Answers) -> Harness {
    Harness::new(Fake::new(answers, false))
}

#[test]
fn sets_a_workspace_up_step_by_step_downloading_the_verified_release_on_the_server_and_follows_it_until_the_workspace_answers()
 {
    let at = server(goes_through());
    at.setups.start(go_on("deploy@vps.test", 2222)).unwrap();
    // At once, before the server says anything.
    let first = at.told()[0].clone().unwrap();
    assert_eq!(first.phase, SetupPhase::Running);
    assert_eq!(first.at, 0);
    assert_eq!(first.target, go_on("deploy@vps.test", 2222));
    let done = at.settled(SetupPhase::Done);
    // The workspace it made, as the server says: what the window's own check must find there.
    assert_eq!(done.at, 5);
    assert_eq!(done.version.as_deref(), Some("0.14.2"));
    let facts = done.facts.clone().unwrap();
    assert_eq!((facts.arch.as_str(), facts.git), ("x64", true));
    let identity = done.identity.clone().unwrap();
    assert_eq!(
        (
            identity.workspace_id.as_str(),
            identity.host_device_id.as_str()
        ),
        (HOME, DEVICE)
    );
    assert!(at.told().iter().flatten().any(|one| {
        one.progress
            .is_some_and(|progress| progress.bytes == 20_000_000)
    }));
    let install = &at.fake.asked_of("install")[0];
    // Strict host keys, the person's own port, and the release's digest, sizes and signed envelope, each quoted.
    for wanted in [
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-p",
        "2222",
        "deploy@vps.test",
    ] {
        assert!(install.args.iter().any(|one| one == wanted), "{wanted}");
    }
    let r = release();
    assert_eq!(
        install.args.last().unwrap(),
        &format!(
            "sh -s -- 'install' 'download' '{}' '{}' '{}' '{}' '{}' '{}'",
            r.sha256,
            r.bytes,
            r.unpacked_bytes,
            r.url,
            STANDARD.encode(&r.envelope),
            STANDARD.encode(r.key.as_bytes())
        )
    );
    assert_eq!(*at.fake.releases_asked.lock().unwrap(), ["x64"]);
    assert!(
        done.log
            .contains(&format!("althar-host status: ready, {HOME}"))
    );
    // Kept until it's connected or dismissed, so a restart of Althar opens on it.
    // Its file is written after it says it's done, on a thread of its own.
    let kept = || -> serde_json::Value {
        at.fake
            .file(SAVED)
            .map(|text| serde_json::from_str(&text).unwrap())
            .unwrap_or_default()
    };
    wait_for(|| kept()["at"] == 5);
    let kept = kept();
    assert_eq!(kept["target"]["target"], "deploy@vps.test");
    at.setups.act(SetupAction::Dismiss);
    assert_eq!(at.told().last().unwrap(), &None);
    wait_for(|| {
        at.setups.state();
        at.fake.file(SAVED).is_none()
    });
}

#[test]
fn makes_the_window_the_owner_of_the_workspace_it_set_up_once_it_answers_and_before_the_window_is_told_its_done()
 {
    let at = server(goes_through());
    let phases = Arc::new(Mutex::new(Vec::new()));
    let claims = Arc::new(Mutex::new(Vec::new()));
    let (seen, told, claimed) = (phases.clone(), at.told.clone(), claims.clone());
    *at.fake.claim_hook.lock().unwrap() = Some(Arc::new(move |target, workspace, _| {
        seen.lock()
            .unwrap()
            .extend(told.lock().unwrap().iter().flatten().map(|one| one.phase));
        claimed
            .lock()
            .unwrap()
            .push((target.clone(), workspace.to_owned()));
    }));
    at.setups.start(go_on("deploy@vps.test", 2222)).unwrap();
    at.settled(SetupPhase::Done);
    let SetupTarget::Ssh(target) = go_on("deploy@vps.test", 2222) else {
        unreachable!()
    };
    assert_eq!(*claims.lock().unwrap(), [(target, HOME.to_owned())]);
    assert!(!phases.lock().unwrap().contains(&SetupPhase::Done));
}

const NO_KEY: &str = "No ED25519 host key is known for vps.test and you have requested strict checking.\nHost key verification failed.";

/// A server whose key is seen for the first time.
fn first_time(known: &str) -> Answers {
    with(vec![
        ("probe", vec![said(255, "", NO_KEY), ok(&looked(json!({})))]),
        (
            "resolve",
            vec![ok(&format!(
                "hostname vps.test\nport 22\nuserknownhostsfile {known}\n"
            ))],
        ),
        (
            "ssh-keyscan",
            vec![ok(&format!(
                "vps.test ssh-ed25519 {}\n",
                blob("server host key")
            ))],
        ),
    ])
}

#[test]
fn asks_the_person_to_trust_a_servers_key_seen_the_first_time_keeps_it_in_known_hosts_and_goes_on()
{
    let key = blob("server host key");
    let login = blob("login key");
    let at = server(with(vec![
        ("probe", vec![said(255, "", NO_KEY), ok(&looked(json!({})))]),
        (
            "resolve",
            vec![ok(
                "hostname vps.test\nport 22\nuserknownhostsfile /home/me/.ssh/known_hosts /home/me/.ssh/known_hosts2\n",
            )],
        ),
        (
            "ssh-keyscan",
            vec![ok(&format!(
                "vps.test ssh-rsa {login}\nvps.test ssh-ed25519 {key}\n"
            ))],
        ),
    ]));
    at.setups.start(go("deploy@vps.test")).unwrap();
    let asking = at.settled(SetupPhase::Trust);
    assert_eq!(
        asking.host_key,
        Some(HostKey {
            host: "vps.test".into(),
            kind: "ED25519".into(),
            fingerprint: fingerprint(&key),
        })
    );
    assert_eq!(at.fake.file("/home/me/.ssh/known_hosts"), None);
    at.setups.act(SetupAction::Trust);
    assert_eq!(
        at.fake.file("/home/me/.ssh/known_hosts"),
        Some(format!("vps.test ssh-ed25519 {key}\n"))
    );
    at.settled(SetupPhase::Done);
}

#[test]
fn stops_on_a_trouble_it_can_be_tried_again_from_where_the_key_cant_be_kept() {
    let at = server(first_time("/home/me/.ssh/known_hosts"));
    *at.fake.append_hook.lock().unwrap() =
        Some(Arc::new(|_, _| Err("EACCES: permission denied".to_owned())));
    at.setups.start(go("deploy@vps.test")).unwrap();
    at.settled(SetupPhase::Trust);
    at.setups.act(SetupAction::Trust);
    let failed = at.setups.state().unwrap();
    assert_eq!(failed.phase, SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("KnownHostsUnwritable"));
    assert!(failed.log.last().unwrap().contains("EACCES"));
}

#[test]
fn leaves_a_setup_stopped_while_its_key_was_being_kept_stopped_rather_than_going_on_with_it() {
    let at = server(first_time("/home/me/.ssh/known_hosts"));
    let entered = Arc::new(AtomicBool::new(false));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let (inside, held) = (entered.clone(), gate.clone());
    *at.fake.append_hook.lock().unwrap() = Some(Arc::new(move |_, _| {
        inside.store(true, Ordering::SeqCst);
        let (open, woken) = &*held;
        let mut open = open.lock().unwrap();
        while !*open {
            open = woken.wait(open).unwrap();
        }
        Ok(())
    }));
    at.setups.start(go("deploy@vps.test")).unwrap();
    at.settled(SetupPhase::Trust);
    std::thread::scope(|scope| {
        let trusting = scope.spawn(|| at.setups.act(SetupAction::Trust));
        wait_for(|| entered.load(Ordering::SeqCst));
        at.setups.act(SetupAction::Stop);
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        trusting.join().unwrap();
    });
    assert_eq!(at.setups.state().unwrap().phase, SetupPhase::Stopped);
    assert_eq!(at.fake.asked_of("probe").len(), 1);
}

#[test]
fn stops_on_keys_the_server_turns_down_and_try_again_picks_up_from_there() {
    let at = server(with(vec![(
        "probe",
        vec![
            said(255, "", "deploy@vps.test: Permission denied (publickey)."),
            ok(&looked(json!({}))),
        ],
    )]));
    at.setups.start(go("deploy@vps.test")).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("AuthFailed"));
    assert_eq!(failed.at, 0);
    assert!(
        failed
            .log
            .contains(&"deploy@vps.test: Permission denied (publickey).".to_owned())
    );
    at.setups.act(SetupAction::Resume);
    at.settled(SetupPhase::Done);
}

#[test]
fn makes_the_workspace_a_user_of_its_own_as_root_with_the_key_that_logged_in_and_reaches_it_as_althar_from_then_on()
 {
    let (old, login) = (blob("server host key"), blob("login key"));
    let stderr = [
        format!("debug1: Offering public key: me@old RSA {} agent", fingerprint(&old)),
        format!("debug1: Server accepts key: me@old RSA {} agent", fingerprint(&old)),
        // Another key accepted first, whose signing failed: the one that logged in came after it.
        "sign_and_send_pubkey: signing failed for RSA \"me@old\" from agent: agent refused operation".to_owned(),
        format!("debug1: Offering public key: me@laptop ED25519 {} agent", fingerprint(&login)),
        format!("debug1: Server accepts key: me@laptop ED25519 {} agent", fingerprint(&login)),
        "Authenticated to vps.test ([203.0.113.4]:22) using \"publickey\".".to_owned(),
    ]
    .join("\n");
    let at = server(with(vec![
        (
            "probe",
            vec![
                said(
                    0,
                    &looked(json!({ "root": true, "login": "root" })),
                    &stderr,
                ),
                ok(&looked(json!({}))),
            ],
        ),
        (
            "resolve",
            vec![ok("hostname vps.test\nidentityfile ~/.ssh/id_ed25519\n")],
        ),
        (
            "ssh-add",
            vec![ok(&format!(
                "ssh-rsa {old} other\nssh-ed25519 {login} me@laptop\n"
            ))],
        ),
        (
            "root-login",
            vec![ok(&[
                looked(json!({ "root": true })),
                event("setup", "started", json!({})),
                event(
                    "setup",
                    "done",
                    json!({ "login": "althar", "linger": true }),
                ),
            ]
            .join("\n"))],
        ),
    ]));
    at.setups.start(go("root@vps.test")).unwrap();
    let done = at.settled(SetupPhase::Done);
    assert!(done.made_user);
    assert_eq!(done.target, go("althar@vps.test"));
    assert_eq!(
        at.fake.asked_of("root-login")[0].args.last().unwrap(),
        &format!("sh -s -- 'root-login' 'ssh-ed25519 {login}'")
    );
    assert!(
        at.fake.asked_of("install")[0]
            .args
            .contains(&"althar@vps.test".to_owned())
    );
}

#[test]
fn gives_althar_only_the_key_that_logged_in_and_stops_where_it_cant_tell_which_that_was() {
    let login = blob("login key");
    let stderr = [
        format!(
            "debug1: Server accepts key: /home/me/.ssh/deploy ED25519 {} explicit",
            fingerprint(&login)
        ),
        "debug1: Authentication succeeded (publickey).".to_owned(),
    ]
    .join("\n");
    // Logged in with a key whose .pub isn't there, while the agent holds another.
    let at = server(with(vec![
        (
            "probe",
            vec![said(
                0,
                &looked(json!({ "root": true, "login": "root" })),
                &stderr,
            )],
        ),
        (
            "resolve",
            vec![ok("hostname vps.test\nidentityfile ~/.ssh/deploy\n")],
        ),
        (
            "ssh-add",
            vec![ok(&format!(
                "ssh-ed25519 {} other\n",
                blob("server host key")
            ))],
        ),
    ]));
    at.setups.start(go("root@vps.test")).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("NoPublicKey"));
    assert_eq!(failed.at, 1);
    assert!(!failed.made_user);
    assert!(at.fake.asked_of("root-login").is_empty());
}

#[test]
fn reads_the_key_a_login_finished_with_only_where_openssh_s_log_says_so_for_sure() {
    let (server_key, login) = (blob("server host key"), blob("login key"));
    let accepts = |one: &str| {
        format!(
            "debug1: Server accepts key: me ED25519 {} agent",
            fingerprint(one)
        )
    };
    let done = "Authenticated to vps.test ([203.0.113.4]:22) using \"publickey\".";
    let lines = |parts: &[&str]| parts.join("\n");
    assert_eq!(
        logged_in_with(&lines(&[&accepts(&server_key), &accepts(&login), done])),
        Some(fingerprint(&login))
    );
    assert_eq!(
        logged_in_with(&lines(&[
            &accepts(&login),
            "debug1: Authentication succeeded (publickey)."
        ])),
        Some(fingerprint(&login))
    );
    // Accepted, but never logged in with it.
    assert_eq!(logged_in_with(&accepts(&login)), None);
    // Its signing failed, and the login finished some other way.
    assert_eq!(
        logged_in_with(&lines(&[
            &accepts(&login),
            "sign_and_send_pubkey: signing failed for ED25519 \"me\" from agent",
            done
        ])),
        None
    );
    // Two keys needed: neither alone logs in.
    assert_eq!(
        logged_in_with(&lines(&[
            &accepts(&server_key),
            "Authenticated using \"publickey\" with partial success.",
            &accepts(&login),
            done
        ])),
        None
    );
    assert_eq!(
        logged_in_with(&lines(&[
            &accepts(&login),
            "Authenticated to vps.test ([203.0.113.4]:22) using \"keyboard-interactive\"."
        ])),
        None
    );
}

#[test]
fn finds_the_release_before_it_makes_a_root_logins_user_so_a_server_it_cant_finish_is_left_as_it_was()
 {
    let at = server(with(vec![(
        "probe",
        vec![ok(&looked(json!({ "root": true, "login": "root" })))],
    )]));
    *at.fake.release.lock().unwrap() = Err(ReleaseProblem::NoRelease);
    at.setups.start(go("root@vps.test")).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("NoRelease"));
    assert_eq!(failed.at, 2);
    assert!(!failed.made_user);
    assert_eq!(at.fake.operations(), ["probe"]);
}

/// A server that can't download, to be sent the release from here.
fn cannot_download() -> Answers {
    let failed = [
        looked(json!({})),
        event("get", "started", json!({ "bytes": 0, "totalBytes": 1 })),
        event("get", "failed", json!({ "code": "CannotDownload" })),
    ]
    .join("\n");
    with(vec![
        (
            "install",
            vec![
                failing(1, &failed),
                ok(&[
                    looked(json!({})),
                    event("get", "done", json!({})),
                    event("setup", "started", json!({ "detached": true })),
                ]
                .join("\n")),
            ],
        ),
        (
            "status",
            vec![
                failing(1, &not_found()),
                failing(1, &not_found()),
                ok(&host_status("done", &finished())),
            ],
        ),
        (
            "prepare-upload",
            vec![ok(&[
                looked(json!({})),
                event(
                    "get",
                    "started",
                    json!({ "uploadId": "Ab12Cd34", "uploadPath": "/home/deploy/up/archive.partial" }),
                ),
            ]
            .join("\n"))],
        ),
        ("sftp", vec![ok("")]),
    ])
}

#[test]
fn sends_althar_host_from_this_computer_where_the_server_cant_download_it() {
    let at = server(cannot_download());
    at.setups.start(go("deploy@vps.test")).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("CannotDownload"));
    assert_eq!(failed.at, 2);
    at.setups.act(SetupAction::Upload);
    let done = at.settled(SetupPhase::Done);
    assert!(done.upload);
    let sftp = &at.fake.asked_of("sftp")[0];
    for wanted in ["-b", "-", "-oStrictHostKeyChecking=yes", "deploy@vps.test"] {
        assert!(sftp.args.iter().any(|one| one == wanted), "{wanted}");
    }
    let last = at.fake.asked_of("install").pop().unwrap();
    assert!(
        last.args
            .last()
            .unwrap()
            .contains(&format!("'install' 'upload' '{}'", release().sha256))
    );
    // Fetched into a folder of its own, sent from there, and the folder gone after.
    assert_eq!(
        *at.fake.fetched.lock().unwrap(),
        [Path::new("/scratch/0").join("althar-host.tar.gz")]
    );
    assert_eq!(
        *at.fake.scratches.lock().unwrap(),
        [(Path::new("/scratch/0").to_path_buf(), true)]
    );
}

#[test]
fn takes_the_folder_away_when_sending_stops_partway() {
    let at = server(with(vec![
        ("status", vec![failing(1, &not_found())]),
        (
            "install",
            vec![failing(
                1,
                &[
                    looked(json!({})),
                    event("get", "started", json!({ "bytes": 0, "totalBytes": 1 })),
                    event("get", "failed", json!({ "code": "CannotDownload" })),
                ]
                .join("\n"),
            )],
        ),
        (
            "prepare-upload",
            vec![ok(&[
                looked(json!({})),
                event(
                    "get",
                    "started",
                    json!({ "uploadId": "Ab12Cd34", "uploadPath": "/home/deploy/up/archive.partial" }),
                ),
            ]
            .join("\n"))],
        ),
    ]));
    *at.fake.fetch.lock().unwrap() = Err("The release did not match its signed digest.".into());
    at.setups.start(go("deploy@vps.test")).unwrap();
    at.settled(SetupPhase::Failed);
    at.setups.act(SetupAction::Upload);
    wait_for(|| at.setups.state().unwrap().problem.as_deref() == Some("UploadFailed"));
    assert_eq!(
        *at.fake.scratches.lock().unwrap(),
        [(Path::new("/scratch/0").to_path_buf(), true)]
    );
}

fn transferring(bytes: u64) -> String {
    let total = release().bytes;
    [
        event("get", "started", json!({ "bytes": 0, "totalBytes": total })),
        event(
            "get",
            "progress",
            json!({ "bytes": bytes, "totalBytes": total }),
        ),
    ]
    .join("\n")
}

#[test]
fn follows_a_transfer_the_server_is_still_running_after_the_connection_drops_rather_than_starting_it_again()
 {
    let at = server(with(vec![
        (
            "install",
            vec![
                // Dropped partway through the download, which goes on there and holds the server's lock.
                said(
                    255,
                    &[looked(json!({})), transferring(10_000_000)].join("\n"),
                    "Connection to vps.test closed by remote host.",
                ),
                failing(
                    1,
                    &[
                        looked(json!({})),
                        event("get", "failed", json!({ "code": "LockHeld" })),
                    ]
                    .join("\n"),
                ),
            ],
        ),
        (
            "status",
            vec![
                failing(1, &not_found()),
                ok(&transferring(10_000_000)),
                ok(&transferring(30_000_000)),
                ok(&host_status("running", &finished()[..2])),
                ok(&host_status("done", &finished())),
            ],
        ),
    ]));
    at.setups.start(go("deploy@vps.test")).unwrap();
    at.settled(SetupPhase::Done);
    let told = at.told();
    assert!(
        told.iter()
            .flatten()
            .any(|one| one.progress.is_some_and(|p| p.bytes == 30_000_000))
    );
    assert!(
        !told
            .iter()
            .flatten()
            .any(|one| one.problem.as_deref() == Some("LockHeld"))
    );
    assert_eq!(at.fake.asked_of("install").len(), 2);
}

#[test]
fn stops_on_the_trouble_a_transfer_it_follows_ends_with_rather_than_starting_another() {
    let moving = [
        event(
            "get",
            "started",
            json!({ "bytes": 0, "totalBytes": release().bytes }),
        ),
        event(
            "get",
            "progress",
            json!({ "bytes": 10, "totalBytes": release().bytes }),
        ),
    ];
    let at = server(with(vec![
        (
            "install",
            vec![
                said(
                    255,
                    &[looked(json!({})), moving.join("\n")].join("\n"),
                    "Connection to vps.test closed by remote host.",
                ),
                failing(
                    1,
                    &[
                        looked(json!({})),
                        event("get", "failed", json!({ "code": "LockHeld" })),
                    ]
                    .join("\n"),
                ),
            ],
        ),
        (
            "status",
            vec![
                failing(1, &not_found()),
                ok(&moving.join("\n")),
                // The server couldn't fetch it after all: the way out is sending it from here.
                failing(
                    1,
                    &[
                        moving.join("\n"),
                        event("get", "failed", json!({ "code": "CannotDownload" })),
                    ]
                    .join("\n"),
                ),
            ],
        ),
    ]));
    at.setups.start(go("deploy@vps.test")).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("CannotDownload"));
    assert_eq!(failed.at, 2);
    assert_eq!(at.fake.asked_of("install").len(), 2);
}

#[test]
fn stops_where_a_finished_setup_doesnt_say_which_workspace_it_made() {
    let mut events = finished();
    events.pop();
    events.push(event("identity", "done", json!({ "homeId": HOME })));
    let at = server(with(vec![(
        "status",
        vec![failing(1, &not_found()), ok(&host_status("done", &events))],
    )]));
    at.setups.start(go("deploy@vps.test")).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("IdentityMismatch"));
    assert_eq!(failed.at, 5);
}

#[test]
fn reconnects_when_the_connection_drops_while_it_follows_the_setup_which_goes_on_there() {
    let at = server(with(vec![(
        "status",
        vec![
            failing(1, &not_found()),
            said(255, "", "Connection to vps.test closed by remote host."),
            ok(&host_status("running", &finished()[..2])),
            ok(&host_status("done", &finished())),
        ],
    )]));
    at.setups.start(go("deploy@vps.test")).unwrap();
    at.settled(SetupPhase::Done);
    assert!(
        at.told()
            .iter()
            .flatten()
            .any(|one| one.phase == SetupPhase::Reconnecting)
    );
}

#[test]
fn stops_where_a_server_cant_keep_a_workspace_with_nothing_to_try_again() {
    let at = server(vec![(
        "probe",
        vec![failing(
            1,
            &[
                event("reach", "done", json!({})),
                event("look", "started", json!({})),
                event("look", "failed", json!({ "code": "NoSystemd" })),
            ]
            .join("\n"),
        )],
    )]);
    at.setups.start(go("deploy@box.test")).unwrap();
    let failed = at.settled(SetupPhase::Failed);
    assert_eq!(failed.problem.as_deref(), Some("NoSystemd"));
    assert_eq!(failed.at, 1);
    at.setups.act(SetupAction::Resume);
    assert_eq!(at.setups.state().unwrap().phase, SetupPhase::Failed);
}

#[test]
fn opens_on_a_setup_althar_quit_partway_through_and_resumes_it_from_what_the_server_has() {
    // The server finishes once it's resumed there.
    let resumed = Arc::new(AtomicBool::new(false));
    let (asked, answered) = (resumed.clone(), resumed.clone());
    let fake = Fake::new(
        with(vec![
            (
                "status",
                vec![call(move |_, _| {
                    ran(
                        0,
                        &if asked.load(Ordering::SeqCst) {
                            host_status("done", &finished())
                        } else {
                            host_status("interrupted", &finished()[..2])
                        },
                        "",
                    )
                })],
            ),
            (
                "resume",
                vec![call(move |_, _| {
                    answered.store(true, Ordering::SeqCst);
                    ran(0, "", "")
                })],
            ),
        ]),
        false,
    );
    fake.files.lock().unwrap().insert(
        SAVED.into(),
        json!({ "target": { "target": "deploy@vps.test" }, "at": 3, "madeUser": false, "upload": false }).to_string(),
    );
    let at = Harness::new(fake);
    let opened = at.setups.state().unwrap();
    assert_eq!(opened.phase, SetupPhase::Stopped);
    assert_eq!(opened.at, 3);
    at.setups.act(SetupAction::Resume);
    at.settled(SetupPhase::Done);
    assert!(resumed.load(Ordering::SeqCst));
    assert!(at.fake.asked_of("install").is_empty());
}

#[test]
fn stops_at_once_keeping_what_it_did_and_a_stopped_setup_resumes() {
    // The server takes its time to answer, until it's stopped.
    let slow = call(|_, options| {
        options.cancel.wait(Duration::from_secs(30));
        ran(255, "", "")
    });
    let at = server(with(vec![("probe", vec![slow, ok(&looked(json!({})))])]));
    at.setups.start(go("deploy@vps.test")).unwrap();
    // Asked first by the run that is stopped: its thread has the slow answer, not the run that resumes.
    wait_for(|| !at.fake.asked_of("probe").is_empty());
    at.setups.act(SetupAction::Stop);
    assert_eq!(
        at.told().last().unwrap().as_ref().unwrap().phase,
        SetupPhase::Stopped
    );
    at.setups.act(SetupAction::Resume);
    at.settled(SetupPhase::Done);
}

#[test]
fn sets_up_where_althar_host_always_goes_not_at_a_launcher_or_profile_given_for_connecting() {
    let at = server(goes_through());
    at.setups
        .start(SetupTarget::Ssh(SshTarget {
            target: "deploy@vps.test".into(),
            launcher: Some("/opt/other/launcher".into()),
            profile: Some("/srv/other".into()),
            port: Some(2222),
            ..SshTarget::default()
        }))
        .unwrap();
    assert_eq!(
        at.settled(SetupPhase::Done).target,
        go_on("deploy@vps.test", 2222)
    );
}

#[test]
fn refuses_a_target_that_isnt_an_ssh_host() {
    let at = server(Vec::new());
    assert!(at.setups.start(go("host; rm -rf ~")).is_err());
}
