//! The driver's process, one for each session (`main/computer/worker.ts`): the desktop's own bundle on Node, which loads
//! the driver this computer has. It starts with the first thing asked and goes with its session, at once, whatever it
//! is doing: a click it was about to make isn't made. It is spoken to over its input and output, a line of JSON a
//! message (`apps/desktop/src/speech/pipe.ts`); what the driver itself prints can hold what is on the screen, so nothing
//! of it is kept.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::sessions::{NativeResult, Worker};
use crate::diagnostics::processes;

/// The longest a call may take.
const WITHIN: Duration = Duration::from_secs(20);

const STOPPED: &str = "Computer use stopped. Check the app before trying again.";
const EXITED: &str = "The native helper exited. Check the app before trying again.";

/// What of Althar's surroundings the driver is given: the graphical session, and the person's own folders.
const GIVEN: [&str; 29] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
    "HYPRLAND_INSTANCE_SIGNATURE",
    "SWAYSOCK",
    "NIRI_SOCKET",
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PATH",
    "LANG",
    "LANGUAGE",
    "LD_LIBRARY_PATH",
    "SYSTEMROOT",
    "WINDIR",
    "TMPDIR",
    "TEMP",
    "TMP",
    // Windows starts no program of a person's without these.
    "SYSTEMDRIVE",
    "USERNAME",
    "COMSPEC",
];

fn is_given(name: &str) -> bool {
    let name = name.to_uppercase();
    GIVEN.contains(&name.as_str()) || name.starts_with("LC_")
}

type Answer = Sender<Result<NativeResult, String>>;

struct Process {
    number: u64,
    child: Child,
    input: ChildStdin,
}

#[derive(Default)]
struct State {
    process: Option<Process>,
    /// How many were told to go and haven't.
    going: usize,
    started: u64,
    next: u64,
    /// Each call that waits for its answer, by its id, with the process asked.
    waiting: HashMap<String, (u64, Answer)>,
}

struct Inner {
    node: PathBuf,
    script: PathBuf,
    within: Duration,
    state: Mutex<State>,
    gone: Condvar,
}

/// The driver of one session.
#[derive(Clone)]
pub struct Driver {
    inner: Arc<Inner>,
}

/// Sees the driver's process off, ending it where it hasn't: its output ended, or it was told to go.
fn ended(child: &mut Child) {
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
    }
    if let Ok(status) = child.wait() {
        processes::stopped(processes::COMPUTER, status);
    }
}

impl Driver {
    /// `node` runs `script`, the desktop's `computer/worker.js`.
    pub fn new(node: PathBuf, script: PathBuf) -> Driver {
        Driver::answering_within(node, script, WITHIN)
    }

