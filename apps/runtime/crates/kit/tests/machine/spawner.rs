//! The runtime's own commands start on threads of their own (kit/machine/spawner.ts; spawner.test.ts,
//! spawnerPipes.test.ts), so a thread that answers the window never waits for one to start: each comes back with its
//! output, exit code and error, a few at a time, the person's first.

use std::path::PathBuf;
use std::time::Duration;

use althar_kit::machine::reader::runs;
use althar_kit::machine::spawner::{Command, Ended, Lanes, Spawner, at_once};

#[cfg(windows)]
use crate::support::powershell;
#[cfg(unix)]
use crate::support::sh;
use crate::support::{at, folder, forever, held, marking, open, printing, until};

const LONG: Duration = Duration::from_secs(20);

#[tokio::test]
async fn comes_back_with_what_it_printed_what_it_read_and_how_it_ended() {
    #[cfg(unix)]
    let command = sh("cat; printf said >&2; exit 3", &[]);
    #[cfg(windows)]
    let command = powershell(
        "[Console]::Out.Write([Console]::In.ReadToEnd()); [Console]::Error.Write('said'); exit 3",
        &[],
    );
    let ended = Lanes::new()
        .start(Command {
            input: Some(b"read".to_vec()),
            ..command
        })
        .ended()
        .await;
    assert_eq!(
        ended,
        Ended {
            code: Some(3),
            signal: None,
            error: None,
            stdout: "read".to_owned(),
            stderr: "said".to_owned(),
            over: false
        }
    );
}

#[tokio::test]
async fn says_what_stopped_a_command_that_is_not_there() {
    let ended = Lanes::new()
        .start(Command::new("no-such-command-althar").with_env_of_this_process())
        .ended()
        .await;
    let error = ended.error.expect("an error");
    assert_eq!(error.code.as_deref(), Some("ENOENT"));
    assert_eq!(error.message, "spawn no-such-command-althar ENOENT");
    assert_eq!(ended.code, None);
}

#[tokio::test]
async fn is_stopped_once_it_prints_more_than_it_may_and_says_so() {
    #[cfg(unix)]
    let flood = sh("exec yes 0123456789abcdef", &[]);
    #[cfg(windows)]
    let flood = powershell(
        "$line = '0123456789abcdef' * 4096; while ($true) { [Console]::Out.Write($line) }",
        &[],
    );
    let ended = Lanes::new()
        .start(Command {
            max: 200_000,
            ..flood
        })
        .ended()
        .await;
    assert!(ended.over);
    assert!(ended.stdout.len() <= 200_000);
    assert_eq!(ended.signal.as_deref(), Some("SIGTERM"));
}

#[tokio::test]
async fn is_stopped_when_asked() {
    let lanes = Lanes::new();
    // Stopped at once, and stopped once it runs.
    let first = lanes.start(forever());
    first.stop();
    assert_eq!(first.ended().await.signal.as_deref(), Some("SIGTERM"));
    let running = lanes.start(forever());
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop();
    assert_eq!(running.ended().await.signal.as_deref(), Some("SIGTERM"));
}

#[tokio::test]
async fn is_stopped_as_whoever_waits_for_it_goes_unless_it_is_left_to_run() {
    let folder = folder();
    let lanes = Lanes::with_room(1);
    // It keeps its lane until it is stopped, so the next runs only once it was.
    let waiting = lanes.start(forever()).ended();
    assert!(
        tokio::time::timeout(Duration::from_millis(300), waiting)
            .await
            .is_err()
    );
    assert_eq!(lanes.start(printing("next")).ended().await.stdout, "next");
    let (gate, mark) = (at(folder.path(), "gate"), at(folder.path(), "mark"));
    drop(lanes.start(held(&gate)).left());
    let next = lanes.start(marking(&mark));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!mark.exists());
    open(&[gate]);
    next.ended().await;
    assert!(mark.exists());
}

