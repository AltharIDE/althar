//! Althar's own git never waits on a question nobody can answer (packages/runtime/tests/kit/git/gitPrompts.test.ts).
//! OpenSSH asks on the controlling terminal, not on stdin, or through an askpass program; these stand in for it with an
//! `ssh` that asks the same way, so what reaches it can be checked without a server. The coordinator's copy made from the
//! last fetch (`freshCopy`) is the workspace's, owed to its crate.

use althar_git::environment::{Environment, HOST_SSH, ssh_environment};

#[test]
fn the_ssh_althars_git_runs_is_the_devices_inside_a_flatpak() {
    let of = |variables: &[(&str, &str)]| {
        let all = variables.iter();
        Environment::of(all.map(|(name, value)| ((*name).to_owned(), (*value).to_owned())))
    };
    assert_eq!(
        ssh_environment(&of(&[("FLATPAK_ID", "dev.althar.app")])),
        [("GIT_SSH_COMMAND", HOST_SSH), ("GIT_SSH_VARIANT", "ssh")]
    );
    assert_eq!(HOST_SSH, "/app/bin/althar-host-ssh");
    assert_eq!(ssh_environment(&of(&[])), []);
}

#[cfg(target_os = "linux")]
mod over_ssh {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use althar_git::Git;

    use crate::support::{Folder, althar_in, environment_with, executable, folder, git, text};

    /// OpenSSH meeting a host it doesn't know: it asks through askpass where it may, else on the terminal; with nobody to
    /// ask, it fails.
    const ASKING_SSH: &str = r#"#!/bin/sh
sed 's/^.*) //' /proc/$$/stat | cut -d' ' -f4 > "$ALTHAR_SSH_LOG"
printf '%s\n' "askpass=${SSH_ASKPASS-<unset>}" "require=${SSH_ASKPASS_REQUIRE-<unset>}" >> "$ALTHAR_SSH_LOG"
answer=
if [ -n "${SSH_ASKPASS:-}" ] && [ "${SSH_ASKPASS_REQUIRE:-}" != never ] && [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
  answer=$("$SSH_ASKPASS" "Are you sure you want to continue connecting (yes/no)?")
elif (: </dev/tty) 2>/dev/null; then
  read -r answer </dev/tty
fi
[ "$answer" = yes ] && exit 0
echo 'Host key verification failed.' >&2
exit 255
"#;

    /// A host that never answers, and an ssh that keeps waiting on it past the time Althar gives a fetch; it says which
    /// process it is.
    const STUCK_SSH: &str = "#!/bin/sh\necho $$ > \"$ALTHAR_SSH_LOG\"\nsleep 30\n";

    /// A dialog nobody is there to click, as ksshaskpass is when no one is looking.
    const WAITING_ASKPASS: &str = "#!/bin/sh\nsleep 30\necho yes\n";

    /// A clone whose origin is a host over SSH, and Althar's git with a stand-in put first on its PATH.
    struct Place {
        _home: Folder,
        repository: PathBuf,
        log: PathBuf,
        althar: Git,
    }

    fn place(ssh: &str) -> Place {
        let home = folder();
        let bin = home.join("bin");
        executable(&bin.join("ssh"), ssh);
        // What a desktop session hands Althar: ksshaskpass, and a display for it.
        let askpass = executable(&home.join("askpass"), WAITING_ASKPASS);
        let repository = home.join("meridian");
        fs::create_dir(&repository).expect("a folder");
        git(&repository, &["init", "-q", "-b", "main"]);
        git(
            &repository,
            &["commit", "-q", "--allow-empty", "-m", "Start"],
        );
        let origin = "git@unknown.example:meridian/api.git";
        git(&repository, &["remote", "add", "origin", origin]);
        let log = home.join("ssh.log");
        let path = std::env::var("PATH").unwrap_or_default();
        let althar = althar_in(environment_with([
            ("PATH", format!("{}:{path}", text(&bin))),
            ("ALTHAR_SSH_LOG", text(&log).to_owned()),
            ("SSH_ASKPASS", askpass.clone()),
            ("GIT_ASKPASS", askpass),
            ("DISPLAY", ":0".to_owned()),
        ]));
        Place {
            _home: home,
            repository,
            log,
            althar,
        }
    }

    /// Field 6 of /proc/<pid>/stat: the session a process is in, which ties it to a terminal.
    fn session_of_this() -> String {
        let stat = fs::read_to_string("/proc/self/stat").expect("its line");
        let (_, rest) = stat.rsplit_once(") ").expect("past its name");
        rest.split(' ').nth(3).expect("its session").to_owned()
    }

    #[tokio::test]
    async fn fails_fast_against_an_unknown_host_in_a_session_of_its_own() {
        let at = place(ASKING_SSH);
        let started = Instant::now();
        assert!(
            !at.althar
                .fetch_branch(&at.repository, "main", "origin")
                .await
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        let said = fs::read_to_string(&at.log).expect("ssh ran");
        let said: Vec<&str> = said.lines().collect();
        // No terminal it could ask on, no askpass to run, and none required.
        assert_ne!(said[0], session_of_this());
        assert_eq!(&said[1..], ["askpass=<unset>", "require=never"]);
    }

    #[tokio::test]
    async fn says_the_host_key_is_what_stopped_it() {
        let at = place(ASKING_SSH);
        let ten = Duration::from_secs(10);
        let fetched = at
            .althar
            .git_within(ten, &at.repository, ["fetch", "origin"]);
        let failed = fetched.await.expect_err("an unknown host");
        assert!(failed.stderr.contains("Host key verification failed"));
    }

    #[tokio::test]
    async fn gives_up_when_its_time_is_up_ssh_and_all() {
        let at = place(STUCK_SSH);
        let started = Instant::now();
        let second = Duration::from_secs(1);
        let fetched = at
            .althar
            .git_within(second, &at.repository, ["fetch", "origin"]);
        let failed = fetched.await.expect_err("no answer");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(failed.args, ["fetch", "origin"]);
        assert_eq!(failed.timed_out, Some(second));
        // Not git alone: the ssh it started goes with it.
        let ssh = fs::read_to_string(&at.log).expect("ssh ran");
        let ssh = PathBuf::from(format!("/proc/{}/stat", ssh.trim()));
        let runs = || {
            let stat = fs::read_to_string(&ssh).unwrap_or_default();
            stat.rsplit_once(") ")
                .is_some_and(|(_, rest)| !rest.starts_with(['Z', 'X']))
        };
        let ends = Instant::now() + Duration::from_secs(10);
        while runs() {
            assert!(Instant::now() < ends, "ssh still runs");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
