//! Accounts signed in, checked and signed out, with a program of the test's own in the agent's place: each in its own
//! home, with nothing of another's, and nothing left once one is over, stopped or let go of. What is said, opened and
//! sent is held against the TypeScript's client in `signInLive.test.ts`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::programs::installs::{Located, Whose};
use althar_agents::registry::{Agent, LaunchSpec, OutOnDevice, SignInWay};
use althar_agents::sign_in::{
    SignInEvent, SignInOptions, SignInStatus, SignIns, sign_in_check, sign_out,
};
use althar_agents::system::{Place, Variables};
use althar_kit::background::Background;
use althar_kit::clock::SystemClock;
use althar_kit::machine::reader::runs;
use althar_kit::machine::spawner::Lanes;

use crate::support::{computer, program, registry, until};

const LONG: Duration = Duration::from_secs(20);

/// Codex's app-server, saying whose home it is in as the account's email. It ends its sign-in once `go` is in its home.
const CODEX: &str = r#"
echo $$ > "$CODEX_HOME/pid"
while read -r said; do
  echo "$said" >> "$CODEX_HOME/heard"
  case "$said" in
    *'"initialize"'*) echo '{"id":1,"result":{}}' ;;
    *login/start*) echo '{"id":2,"result":{"loginId":"made-up-login","userCode":"MADE-UP-CODE","verificationUrl":"https://auth.example/device"}}'
      (while [ ! -e "$CODEX_HOME/go" ]; do sleep 0.02; done
      echo '{"method":"account/login/completed","params":{"loginId":"made-up-login","success":true}}') & ;;
    *account/read*) echo "{\"id\":3,\"result\":{\"account\":{\"email\":\"$CODEX_HOME\"}}}" ;;
    *login/cancel*) echo told > "$CODEX_HOME/cancelled" ;;
  esac
done
"#;

struct Signing {
    folder: tempfile::TempDir,
    env: Variables,
    sign_ins: SignIns,
}

impl Signing {
    fn new(name: &str, script: &str) -> Self {
        let (folder, env) = program(name, script);
        let background = Background::new(SystemClock::shared());
        let processes = Processes::new(&background, env.clone());
        let sign_ins = SignIns::new(&processes, Arc::new(Lanes::new()));
        Self {
            folder,
            env,
            sign_ins,
        }
    }

    fn agent(&self, id: &str) -> Agent {
        let here = computer(Place::Linux, self.env.clone(), "/home");
        let registry = registry(here, self.folder.path(), false);
        registry.get(id).expect("the agent").clone()
    }

    /// An account's home, and how a sign-in there is run.
    fn account(&self, name: &str) -> (PathBuf, SignInOptions) {
        let home = self.folder.path().join(name);
        std::fs::create_dir(&home).expect("a home");
        let options = SignInOptions {
            home: Variables::from_iter([("CODEX_HOME", home.to_string_lossy())]),
            ..SignInOptions::new(SignInWay::Device)
        };
        (home, options)
    }
}