#[tokio::test]
async fn counts_its_time_from_when_it_runs_and_is_stopped_past_it() {
    let folder = folder();
    let gate = at(folder.path(), "gate");
    let lanes = Lanes::with_room(1);
    let before = lanes.start(held(&gate));
    let short = || tokio::time::sleep(Duration::from_secs(5));
    let mut asked = false;
    let queued = lanes.start(printing("said")).ended_within(|| {
        asked = true;
        short()
    });
    let mut queued = Box::pin(queued);
    tokio::select! {
        _ = &mut queued => panic!("it ran"),
        () = tokio::time::sleep(Duration::from_millis(300)) => {}
    }
    open(&[gate]);
    before.ended().await;
    assert_eq!(queued.await.expect("its end").stdout, "said");
    assert!(asked);
    let time = || tokio::time::sleep(Duration::from_millis(300));
    assert!(lanes.start(forever()).ended_within(time).await.is_none());
    assert_eq!(lanes.start(printing("next")).ended().await.stdout, "next");
}

/// Stopped, a command in a group of its own is stopped with all it started.
#[cfg(unix)]
#[tokio::test]
async fn is_stopped_with_the_group_it_started() {
    let folder = folder();
    let mark = at(folder.path(), "started");
    let started = Lanes::new().start(sh(
        r#"sleep 30 & echo $! > "$1.part"; mv "$1.part" "$1"; wait"#,
        &[&mark],
    ));
    assert!(until(LONG, || mark.exists()).await);
    let child: u32 = std::fs::read_to_string(&mark)
        .expect("its pid")
        .trim()
        .parse()
        .expect("a pid");
    assert!(runs(child));
    started.stop();
    assert_eq!(started.ended().await.signal.as_deref(), Some("SIGTERM"));
    assert!(until(LONG, || !runs(child)).await);
}

/// Stopped, a command in a job of its own is stopped with all it started.
#[cfg(windows)]
#[tokio::test]
async fn is_stopped_with_the_job_it_started() {
    let folder = folder();
    let mark = at(folder.path(), "started");
    let script = "$s = Start-Process -PassThru -WindowStyle Hidden powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep 60'; \
                  Set-Content -Encoding Ascii -Path ($env:MARK + '.part') -Value $s.Id; Move-Item ($env:MARK + '.part') $env:MARK; \
                  Start-Sleep 60";
    let started = Lanes::new().start(Command {
        detached: true,
        ..powershell(script, &[("MARK", &mark)])
    });
    assert!(until(LONG, || mark.exists()).await);
    let child: u32 = std::fs::read_to_string(&mark)
        .expect("its pid")
        .trim()
        .parse()
        .expect("a pid");
    assert!(runs(child));
    started.stop();
    assert_eq!(started.ended().await.signal.as_deref(), Some("SIGTERM"));
    assert!(until(LONG, || !runs(child)).await);
}

#[tokio::test]
async fn runs_a_few_at_a_time_and_the_persons_never_waits_behind_the_backgrounds() {
    let lanes = Lanes::new();
    let folder = folder();
    // Every place of the background's taken by one that holds it until its gate opens; then one more of the
    // background's.
    let gates: Vec<PathBuf> = (0..at_once())
        .map(|index| at(folder.path(), &format!("gate-{index}")))
        .collect();
    let holding: Vec<_> = gates.iter().map(|gate| lanes.start(held(gate))).collect();
    let mark = at(folder.path(), "background-started");
    let background = lanes.start(marking(&mark));
    // The person's starts at once, in places of its own, while the background's waits for one of its own to come free.
    let person = lanes.start(Command {
        first: true,
        ..printing("first")
    });
    assert_eq!(person.ended().await.stdout, "first");
    assert!(!mark.exists());
    open(&gates[..1]);
    assert_eq!(background.ended().await.code, Some(0));
    assert!(mark.exists());
    open(&gates);
    for one in holding {
        assert_eq!(one.ended().await.code, Some(0));
    }
}

