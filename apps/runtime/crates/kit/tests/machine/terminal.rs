//! A shell in a pseudo-terminal: started, typed to, sized, named and ended, on each system.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::time::Duration;

use althar_kit::machine::reader::runs;
use althar_kit::machine::terminal::{Exit, Named, Starts, Terminal, open, programs_of};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::support::{folder, until};

const WITHIN: Duration = Duration::from_secs(20);

fn starts(program: &str, args: &[&str], cwd: &std::path::Path) -> Starts {
    let env: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
    Starts {
        program: program.into(),
        args: args.iter().map(OsString::from).collect(),
        cwd: cwd.to_owned(),
        env,
        cols: 91,
        rows: 33,
    }
}

/// Reads what it prints until it says `wanted`.
async fn heard(terminal: &mut Terminal, wanted: &str) -> String {
    let mut heard = Vec::new();
    let reading = async {
        loop {
            let mut piece = [0; 4096];
            let read = terminal.output.read(&mut piece).await.unwrap();
            heard.extend_from_slice(&piece[..read]);
            if read == 0 || String::from_utf8_lossy(&heard).contains(wanted) {
                return;
            }
        }
    };
    let in_time = tokio::time::timeout(WITHIN, reading).await.is_ok();
    let said = String::from_utf8_lossy(&heard).into_owned();
    assert!(in_time, "never said {wanted:?}, only {said:?}");
    said
}

async fn ended(terminal: &mut Terminal) -> Exit {
    let ended = tokio::time::timeout(WITHIN, terminal.shell.ended()).await;
    ended.expect("it never ended")
}

#[tokio::test]
async fn a_program_prints_and_ends_in_a_terminal() {
    let at = folder();
    #[cfg(unix)]
    let starts = starts(
        "/bin/sh",
        &["-c", "echo althar-terminal; exit 3"],
        at.path(),
    );
    #[cfg(windows)]
    let starts = starts(
        "cmd.exe",
        &["/d", "/c", "echo althar-terminal& exit 3"],
        at.path(),
    );
    let mut terminal = open(&starts).unwrap();
    let said = heard(&mut terminal, "althar-terminal").await;
    assert!(said.contains("althar-terminal"), "{said}");
    let exit = ended(&mut terminal).await;
    assert_eq!((exit.code, exit.signalled), (3, false));
}

#[cfg(windows)]
#[tokio::test]
async fn a_console_is_typed_to_and_goes_with_what_runs_in_it() {
    let at = folder();
    let mut terminal = open(&starts("cmd.exe", &["/d", "/q"], at.path())).unwrap();
    terminal
        .input
        .write_all(b"echo said-%OS%\r\n")
        .await
        .unwrap();
    terminal.input.flush().await.unwrap();
    heard(&mut terminal, "said-Windows").await;
    terminal.screen.resize(100, 40);
    let pid = terminal.pid;
    assert!(runs(pid));
    terminal.shell.hang_up();
    ended(&mut terminal).await;
    assert!(until(WITHIN, || !runs(pid)).await);
}

#[cfg(unix)]
mod unix {
    use super::*;