async fn pid(home: &Path) -> u32 {
    let read = || {
        std::fs::read_to_string(home.join("pid"))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    assert!(until(LONG, || read().is_some()).await);
    read().expect("its pid")
}

async fn gone(pid: u32) -> bool {
    until(LONG, || !runs(pid)).await
}

#[tokio::test]
async fn accounts_sign_in_side_by_side_each_in_its_own_home() {
    let signing = Signing::new("codex", CODEX);
    let codex = signing.agent("codex");
    let start = |options| {
        let started = signing.sign_ins.start(&codex, options, None);
        started.expect("it starts").expect("a sign-in")
    };
    let (work, for_work) = signing.account("work");
    let (play, for_play) = signing.account("play");
    let (work_flow, mut work_says) = start(for_work);
    let (_play_flow, mut play_says) = start(for_play);
    for says in [&mut work_says, &mut play_says] {
        let first = says.recv().await.expect("a code");
        assert!(matches!(&first, SignInEvent::Device { page, .. } if page.ends_with("/device")));
        // What lets another finish it is in no log.
        assert_eq!(format!("{first:?}"), "Device");
    }
    let (work_pid, play_pid) = (pid(&work).await, pid(&play).await);
    // One stopped, the other goes on, as itself.
    work_flow.cancel();
    assert_eq!(work_says.recv().await, None);
    assert!(gone(work_pid).await && runs(play_pid));
    assert!(work.join("cancelled").exists() && !play.join("cancelled").exists());
    std::fs::write(play.join("go"), "").expect("written");
    let done = SignInEvent::Done {
        who: Some(play.to_string_lossy().into_owned()),
        plan: None,
    };
    assert_eq!(play_says.recv().await, Some(done));
    assert_eq!(play_says.recv().await, None);
    assert!(gone(play_pid).await);
}

#[tokio::test]
async fn one_let_go_of_or_whose_runtime_stops_leaves_nothing_running() {
    let signing = Signing::new("codex", CODEX);
    let codex = signing.agent("codex");
    let (home, options) = signing.account("let-go-of");
    let started = signing.sign_ins.start(&codex, options, None);
    let (flow, mut says) = started.expect("it starts").expect("a sign-in");
    assert!(says.recv().await.is_some());
    let first = pid(&home).await;
    drop(flow);
    assert_eq!(says.recv().await, None);
    assert!(gone(first).await);

    let (home, options) = signing.account("stopped");
    let started = signing.sign_ins.start(&codex, options, None);
    let (_flow, mut says) = started.expect("it starts").expect("a sign-in");
    assert!(says.recv().await.is_some());
    let second = pid(&home).await;
    signing.sign_ins.close().await;
    assert_eq!(says.recv().await, None);
    assert!(gone(second).await);
}

#[tokio::test]
async fn one_stopped_before_it_says_anything_opens_and_says_nothing_and_keeps_no_temporary_folder()
{
    // As Antigravity's server, its page printed only once it has been stopped, with a folder of its own to unpack in.
    const LATE: &str = r#"
echo "$TMPDIR" > "$GEMINI_HOME/temp"
echo $$ > "$GEMINI_HOME/pid"
while read -r said; do
  case "$said" in *initialize*) echo '{"id":1,"result":{}}' ;; *authenticate*) : > "$GEMINI_HOME/asked" ;; esac
done
echo 'Open the following link to authenticate the ACP server: https://auth.example/late' >&2
exec sleep 60
"#;
    let signing = Signing::new("agy_acp_server.par", LATE);
    let home = signing.folder.path().join("home");
    std::fs::create_dir(&home).expect("a home");
    let opened: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let opens = Arc::clone(&opened);
    let options = SignInOptions {
        home: Variables::from_iter([("GEMINI_HOME", home.to_string_lossy())]),
        open: Some(Arc::new(move |page| {
            opens.lock().expect("no panic").push(page.to_owned());
        })),
        ..SignInOptions::new(SignInWay::Browser)
    };
    let started = signing
        .sign_ins
        .start(&signing.agent("antigravity"), options, None);
    let (flow, mut says) = started.expect("it starts").expect("a sign-in");
    assert!(until(LONG, || home.join("asked").exists()).await);
    let temp = std::fs::read_to_string(home.join("temp")).expect("its folder");
    let temp = Path::new(temp.trim());
    assert!(temp.is_dir() && temp.to_string_lossy().contains("althar-agent-"));
    let pid = pid(&home).await;
    flow.paste("ignored");
    flow.cancel();
    assert_eq!(says.recv().await, None);
    assert!(gone(pid).await && until(LONG, || !temp.exists()).await);
    assert!(opened.lock().expect("no panic").is_empty());
}