#[tokio::test]
async fn starts_a_read_at_once_while_fetches_and_pushes_fill_the_networks_places() {
    let lanes = Lanes::new();
    let folder = folder();
    let gate = at(folder.path(), "network-answers");
    // As many slow network commands as the network's lane takes, of the person's and of the background's, and more
    // waiting.
    let network: Vec<_> = (0..at_once() * 2 + 2)
        .map(|index| {
            lanes.start(Command {
                network: true,
                first: index % 2 == 0,
                ..held(&gate)
            })
        })
        .collect();
    let person = lanes.start(Command {
        first: true,
        ..printing("read")
    });
    let background = lanes.start(printing("also"));
    // Both reads come back while every network command still waits on its remote.
    assert_eq!(person.ended().await.stdout, "read");
    assert_eq!(background.ended().await.stdout, "also");
    assert!(!gate.exists());
    open(&[gate]);
    for one in network {
        assert_eq!(one.ended().await.code, Some(0));
    }
}

#[tokio::test]
async fn starts_the_persons_fetch_while_the_backgrounds_fill_the_network() {
    let lanes = Lanes::new();
    let folder = folder();
    let gate = at(folder.path(), "network-answers");
    let background: Vec<_> = (0..at_once() + 1)
        .map(|_| {
            lanes.start(Command {
                network: true,
                ..held(&gate)
            })
        })
        .collect();
    let fetch = lanes.start(Command {
        network: true,
        first: true,
        ..printing("fetched")
    });
    assert_eq!(fetch.ended().await.stdout, "fetched");
    assert!(!gate.exists());
    open(&[gate]);
    for one in background {
        assert_eq!(one.ended().await.code, Some(0));
    }
}

#[tokio::test]
async fn never_starts_once_stopped_while_it_waits() {
    let lanes = Lanes::new();
    let folder = folder();
    let gates: Vec<PathBuf> = (0..at_once())
        .map(|index| at(folder.path(), &format!("gate-{index}")))
        .collect();
    let holding: Vec<_> = gates.iter().map(|gate| lanes.start(held(gate))).collect();
    let mark = at(folder.path(), "started");
    let waiting = lanes.start(marking(&mark));
    waiting.stop();
    let ended = waiting.ended().await;
    assert_eq!(
        (ended.signal.as_deref(), ended.stdout.as_str(), ended.code),
        (Some("SIGTERM"), "", None)
    );
    open(&gates);
    for one in holding {
        one.ended().await;
    }
    assert!(!mark.exists());
}

#[tokio::test]
async fn gives_back_bytes_as_base64_every_byte_as_it_was() {
    #[cfg(unix)]
    let bytes = sh(r"printf '\000\377\376\375'", &[]);
    #[cfg(windows)]
    let bytes = powershell(
        "$o = [Console]::OpenStandardOutput(); $o.Write([byte[]](0,255,254,253), 0, 4); $o.Flush()",
        &[],
    );
    let ended = Lanes::new()
        .start(Command {
            base64: true,
            ..bytes
        })
        .ended()
        .await;
    assert_eq!(ended.stdout, "AP/+/Q==");
}

/// Its environment is what it is given, and nothing of the runtime's besides; it runs where it is told.
#[cfg(unix)]
#[tokio::test]
async fn runs_where_it_is_told_with_only_the_environment_it_is_given() {
    let folder = folder();
    let mut command =
        Command::new("/bin/sh").args(["-c", r#"pwd -P; printf '%s %s' "$ONLY" "${HOME-unset}""#]);
    command.env = vec![("ONLY".into(), "x".into())];
    command.cwd = Some(folder.path().to_path_buf());
    let ended = Lanes::new().start(command).ended().await;
    let home = folder.path().canonicalize().expect("the folder");
    assert_eq!(ended.stdout, format!("{}\nx unset", home.display()));
}

#[cfg(windows)]
#[tokio::test]
async fn runs_where_it_is_told_with_only_the_environment_it_is_given() {
    let folder = folder();
    let mut command = Command::new("cmd.exe").args(["/d", "/s", "/c", "cd & echo %ONLY%-%PATH%"]);
    command.env = vec![("ONLY".into(), "x".into())];
    command.cwd = Some(folder.path().to_path_buf());
    let ended = Lanes::new().start(command).ended().await;
    let lines: Vec<&str> = ended.stdout.lines().map(str::trim).collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].eq_ignore_ascii_case(&folder.path().to_string_lossy()),
        "{lines:?}"
    );
    // cmd leaves a variable it doesn't have as it was written.
    assert_eq!(lines[1], "x-%PATH%");
}

