//! A tree of processes Althar owns, with real processes (processTrees.test.ts, process.test.ts): its group on Unix,
//! its Job Object on Windows, stopped in stages, whatever came and went in it.

use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use althar_kit::machine::groups::{
    Reach as _, StopReport, StopSignal, Tree, TreeOptions, TreeSignal,
};
use althar_kit::machine::reader::runs;

use crate::support::until;

const LONG: Duration = Duration::from_secs(20);

/// Starts `script` in this system's shell as a tree, its output to read.
fn spawn(script: &str, options: &TreeOptions) -> (Child, Tree) {
    #[cfg(unix)]
    let mut command = {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    };
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Tree::spawn(&mut command, options).expect("a tree started")
}

/// The first line it prints.
fn first_line(child: &mut Child) -> String {
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("its output"))
        .read_line(&mut line)
        .expect("a line");
    line.trim().to_owned()
}

/// Waits for it on a thread of its own, as its owner would, so it is reaped as soon as it exits.
fn reaped(mut child: Child) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = child.wait();
    })
}

fn plain() -> TreeOptions {
    TreeOptions::default()
}

#[cfg(unix)]
#[tokio::test]
async fn says_a_group_still_runs_stops_it_and_finds_it_gone_with_a_second_stop_doing_nothing() {
    let (mut child, tree) = spawn("exec sleep 30", &plain());
    assert!(tree.alive());
    tree.signal(TreeSignal::Term);
    child.wait().expect("its end");
    assert!(!tree.alive());
    // The group has already gone: stopping it again is fine.
    tree.signal(TreeSignal::Term);
    assert_eq!(
        tree.stop(Duration::from_millis(50)).await,
        StopReport {
            signal: StopSignal::None,
            survivors: false
        }
    );
}

#[cfg(unix)]
#[tokio::test]
async fn stops_what_it_left_running_after_it_exited() {
    let (mut child, tree) = spawn("sleep 30 & echo $!", &plain());
    let orphan: u32 = first_line(&mut child).parse().expect("a pid");
    child.wait().expect("its end");
    assert!(runs(orphan));
    assert!(tree.alive());
    assert_eq!(
        tree.stop(Duration::from_secs(2)).await,
        StopReport {
            signal: StopSignal::Term,
            survivors: false
        }
    );
    assert!(!runs(orphan));
}

#[cfg(unix)]
#[tokio::test]
async fn kills_a_group_that_ignores_term_once_its_grace_period_ends() {
    // Ignored, TERM is ignored by all it starts too.
    let (mut child, tree) = spawn(
        r#"trap "" TERM; echo ready; while :; do sleep 1; done"#,
        &plain(),
    );
    assert_eq!(first_line(&mut child), "ready");
    let pid = child.id();
    let waiting = reaped(child);
    assert_eq!(
        tree.stop(Duration::from_millis(200)).await,
        StopReport {
            signal: StopSignal::Kill,
            survivors: false
        }
    );
    waiting.join().expect("reaped");
    assert!(!runs(pid));
}

#[cfg(unix)]
#[tokio::test]
async fn has_nothing_to_stop_when_the_group_has_already_gone() {
    let (mut child, tree) = spawn("exit 0", &plain());
    child.wait().expect("its end");
    assert_eq!(
        tree.stop(Duration::from_millis(50)).await,
        StopReport {
            signal: StopSignal::None,
            survivors: false
        }
    );
}

/// A leader that has exited, which its owner hasn't waited for yet, doesn't run: a stop finds nothing to wait out.
#[cfg(unix)]
#[tokio::test]
async fn takes_a_leader_not_yet_reaped_for_gone() {
    let (mut child, tree) = spawn("exit 0", &plain());
    assert!(until(LONG, || !tree.alive()).await);
    assert_eq!(
        tree.stop(Duration::from_millis(50)).await,
        StopReport {
            signal: StopSignal::None,
            survivors: false
        }
    );
    child.wait().expect("its end");
}