    fn answering_within(node: PathBuf, script: PathBuf, within: Duration) -> Driver {
        Driver {
            inner: Arc::new(Inner {
                node,
                script,
                within,
                state: Mutex::default(),
                gone: Condvar::new(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn start(&self, state: &mut State) -> std::io::Result<()> {
        let mut command = Command::new(&self.inner.node);
        command
            .arg(&self.inner.script)
            .env_clear()
            .envs(std::env::vars_os().filter(|(name, _)| name.to_str().is_some_and(is_given)))
            .env("CUA_DRIVER_RS_ENABLE_WAYLAND", "1")
            .env("DO_NOT_TRACK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let started = command.spawn();
        if let Err(error) = &started {
            processes::not_started(processes::COMPUTER, error);
        }
        let mut child = started?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(std::io::Error::other("the helper has no input or output"));
        };
        state.started += 1;
        let number = state.started;
        state.process = Some(Process {
            number,
            child,
            input,
        });
        let driver = self.clone();
        thread::Builder::new()
            .name("computer-lines".into())
            .spawn(move || {
                for line in BufReader::new(output).split(b'\n') {
                    let Ok(line) = line else { break };
                    driver.heard(number, &line);
                }
                driver.exited(number);
            })?;
        Ok(())
    }

    fn heard(&self, number: u64, line: &[u8]) {
        let Ok(reply) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let mut state = self.state();
        let Some(id) = reply["id"].as_str() else {
            return;
        };
        if state
            .waiting
            .get(id)
            .is_none_or(|(asked, _)| *asked != number)
        {
            return;
        }
        let Some((_, answer)) = state.waiting.remove(id) else {
            return;
        };
        let answered = match reply["error"].as_str() {
            Some(why) => Err(why.to_owned()),
            None => serde_json::from_value(reply["value"].clone())
                .map_err(|_| "The native helper said something Althar can’t read.".to_owned()),
        };
        let _ = answer.send(answered);
    }

    /// Its output ended: it stopped by itself, unless it was told to.
    fn exited(&self, number: u64) {
        let mut state = self.state();
        if let Some(mut process) = state.process.take_if(|process| process.number == number) {
            ended(&mut process.child);
        }
        fail(&mut state, number, EXITED);
    }

    fn end(&self, gone: Box<dyn FnOnce() + Send>) {
        let ending = {
            let mut state = self.state();
            let ending = state.process.take();
            if let Some(process) = &ending {
                state.going += 1;
                fail(&mut state, process.number, STOPPED);
            }
            ending
        };
        if let Some(mut process) = ending {
            ended(&mut process.child);
            self.state().going -= 1;
            self.inner.gone.notify_all();
        }
        gone();
    }
}

fn fail(state: &mut State, number: u64, why: &str) {
    state.waiting.retain(|_, (asked, answer)| {
        if *asked == number {
            let _ = answer.send(Err(why.to_owned()));
        }
        *asked != number
    });
}

impl Worker for Driver {
    fn run(&self, call: Value) -> Result<NativeResult, String> {
        let answered = {
            let mut state = self.state();
            while state.going > 0 {
                state = (self.inner.gone.wait(state)).unwrap_or_else(|poison| poison.into_inner());
            }
            if state.process.is_none() {
                self.start(&mut state)
                    .map_err(|why| format!("The native helper didn’t start: {why}"))?;
            }
            state.next += 1;
            let id = state.next.to_string();
            let mut line = json!({ "id": id, "call": call }).to_string();
            line.push('\n');
            let (answer, answered) = mpsc::channel();
            let Some(process) = state.process.as_mut() else {
                return Err(EXITED.into());
            };
            if process.input.write_all(line.as_bytes()).is_err() {
                return Err(EXITED.into());
            }
            let number = process.number;
            state.waiting.insert(id, (number, answer));
            answered
        };
        match answered.recv_timeout(self.inner.within) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => {
                self.end(Box::new(|| ()));
                Err(STOPPED.into())
            }
            Err(RecvTimeoutError::Disconnected) => Err(EXITED.into()),
        }
    }

    fn stop(&self, gone: Box<dyn FnOnce() + Send>) {
        self.end(gone);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Instant;

    use super::*;

    /// A helper of a few lines of shell: it answers each line with the call's number.
    fn helper(script: &str, within: Duration) -> (tempfile::TempDir, Driver) {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path().join("worker.sh");
        std::fs::write(&at, script).unwrap();
        let driver = Driver::answering_within("/bin/sh".into(), at, within);
        (folder, driver)
    }

    const ANSWERS: &str = r#"
echo "a line of the driver's own, with what is on the screen"
n=0
while read -r line; do
  n=$((n+1))
  case "$line" in
    *hang*) sleep 60 ;;
    *leave*) exit 3 ;;
    *fail*) echo "{\"id\":\"$n\",\"error\":\"No such app.\"}" ;;
    *) echo "{\"id\":\"$n\",\"value\":{\"kind\":\"acted\",\"answer\":{\"text\":\"$n $HOME $ALTHAR_SECRET\"}}}" ;;
  esac
done
"#;

    #[test]
    fn it_answers_each_call_and_is_given_no_more_than_the_session() {
        let (_folder, driver) = helper(ANSWERS, WITHIN);
        let home = std::env::var("HOME").unwrap_or_default();
        for n in 1..=2 {
            let Ok(NativeResult::Acted { answer }) = driver.run(json!({ "op": "act" })) else {
                panic!("not acted");
            };
            assert_eq!(answer.text, format!("{n} {home} "));
        }
        assert_eq!(
            driver.run(json!({ "op": "fail" })),
            Err("No such app.".into())
        );
        assert!(is_given("LC_ALL") && is_given("Path") && !is_given("ALTHAR_PROFILE"));
        assert!(!is_given("SSH_AUTH_SOCK") && !is_given("ANTHROPIC_API_KEY"));
        driver.stop(Box::new(|| ()));
    }

    #[test]
    fn one_that_hangs_is_stopped_and_one_that_leaves_is_started_again() {
        let (_folder, driver) = helper(ANSWERS, Duration::from_millis(300));
        assert_eq!(driver.run(json!({ "op": "hang" })), Err(STOPPED.into()));
        assert!(driver.state().process.is_none());
        assert_eq!(driver.run(json!({ "op": "leave" })), Err(EXITED.into()));
        assert!(driver.run(json!({ "op": "status" })).is_err() || driver.state().started == 3);
        driver.stop(Box::new(|| ()));
    }

    #[test]
    fn stopping_it_ends_what_it_was_doing_at_once() {
        let (_folder, driver) = helper(ANSWERS, WITHIN);
        let hanging = driver.clone();
        let call = thread::spawn(move || hanging.run(json!({ "op": "hang" })));
        let by = Instant::now() + Duration::from_secs(10);
        while driver.state().waiting.is_empty() {
            assert!(Instant::now() < by);
            thread::sleep(Duration::from_millis(5));
        }
        let (tell, gone) = mpsc::channel();
        let asked = Instant::now();
        driver.stop(Box::new(move || tell.send(()).unwrap()));
        gone.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(call.join().unwrap(), Err(STOPPED.into()));
        assert!(asked.elapsed() < Duration::from_secs(5));
    }
}
