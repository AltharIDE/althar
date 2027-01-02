//! Stopping a process Althar doesn't run itself stops its whole group (stopping.test.ts): a process asked to stop that
//! starts another as it goes, in its group, and ends, leaves that one to be killed with the group, not running on.

use std::time::Duration;

use althar_kit::machine::reader::runs;
use althar_kit::machine::stopping::{Seen, stop_processes};

use crate::support::until;

#[cfg(unix)]
#[tokio::test]
async fn kills_the_group_it_led_though_it_ended_as_it_was_asked_to_stop_and_left_another_in_it() {
    use std::os::unix::process::CommandExt as _;

    use crate::support::{at, folder};

    let folder = folder();
    let (ready, replacement) = (at(folder.path(), "ready"), at(folder.path(), "replacement"));
    // Asked to stop, it starts one that won't stop when asked, in its own group, says which, and ends.
    let leader = r#"
        trap 'sh -c "trap \"\" TERM; exec sleep 30" & echo $! > "$2.part"; mv "$2.part" "$2"; sleep 0.1; exit 0' TERM
        : > "$1"
        while :; do sleep 0.05; done
    "#;
    let mut child = std::process::Command::new("sh")
        .args(["-c", leader, "sh"])
        .arg(&ready)
        .arg(&replacement)
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .expect("the leader started");
    let pid = child.id();
    // Its parent reaps it as soon as it ends, as the agent that started it would.
    let waiting = std::thread::spawn(move || {
        let _ = child.wait();
    });
    // Wait until it listens for being asked to stop.
    assert!(until(Duration::from_secs(20), || ready.exists()).await);
    let outlived = stop_processes(&[Seen::now(pid)], Duration::from_secs(1)).await;
    assert_eq!(outlived, Vec::<u32>::new());
    waiting.join().expect("reaped");
    let started: u32 = std::fs::read_to_string(&replacement)
        .expect("its pid")
        .trim()
        .parse()
        .expect("a pid");
    assert!(started > 0);
    assert!(!runs(pid));
    assert!(until(Duration::from_secs(20), || !runs(started)).await);
}

/// Its pid given to a later process, one that went by itself is left alone.
#[tokio::test]
async fn leaves_a_later_process_given_its_pid_alone() {
    let mut child = if cfg!(windows) {
        let args = [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep 60",
        ];
        (std::process::Command::new("powershell.exe").args(args)).spawn()
    } else {
        std::process::Command::new("sleep").arg("60").spawn()
    }
    .expect("started");
    let pid = child.id();
    let now = Seen::now(pid);
    let earlier = Seen {
        started: now.started.map(|started| started - 1),
        ..now
    };
    assert!(now.started.is_some());
    let outlived = stop_processes(&[earlier], Duration::ZERO).await;
    assert_eq!(outlived, Vec::<u32>::new());
    assert!(runs(pid), "it was signalled");
    child.kill().expect("it stopped");
    child.wait().expect("its end");
}

/// On Windows, which can't ask, each is killed.
#[cfg(windows)]
#[tokio::test]
async fn kills_each_on_windows() {
    let mut child = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep 60",
        ])
        .spawn()
        .expect("started");
    let pid = child.id();
    assert!(until(Duration::from_secs(20), || runs(pid)).await);
    let outlived = stop_processes(&[Seen::now(pid)], Duration::from_millis(200)).await;
    assert_eq!(outlived, Vec::<u32>::new());
    child.wait().expect("its end");
}