#[cfg(unix)]
#[tokio::test]
async fn lowers_background_work_and_what_it_starts() {
    let (mut child, tree) = spawn(
        "sleep 30 & echo $!; wait",
        &TreeOptions {
            background: true,
            ..plain()
        },
    );
    let started: u32 = first_line(&mut child).parse().expect("a pid");
    let niceness = |pid: u32| {
        let out = Command::new("ps")
            .args(["-o", "nice=", "-p", &pid.to_string()])
            .output()
            .expect("ps ran");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    // What isn't lowered runs as this test does, which on a hosted Mac isn't 0.
    let own = niceness(std::process::id());
    assert_eq!(niceness(child.id()), "10");
    assert_eq!(niceness(started), "10");
    let (unlowered, plain_tree) = spawn("exec sleep 30", &plain());
    assert_eq!(niceness(unlowered.id()), own);
    let waiting = [reaped(child), reaped(unlowered)];
    tree.stop(Duration::from_secs(2)).await;
    plain_tree.stop(Duration::from_secs(2)).await;
    for one in waiting {
        one.join().expect("reaped");
    }
}

#[tokio::test]
async fn says_when_it_started_as_the_reader_does() {
    #[cfg(unix)]
    let script = "echo started; exec sleep 30";
    #[cfg(windows)]
    let script = "[Console]::Out.WriteLine('started'); Start-Sleep 30";
    let (mut child, tree) = spawn(script, &plain());
    assert_eq!(first_line(&mut child), "started");
    let started = tree.started_at().expect("a start");
    assert_eq!(
        Some(started),
        althar_kit::machine::reader::started_at(tree.pid())
    );
    let waiting = reaped(child);
    tree.signal(TreeSignal::Kill);
    waiting.join().expect("reaped");
    assert!(until(LONG, || !tree.alive()).await);
    assert_eq!(tree.started_at(), None);
}

#[tokio::test]
async fn stops_a_tree_an_earlier_launch_recorded() {
    #[cfg(unix)]
    let script = "echo started; exec sleep 30";
    #[cfg(windows)]
    let script = "[Console]::Out.WriteLine('started'); Start-Sleep 30";
    let (mut child, _owned) = spawn(script, &plain());
    assert_eq!(first_line(&mut child), "started");
    let recorded = Tree::recorded(child.id());
    assert!(recorded.alive());
    let waiting = reaped(child);
    let report = recorded.stop(Duration::from_secs(2)).await;
    let asked = if cfg!(unix) {
        StopSignal::Term
    } else {
        StopSignal::Kill
    };
    assert_eq!(
        report,
        StopReport {
            signal: asked,
            survivors: false
        }
    );
    waiting.join().expect("reaped");
}

/// What a PowerShell prints of a process it starts and leaves running: its pid.
#[cfg(windows)]
const SERVER: &str = "$s = Start-Process -PassThru -WindowStyle Hidden powershell.exe \
                      -ArgumentList '-NoProfile','-Command','Start-Sleep 60'; [Console]::Out.WriteLine($s.Id)";

#[cfg(windows)]
#[tokio::test]
async fn is_gone_with_all_it_started_once_stopped_though_it_cannot_be_asked() {
    let (mut child, tree) = spawn(&format!("{SERVER}; Start-Sleep 60"), &plain());
    let server: u32 = first_line(&mut child).parse().expect("a pid");
    assert!(runs(server));
    assert!(tree.started_at().is_some());
    let waiting = reaped(child);
    assert_eq!(
        tree.stop(Duration::from_millis(200)).await,
        StopReport {
            signal: StopSignal::Kill,
            survivors: false
        }
    );
    waiting.join().expect("reaped");
    assert!(until(LONG, || !runs(server)).await);
}

#[cfg(windows)]
#[tokio::test]
async fn outlives_its_root_until_it_is_stopped_or_let_go() {
    let (mut child, tree) = spawn(SERVER, &plain());
    let server: u32 = first_line(&mut child).parse().expect("a pid");
    child.wait().expect("its end");
    assert!(runs(server));
    assert!(tree.alive());
    // Let go, its job closes, and everything in it goes.
    drop(tree);
    assert!(until(LONG, || !runs(server)).await);
}

#[cfg(windows)]
#[tokio::test]
async fn shares_a_hidden_console_with_the_console_programs_it_starts() {
    // PowerShell saying whether it has a console window, and whether that window shows: `<handle> <visible>`, for
    // itself and for a PowerShell it starts as a provider starts a tool, not asking to be hidden.
    let script = r#"$check = { Add-Type -Name W -Namespace A -MemberDefinition '[DllImport("kernel32.dll")] public static extern System.IntPtr GetConsoleWindow(); [DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr w);'; $w = [A.W]::GetConsoleWindow(); "$w $([A.W]::IsWindowVisible($w))" }; $own = & $check; $tool = & powershell.exe -NoProfile -NonInteractive -Command $check; [Console]::Out.WriteLine("$own|$tool")"#;
    let (mut child, tree) = spawn(script, &plain());
    let line = first_line(&mut child);
    let (own, tool) = line.split_once('|').expect("both said");
    let own: Vec<&str> = own.split(' ').collect();
    assert_ne!(own[0], "0", "{line}");
    assert_eq!(own[1], "False", "{line}");
    assert_eq!(tool.trim(), format!("{} False", own[0]), "{line}");
    child.wait().expect("its end");
    drop(tree);
}

#[cfg(windows)]
#[tokio::test]
async fn lowers_background_work_below_the_persons() {
    let script = "[Console]::Out.WriteLine((Get-Process -Id $PID).PriorityClass)";
    let (mut lowered, _tree) = spawn(
        script,
        &TreeOptions {
            background: true,
            owner: Some("althar-kit-test".to_owned()),
            ..plain()
        },
    );
    assert_eq!(first_line(&mut lowered), "BelowNormal");
    // What isn't lowered runs as this test does, which a hosted machine may itself run below normal.
    let own = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "(Get-Process -Id {}).PriorityClass",
            std::process::id()
        ))
        .output()
        .expect("its own class");
    let own = String::from_utf8_lossy(&own.stdout).trim().to_owned();
    assert!(!own.is_empty());
    let (mut plain_child, _plain) = spawn(script, &plain());
    assert_eq!(first_line(&mut plain_child), own);
    lowered.wait().expect("its end");
    plain_child.wait().expect("its end");
}