/// An agent whose program lives out on the device, where only `sh` is: what it is given there is what Althar put together.
fn out_there(signing: &Signing, script: &'static str) -> Agent {
    let find = move || {
        Some(Located {
            command: "never-run-here".to_owned(),
            whose: Whose::Theirs,
            out: Some(Arc::new(move |_: &LaunchSpec| {
                OutOnDevice::new(move |starts| {
                    let home = starts.env.get("CODEX_HOME").unwrap_or_default();
                    let cwd = starts.cwd.as_deref().unwrap_or("nowhere");
                    LaunchSpec::new("sh", ["-c", script, "sh", home, cwd])
                })
            })),
        })
    };
    signing.agent("codex").located(Arc::new(find))
}

#[tokio::test]
async fn one_out_on_the_device_is_checked_signed_in_and_signed_out_there_in_its_home() {
    const THERE: &str =
        r#"[ "$1 $2" = "$HOME_ASKED nowhere" ] || exit 1; echo 'Logged in using ChatGPT'"#;
    let mut signing = Signing::new("codex", "exit 1");
    signing.env.set("HOME_ASKED", "/accounts/work");
    let codex = out_there(&signing, THERE);
    let home = |home| Variables::from_iter([("CODEX_HOME", home)]);
    let spawner = Lanes::new();
    let check = sign_in_check(&codex, &home("/accounts/work"), &spawner).await;
    assert_eq!(check.status, SignInStatus::SignedIn);
    assert!(sign_out(&codex, &home("/accounts/work"), &spawner).await);
    assert!(!sign_out(&codex, &home("/accounts/play"), &spawner).await);

    const SERVER: &str = r#"echo "{\"id\":1,\"error\":{\"message\":\"$1 $2\"}}"; read -r more"#;
    let options = SignInOptions {
        home: home("/accounts/work"),
        ..SignInOptions::new(SignInWay::Device)
    };
    let codex = out_there(&signing, SERVER);
    let started = signing.sign_ins.start(&codex, options, None);
    let (_flow, mut says) = started.expect("it starts").expect("a sign-in");
    let Some(SignInEvent::Failed { message, detail }) = says.recv().await else {
        panic!("it was refused");
    };
    assert_eq!(message, "Couldn’t sign in.");
    assert_eq!(detail.as_deref(), Some("/accounts/work nowhere"));
}

#[tokio::test]
async fn an_agent_asked_again_or_another_way_is_asked_in_the_same_home() {
    // Late to start the first time, as OpenCode 2's own server can be.
    let late = r#"echo x >> "$XDG_DATA_HOME/tries"
[ $(wc -l < "$XDG_DATA_HOME/tries") = 1 ] && { echo 'did not finish activating' >&2; exit 1; }
echo '[{"id":"opencode-go","connections":[{"id":"c","method":"key"}]}]'"#;
    // From before the flags it is asked with first.
    let old = r#"echo x >> "$XDG_DATA_HOME/tries"
case "$*" in *--format*) echo 'Unknown argument: format' >&2; exit 1 ;; esac
echo '2 credentials'"#;
    // Fails in a way that is no rejection of them.
    let failing = r#"echo x >> "$XDG_DATA_HOME/tries"; echo boom >&2; exit 2"#;
    let (yes, unknown) = (SignInStatus::SignedIn, SignInStatus::Unknown);
    for (script, status, tries) in [(late, yes, 2), (old, yes, 2), (failing, unknown, 1)] {
        let signing = Signing::new("opencode", script);
        let home = signing.folder.path().join("home");
        std::fs::create_dir(&home).expect("a home");
        let there = Variables::from_iter([("XDG_DATA_HOME", home.to_string_lossy())]);
        let check = sign_in_check(&signing.agent("opencode"), &there, &Lanes::new()).await;
        assert_eq!(check.status, status, "{script}");
        let tried = std::fs::read_to_string(home.join("tries")).expect("it ran");
        assert_eq!(tried.lines().count(), tries, "{script}");
    }
}