    async fn typed(terminal: &mut Terminal, line: &str) {
        terminal.input.write_all(line.as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn a_shell_is_typed_to_sized_and_says_what_runs_in_front() {
        let at = folder();
        let mut terminal = open(&starts("/bin/sh", &[], at.path())).unwrap();
        typed(
            &mut terminal,
            "stty size; tty | cut -c1-5; stty -a; echo o''ver\n",
        )
        .await;
        let said = heard(&mut terminal, "over\r\n").await;
        assert!(said.contains("33 91\r\n/dev/\r\n"), "{said}");
        let mut modes = ["iutf8", "icanon", "echo", "isig", "ixany"].into_iter();
        assert!(
            modes.all(|mode| said.split_whitespace().any(|word| word == mode)),
            "{said}"
        );
        terminal.screen.resize(120, 40);
        typed(&mut terminal, "stty size; exec cat\n").await;
        heard(&mut terminal, "40 120\r\n").await;
        let front = || {
            terminal
                .screen
                .front()
                .is_some_and(|name| name.ends_with("cat"))
        };
        assert!(until(WITHIN, front).await, "{:?}", terminal.screen.front());
        // What a program is stopped with reaches it.
        typed(&mut terminal, "\u{3}").await;
        // Read first: on a Mac a program doesn't end until what it printed is read.
        assert_eq!(heard(&mut terminal, "never said").await.trim(), "^C");
        assert_eq!(
            ended(&mut terminal).await,
            Exit {
                code: 0,
                signalled: true
            }
        );
    }

    #[tokio::test]
    async fn letting_go_of_a_terminal_hangs_up_its_shell_and_what_runs_in_front() {
        // As one that `nohup` started: deaf to a hang-up, and so would be what it starts.
        // SAFETY: it changes only what this process does of a signal none sends it.
        unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
        let at = folder();
        let mut terminal = open(&starts("/bin/sh", &["-i"], at.path())).unwrap();
        // In front, and in a group of its own, as a shell with its keys starts each program.
        typed(
            &mut terminal,
            "sh -c 'echo front:$$:here; exec sleep 600'\n",
        )
        .await;
        let said = heard(&mut terminal, ":here\r\n").await;
        let front = said.rsplit("front:").next().unwrap();
        let front: u32 = front.split(':').next().unwrap().parse().unwrap();
        let shell = terminal.pid;
        assert_ne!(front, shell);
        assert!(runs(front) && runs(shell));
        // As where Althar is killed: nobody asks either of them.
        let Terminal {
            output,
            input,
            screen,
            shell: mut leader,
            ..
        } = terminal;
        drop((output, input, screen));
        let gone = tokio::time::timeout(WITHIN, leader.ended()).await;
        assert!(gone.is_ok());
        assert!(until(WITHIN, || !runs(front)).await);
    }

    #[tokio::test]
    async fn nothing_started_beside_it_holds_it_open() {
        let at = folder();
        let mut terminal = open(&starts(
            "/bin/sh",
            &["-c", "trap '' HUP; read line"],
            at.path(),
        ))
        .unwrap();
        let mut beside = std::process::Command::new("sleep")
            .arg("600")
            .spawn()
            .unwrap();
        terminal.shell.hang_up();
        drop((terminal.output, terminal.input, terminal.screen));
        // It minds no hang-up, and still its terminal is gone, so what it reads ends.
        let gone = tokio::time::timeout(WITHIN, terminal.shell.ended()).await;
        beside.kill().unwrap();
        beside.wait().unwrap();
        assert!(gone.is_ok());
    }

    #[tokio::test]
    async fn one_that_cannot_start_says_why() {
        let at = folder();
        let missing = open(&starts("/nowhere/shell", &[], at.path()));
        assert_eq!(
            missing.err().map(|error| error.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
    }
}

#[test]
fn reads_the_last_program_each_shell_started() {
    let named = |pid, parent, started, name: &str| Named {
        pid,
        parent,
        started,
        name: name.to_owned(),
    };
    let listed = [
        named(10, 1, 100, "powershell.exe"),
        named(11, 10, 101, "conhost.exe"),
        named(12, 10, 120, "PING.EXE"),
        named(13, 10, 110, "git.exe"),
        named(14, 12, 130, "deeper.exe"),
        named(20, 1, 500, "powershell.exe"),
        // Of one that had the shell's pid before it.
        named(21, 20, 90, "services.exe"),
        named(30, 1, 500, "powershell.exe"),
        named(31, 30, 510, "My Program.exe"),
    ];
    let programs = programs_of(&listed, &[10, 20, 30, 40]);
    let expected = [(10, "PING.EXE"), (30, "My Program.exe")];
    assert_eq!(
        programs,
        expected.map(|(pid, name)| (pid, name.to_owned())).into()
    );
}
