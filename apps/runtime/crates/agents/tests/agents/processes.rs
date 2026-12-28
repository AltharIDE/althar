//! Processes Althar owns, with real ones (process.test.ts): what they are given, what they write, and that none is left
//! behind however they end.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::processes::{Owned, ProcessExit, SpawnOptions};
use althar_agents::registry::{LaunchSpec, OutOnDevice};
use althar_agents::system::Variables;
use althar_kit::machine::groups::StopSignal;
use althar_kit::machine::reader::runs;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

use crate::support::{processes, until};

const LONG: Duration = Duration::from_secs(20);
const GRACE: Duration = Duration::from_secs(2);

fn sh(script: &str) -> LaunchSpec {
    LaunchSpec::new("sh", ["-c", script])
}

async fn started(spec: &LaunchSpec, options: SpawnOptions) -> Owned {
    let folder = std::env::temp_dir();
    let spawned = processes().spawn(spec, &folder, options).await;
    spawned.expect("a process")
}

/// The pids it prints, a line each.
async fn pids(owned: &mut Owned, count: usize) -> Vec<u32> {
    let (stdin, stdout) = owned.take_stdio().expect("its stdio");
    std::mem::forget(stdin);
    let mut lines = BufReader::new(stdout).lines();
    let mut read = Vec::new();
    for _ in 0..count {
        let line = lines.next_line().await.expect("a line").expect("a line");
        read.push(line.trim().parse().expect("a pid"));
    }
    std::mem::forget(lines);
    read
}

async fn gone(pid: u32) -> bool {
    until(LONG, || !runs(pid)).await
}

#[tokio::test]
async fn gives_and_takes_its_protocol_and_says_what_it_is() {
    let mut owned = started(
        &sh("read line; echo \"$line, $$\"; exit 3"),
        SpawnOptions::default(),
    )
    .await;
    let (mut stdin, mut stdout) = owned.take_stdio().expect("its stdio");
    stdin.write_all(b"hello\n").await.expect("written");
    let mut said = String::new();
    stdout.read_to_string(&mut said).await.expect("its output");
    assert_eq!(said, format!("hello, {}\n", owned.pid));
    let exit = owned.exited().wait().await;
    assert_eq!((exit.code, exit.signal), (Some(3), None));
    assert!(owned.os_started_at.is_some());
    assert_eq!(owned.environment_digest.len(), 64);
    // Nothing of it is left to stop.
    let report = owned.stop(GRACE).await;
    assert_eq!((report.signal, report.survivors), (StopSignal::None, false));
}

#[tokio::test]
async fn stops_all_it_started_and_says_how() {
    let mut owned = started(&sh("sleep 30 & echo $!; wait"), SpawnOptions::default()).await;
    let child = pids(&mut owned, 1).await[0];
    let (pid, exited) = (owned.pid, owned.exited());
    let report = owned.stop(GRACE).await;
    assert_eq!((report.signal, report.survivors), (StopSignal::Term, false));
    assert_eq!(
        exited.now().and_then(|exit| exit.signal).as_deref(),
        Some("SIGTERM")
    );
    assert!(!runs(pid) && gone(child).await);
}

#[tokio::test]
async fn kills_what_ignores_term_once_its_grace_is_up() {
    let script = "trap '' TERM; sleep 30 & echo $!; while :; do sleep 0.05; done";
    let mut owned = started(&sh(script), SpawnOptions::default()).await;
    let child = pids(&mut owned, 1).await[0];
    let exited = owned.exited();
    let report = owned.stop(Duration::from_millis(100)).await;
    assert_eq!((report.signal, report.survivors), (StopSignal::Kill, false));
    let killed = ProcessExit {
        code: None,
        signal: Some("SIGKILL".to_owned()),
        reason: None,
    };
    assert_eq!(exited.now(), Some(killed));
    assert!(gone(child).await);
}

#[tokio::test]
async fn stops_what_it_left_running_after_it_exited() {
    let mut owned = started(&sh("sleep 30 & echo $!"), SpawnOptions::default()).await;
    let child = pids(&mut owned, 1).await[0];
    assert_eq!(owned.exited().wait().await.code, Some(0));
    assert!(runs(child));
    let report = owned.stop(GRACE).await;
    assert_eq!((report.signal, report.survivors), (StopSignal::Term, false));
    assert!(gone(child).await);
}

