//! A host's name as ssh's config gives it: asked only of a name ssh couldn't read as an option, once, and a remote with no
//! user written keeps none (packages/runtime/tests/kit/git/sshHosts.test.ts).

use std::collections::HashMap;
use std::ffi::OsString;
use std::sync::{Arc, Mutex};

use althar_git::environment::{Environment, HOST_SSH};
use althar_git::ssh_hosts::canonical_host;
use althar_git::{Git, Parts};
use althar_kit::machine::spawner::{Command, Ended, Spawner, StartError, Started};
use tokio::sync::oneshot;

use crate::support::{environment_with, parts};

/// An `ssh` that says what its config makes of each host, and keeps what it was asked.
#[derive(Default)]
struct Ssh {
    names: HashMap<&'static str, &'static str>,
    code: i64,
    asked: Mutex<Vec<Command>>,
}

impl Spawner for Ssh {
    fn start(&self, command: Command) -> Started {
        let host = command.args[1].to_str().expect("a host").to_owned();
        let named = self.names.get(host.as_str()).copied().unwrap_or(&host);
        let (tell, ended) = oneshot::channel();
        let said = Ended {
            code: Some(self.code),
            signal: None,
            error: None,
            stdout: format!("user git\nHostName {named} \nport 22\n"),
            stderr: String::new(),
            over: false,
        };
        self.asked.lock().expect("asked").push(command);
        let _ = tell.send(said);
        Started::new(ended, || {})
    }
}

fn asking(ssh: Ssh, environment: Environment) -> (Git, Arc<Ssh>) {
    let ssh = Arc::new(ssh);
    let althar = Git::new(Parts {
        spawner: ssh.clone(),
        environment,
        ..parts()
    });
    (althar, ssh)
}

fn environment() -> Environment {
    environment_with([("LC_ALL", "hu_HU.UTF-8"), ("SSH_ASKPASS", "/ask")])
}

#[tokio::test]
async fn is_asked_of_ssh_only_where_the_name_couldnt_be_an_option_and_once() {
    let names = HashMap::from([("work-box", "GitHub.com")]);
    let (althar, ssh) = asking(
        Ssh {
            names,
            ..Ssh::default()
        },
        environment(),
    );
    let boom = althar.ssh_host_name("-oProxyCommand=boom").await;
    assert_eq!(boom, "-oproxycommand=boom");
    assert!(ssh.asked.lock().expect("asked").is_empty());
    let (one, other) = tokio::join!(
        althar.ssh_host_name("Work-Box"),
        althar.ssh_host_name("work-box")
    );
    assert_eq!((one.as_str(), other.as_str()), ("github.com", "github.com"));
    assert_eq!(althar.ssh_host_name("elsewhere").await, "elsewhere");
    assert_eq!(canonical_host("SSH.GitHub.com"), "github.com");
    assert_eq!(canonical_host("altssh.gitlab.com"), "gitlab.com");
    let asked = ssh.asked.lock().expect("asked");
    let hosts: Vec<&OsString> = asked.iter().map(|command| &command.args[1]).collect();
    assert_eq!(hosts, ["work-box", "elsewhere"]);
    // The person's own ssh, in English, at the front of its lane.
    let first = &asked[0];
    assert_eq!(
        (&first.command, &first.args[0]),
        (&"ssh".into(), &"-G".into())
    );
    assert!(first.first && !first.detached && !first.network);
    let of = |name: &str| {
        let found = first.env.iter().find(|(key, _)| key == name);
        found.and_then(|(_, value)| value.to_str())
    };
    assert_eq!((of("LC_ALL"), of("SSH_ASKPASS")), (Some("C"), Some("/ask")));
}

#[tokio::test]
async fn is_the_name_itself_where_ssh_fails_or_isnt_there_and_the_devices_ssh_in_a_flatpak() {
    let names = HashMap::from([("work-box", "github.com")]);
    let failing = Ssh {
        names,
        code: 255,
        ..Ssh::default()
    };
    let flatpak = environment_with([("FLATPAK_ID", "dev.althar.app")]);
    let (althar, ssh) = asking(failing, flatpak);
    assert_eq!(althar.ssh_host_name("work-box").await, "work-box");
    assert_eq!(ssh.asked.lock().expect("asked")[0].command, HOST_SSH);

    struct NoSsh;
    impl Spawner for NoSsh {
        fn start(&self, _: Command) -> Started {
            let (tell, ended) = oneshot::channel();
            let _ = tell.send(Ended {
                code: None,
                signal: None,
                error: Some(StartError {
                    message: "spawn ssh ENOENT".to_owned(),
                    code: Some("ENOENT".to_owned()),
                }),
                stdout: String::new(),
                stderr: String::new(),
                over: false,
            });
            Started::new(ended, || {})
        }
    }
    let althar = Git::new(Parts {
        spawner: Arc::new(NoSsh),
        ..parts()
    });
    assert_eq!(althar.ssh_host_name("work-box").await, "work-box");
}

#[tokio::test]
async fn a_remote_is_as_written_but_where_ssh_gives_a_host_althar_knows() {
    let names = HashMap::from([
        ("github.com-work", "github.com"),
        ("other", "elsewhere.example"),
    ]);
    let (althar, _) = asking(
        Ssh {
            names,
            ..Ssh::default()
        },
        environment(),
    );
    for (url, reached) in [
        // A remote without a user keeps none.
        (
            "ssh://ssh.github.com/meridian/api.git",
            "ssh://github.com/meridian/api.git",
        ),
        (
            "ssh.github.com:meridian/api.git",
            "github.com:meridian/api.git",
        ),
        ("git@ssh.github.com:", "git@github.com:"),
        // A user with an @ in it is before the last of them.
        (
            "ssh://me@corp@ssh.github.com/a/b",
            "ssh://me@corp@github.com/a/b",
        ),
        (
            "git@github.com-work:me/api.git",
            "git@github.com:me/api.git",
        ),
        (
            "SSH://me@github.com-work:22/me/api",
            "SSH://me@github.com:22/me/api",
        ),
        // As written: known, known nowhere, or no SSH remote.
        ("git@github.com:me/api.git", "git@github.com:me/api.git"),
        ("git@other:me/api.git", "git@other:me/api.git"),
        (
            "https://github.com-work/me/api",
            "https://github.com-work/me/api",
        ),
        ("/srv/github.com-work", "/srv/github.com-work"),
        ("C:\\code", "C:\\code"),
    ] {
        let read = althar.reached_remote(url, |host| host == "github.com");
        assert_eq!(read.await, reached, "{url}");
    }
}