/// Stopped after its root has exited, while what it started still holds its output, it ends at once with its root's
/// own exit code, and the lane is free for the next.
#[cfg(unix)]
#[tokio::test]
async fn releases_a_stopped_command_after_its_root_exits_though_a_descendant_holds_its_output() {
    let lanes = Lanes::with_room(1);
    let folder = folder();
    let (gate, mark) = (at(folder.path(), "open"), at(folder.path(), "pids"));
    let script = r#"(while [ ! -e "$1" ]; do sleep 0.02; done) & echo "$$ $!" > "$2.part"; mv "$2.part" "$2"; exit 0"#;
    let started = lanes.start(Command {
        detached: false,
        ..sh(script, &[&gate, &mark])
    });
    assert!(until(LONG, || mark.exists()).await);
    let pids: Vec<u32> = std::fs::read_to_string(&mark)
        .expect("its pids")
        .split_whitespace()
        .map(|pid| pid.parse().expect("a pid"))
        .collect();
    let (root, child) = (pids[0], pids[1]);
    assert!(until(LONG, || !runs(root)).await);
    assert!(runs(child));
    released(&lanes, started).await;
    open(&[gate]);
    assert!(until(LONG, || !runs(child)).await);
}

#[cfg(windows)]
#[tokio::test]
async fn releases_a_stopped_command_after_its_root_exits_though_a_descendant_holds_its_output() {
    let lanes = Lanes::with_room(1);
    let folder = folder();
    let (gate, mark) = (at(folder.path(), "open"), at(folder.path(), "pid"));
    // cmd starts a PowerShell that shares its output, says its pid, and waits for its gate; cmd exits at once.
    let held = "Set-Content -Encoding Ascii -Path ($env:MARK + '.part') -Value $PID; Move-Item ($env:MARK + '.part') $env:MARK; \
                while (-not (Test-Path -LiteralPath $env:GATE)) { Start-Sleep -Milliseconds 20 }";
    let mut command = Command::new("cmd.exe")
        .args([
            "/d",
            "/s",
            "/c",
            &format!("start /b powershell.exe -NoProfile -NonInteractive -Command {held} & exit 0"),
        ])
        .with_env_of_this_process();
    command.env.extend([
        ("GATE".into(), gate.clone().into_os_string()),
        ("MARK".into(), mark.clone().into_os_string()),
    ]);
    let started = lanes.start(command);
    assert!(until(LONG, || mark.exists()).await);
    let child: u32 = std::fs::read_to_string(&mark)
        .expect("its pid")
        .trim()
        .parse()
        .expect("a pid");
    assert!(runs(child));
    // cmd has gone once it has started PowerShell.
    tokio::time::sleep(Duration::from_millis(500)).await;
    released(&lanes, started).await;
    open(&[gate]);
    assert!(until(LONG, || !runs(child)).await);
}

/// The command doesn't end while its descendant holds its output; stopped, it ends with its root's exit, and the next
/// command takes the lane.
async fn released(lanes: &Lanes, started: althar_kit::machine::spawner::Started) {
    let stopper = started.stopper();
    let ended = started.ended();
    tokio::pin!(ended);
    assert!(
        tokio::time::timeout(Duration::from_millis(300), &mut ended)
            .await
            .is_err()
    );
    stopper.stop();
    let result = ended.await;
    assert_eq!((result.error, result.code), (None, Some(0)));
    assert_eq!(lanes.start(printing("next")).ended().await.stdout, "next");
}