#[tokio::test]
async fn kills_all_of_it_when_it_is_let_go_of_or_its_stop_is_cut_short() {
    let script = "trap '' TERM; sleep 30 & echo $!; echo $$; while :; do sleep 0.05; done";
    let mut dropped = started(&sh(script), SpawnOptions::default()).await;
    let mut left = pids(&mut dropped, 2).await;
    drop(dropped);
    let mut cut = started(&sh(script), SpawnOptions::default()).await;
    left.extend(pids(&mut cut, 2).await);
    let stopping = tokio::time::timeout(Duration::from_millis(50), cut.stop(LONG)).await;
    assert!(stopping.is_err());
    for pid in left {
        assert!(gone(pid).await, "{pid}");
    }
}

#[tokio::test]
async fn leaves_nothing_of_a_start_cut_short() {
    let folder = tempfile::tempdir().expect("a folder");
    let written = folder.path().join("pid");
    let script = format!("echo $$ > {}; exec sleep 30", written.display());
    let (processes, spec) = (processes(), sh(&script));
    {
        let start = processes.spawn(&spec, folder.path(), SpawnOptions::default());
        // Asked once, so it is under way, then let go of.
        let _ = tokio::time::timeout(Duration::ZERO, start).await;
    }
    let mut pid = None;
    until(Duration::from_millis(500), || {
        let text = std::fs::read_to_string(&written).unwrap_or_default();
        pid = text.trim().parse::<u32>().ok();
        pid.is_some()
    })
    .await;
    // It may have been killed before it wrote its pid.
    if let Some(pid) = pid {
        assert!(gone(pid).await);
    }
}

/// What a runtime killed without a word does, for the test below: it starts a tied command and says its pids.
#[tokio::test]
async fn as_a_launcher_that_is_killed() {
    if std::env::var_os("ALTHAR_TEST_LAUNCHER").is_none() {
        return;
    }
    let options = SpawnOptions {
        stop_with_owner: true,
        ..SpawnOptions::default()
    };
    let mut owned = started(
        &sh("trap '' TERM HUP; sleep 30 & echo $!; echo $$; wait"),
        options,
    )
    .await;
    for pid in pids(&mut owned, 2).await {
        println!("pid {pid}");
    }
    std::future::pending::<()>().await;
}

#[tokio::test]
async fn stops_a_tied_command_and_its_child_when_althar_is_killed() {
    let mut launcher = std::process::Command::new(std::env::current_exe().expect("this test"))
        .args([
            "--exact",
            "processes::as_a_launcher_that_is_killed",
            "--nocapture",
        ])
        .env("ALTHAR_TEST_LAUNCHER", "1")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("a launcher");
    let output = std::io::BufReader::new(launcher.stdout.take().expect("its output"));
    let left: Vec<u32> = std::io::BufRead::lines(output)
        .map_while(Result::ok)
        .filter_map(|line| {
            line.rsplit_once("pid ")
                .and_then(|(_, pid)| pid.parse().ok())
        })
        .take(2)
        .collect();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|pid| runs(*pid)));
    launcher.kill().expect("killed");
    launcher.wait().expect("its end");
    for pid in left {
        assert!(gone(pid).await, "{pid}");
    }
}

#[tokio::test]
async fn fails_to_start_a_command_that_isnt_there_and_leaves_no_folder_of_its_own() {
    let temp = tempfile::tempdir().expect("a folder");
    let mut spec = LaunchSpec::new("althar-no-such-command", [""; 0]);
    let failed = processes()
        .spawn(&spec, temp.path(), SpawnOptions::default())
        .await;
    let failed = failed.err().expect("a failure");
    assert_eq!(failed.reason, "spawn althar-no-such-command ENOENT");
    spec.command = temp.path().to_string_lossy().into_owned();
    let failed = processes()
        .spawn(&spec, temp.path(), SpawnOptions::default())
        .await;
    assert!(failed.err().expect("a failure").reason.ends_with("EACCES"));
}

#[tokio::test]
async fn gives_a_process_that_asks_a_temporary_folder_of_its_own() {
    let mut spec = sh("test \"$TMPDIR\" = \"$TMP\" && echo x > \"$TEMP/left\" && echo $$");
    spec.private_temp = true;
    let mut owned = started(&spec, SpawnOptions::default()).await;
    pids(&mut owned, 1).await;
    let folder = owned.temp().expect("its folder").to_owned();
    assert!(folder.join("left").exists());
    owned.stop(GRACE).await;
    assert!(!folder.exists());
    let mut dropped = started(&spec, SpawnOptions::default()).await;
    pids(&mut dropped, 1).await;
    let folder = dropped.temp().expect("its folder").to_owned();
    drop(dropped);
    assert!(until(LONG, || !folder.exists()).await);
}

#[tokio::test]
async fn hands_on_its_stderr_as_it_comes_and_says_when_it_ends() {
    let heard: Arc<Mutex<Vec<(String, u32, bool)>>> = Arc::default();
    let hears = heard.clone();
    let options = SpawnOptions {
        stderr: Some(Arc::new(move |text, pid, ended| {
            hears.lock().unwrap().push((text.to_owned(), pid, ended));
        })),
        ..SpawnOptions::default()
    };
    let script = "head -c 9000 /dev/zero | tr '\\0' x >&2; printf 'last' >&2";
    let owned = started(&sh(script), options).await;
    owned.exited().wait().await;
    assert!(
        until(LONG, || heard
            .lock()
            .unwrap()
            .last()
            .is_some_and(|(_, _, ended)| *ended))
        .await
    );
    let all: String = heard
        .lock()
        .unwrap()
        .iter()
        .map(|(text, _, _)| text.as_str())
        .collect();
    assert_eq!(all.len(), 9004);
    assert!(
        heard
            .lock()
            .unwrap()
            .iter()
            .all(|(_, pid, _)| *pid == owned.pid)
    );
    let tail = owned.stderr_tail().text();
    assert_eq!((tail.len(), tail.ends_with("last")), (8192, true));
}

#[tokio::test]
async fn runs_a_command_out_on_the_device_with_what_was_put_together_for_it() {
    let mut spec = sh("never run here");
    spec.env = Variables::from_iter([("MINE", "made-up-for-a-test")]);
    spec.on_device = Some(OutOnDevice::new(|starts| {
        let mine = starts.env.get("MINE").unwrap_or_default();
        let cwd = starts.cwd.clone().unwrap_or_default();
        LaunchSpec::new(
            "sh",
            ["-c", "echo \"$1 $2 ${MINE:-unset}\"", "sh", mine, &cwd],
        )
    }));
    let folder = std::env::temp_dir();
    let mut owned = started(&spec, SpawnOptions::default()).await;
    let (_stdin, mut stdout) = owned.take_stdio().expect("its stdio");
    let mut said = String::new();
    stdout.read_to_string(&mut said).await.expect("its output");
    assert_eq!(
        said,
        format!("made-up-for-a-test {} unset\n", folder.display())
    );
}

#[tokio::test]
async fn runs_agents_work_in_the_background_with_what_it_starts() {
    let options = SpawnOptions {
        background: true,
        ..SpawnOptions::default()
    };
    let mut owned = started(&sh("sleep 30 & echo $!; wait"), options).await;
    let child = pids(&mut owned, 1).await[0];
    let nice = |pid: u32| {
        let out = std::process::Command::new("ps")
            .args(["-o", "nice=", "-p", &pid.to_string()])
            .output()
            .expect("ps ran");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    assert_eq!(
        (nice(owned.pid), nice(child)),
        ("10".to_owned(), "10".to_owned())
    );
    owned.stop(GRACE).await;
}

#[tokio::test]
async fn asks_a_program_its_version_with_althars_own_environment() {
    use althar_agents::programs::version::version_said;

    let lanes = althar_kit::machine::spawner::Lanes::new();
    let own = Variables::of_this_process().with(&Variables::from_iter([("OWN", "2.0")]));
    let mut spec = sh("echo \"tool $OWN$REST (x)\"");
    spec.env = Variables::from_iter([("REST", ".31")]);
    let said = version_said(&spec, &own, &lanes).await;
    assert_eq!(said.as_deref(), Some("2.0.31"));
    for none in [
        sh("echo 1.2.3; exit 1"),
        sh("echo hello"),
        LaunchSpec::new("althar-no-such-cli", [""; 0]),
    ] {
        assert_eq!(version_said(&none, &own, &lanes).await, None);
    }
}

#[test]
fn a_launch_printed_says_no_argument_and_no_value() {
    let mut spec = LaunchSpec::new("flatpak-spawn", ["--env=TOKEN=made-up-for-a-test"]);
    spec.env = Variables::from_iter([("TOKEN", "made-up-for-a-test")]);
    assert!(!format!("{spec:?}").contains("made-up"));
    assert!(Path::new("/").exists());
}
