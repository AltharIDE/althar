//! An agent's own short command, run to its end in an account's home: what it lists of its sign-ins, whether it is signed
//! in. The home is laid over all else the command is given, so an account's command never answers for another's.

use std::time::Duration;

use althar_kit::machine::spawner::{Command, Spawner};

use super::environment::child_environment;
use crate::registry::{LaunchSpec, StartsIn};
use crate::system::Variables;

/// How much a command may print before it is stopped, as Node's `execFile` has it.
const MOST: usize = 1024 * 1024;

/// How long a command that ran out of time has to go, once it is stopped, for the last it said to be read.
const GOES_WITHIN: Duration = Duration::from_secs(2);

/// What a command is given of the environment Althar runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Given {
    /// What an agent may inherit (`child_environment`).
    Allowed,
    /// All of it, as the person's own terminal would give it: what an agent signs in and out with.
    Whole,
}

/// A command in an account's home, `home` being the variables that point the agent at it: what is started, and all of its
/// environment. One that lives out on the device (a Flatpak's host) is run there, with what this put together.
pub(crate) fn in_home(
    spec: &LaunchSpec,
    home: &Variables,
    parent: &Variables,
    given: Given,
) -> (LaunchSpec, Variables) {
    let env = |spec: &LaunchSpec| match given {
        Given::Allowed => child_environment(spec, parent).with(home),
        Given::Whole => parent.clone().with(&spec.env).with(home),
    };
    let own = env(spec);
    let Some(out) = &spec.on_device else {
        return (spec.clone(), own);
    };
    let out = out.at(&StartsIn {
        cwd: None,
        env: own.clone(),
    });
    // The wrapper may inherit more of Althar's environment, as reaching the device needs.
    let env = match given {
        Given::Allowed => env(&out),
        Given::Whole => own,
    };
    (out, env)
}

/// How a command went.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    /// Its exit code: none where it never started, ran out of time, said too much or was killed.
    pub code: Option<i64>,
    pub stdout: String,
    pub stderr: String,
    /// Why it failed, in Node's words, where it said nothing itself.
    why: String,
}

impl Ran {
    /// Whether it ended well.
    pub fn well(&self) -> bool {
        self.code == Some(0)
    }

    /// Its last words, for the log: the last line of its stderr, or why it failed.
    pub fn last_words(&self) -> &str {
        let said = althar_kit::js::trim(&self.stderr);
        let line = said.rsplit('\n').next().filter(|line| !line.is_empty());
        line.or(self.why.split('\n').next()).unwrap_or_default()
    }

    /// Both its outputs, as an agent's readers take them.
    pub fn output(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

/// Runs an agent's command to its end, or until `within` is up. It is asked again, twice more at most, where `again` says
/// of what it printed that the agent's own server didn't start in time.
pub(crate) async fn run_to_end(
    (spec, env): (&LaunchSpec, &Variables),
    spawner: &dyn Spawner,
    within: Duration,
    again: impl Fn(&Ran) -> bool,
) -> Ran {
    /// How many more times such a command is asked.
    const ASKED_AGAIN: usize = 2;
    let mut tries = ASKED_AGAIN;
    loop {
        let ran = run_once(spec, env, spawner, within).await;
        if ran.well() || tries == 0 || !again(&ran) {
            return ran;
        }
        tries -= 1;
    }
}

async fn run_once(
    spec: &LaunchSpec,
    env: &Variables,
    spawner: &dyn Spawner,
    within: Duration,
) -> Ran {
    let mut command = Command::new(&spec.command).args(&spec.args);
    command.env = env
        .iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    command.detached = true;
    command.max = MOST;
    let mut started = spawner.start(command);
    started.begun().await;
    let stopper = started.stopper();
    let mut ended = std::pin::pin!(started.ended());
    let mut late = false;
    let ended = match tokio::time::timeout(within, &mut ended).await {
        Ok(ended) => Some(ended),
        Err(_) => {
            late = true;
            stopper.stop();
            tokio::time::timeout(GOES_WITHIN, &mut ended).await.ok()
        }
    };
    let line = std::iter::once(&spec.command).chain(&spec.args);
    let line: Vec<&str> = line.map(String::as_str).collect();
    let failed = format!("Command failed: {}", line.join(" "));
    let Some(ended) = ended else {
        return Ran {
            code: None,
            stdout: String::new(),
            stderr: String::new(),
            why: failed,
        };
    };
    Ran {
        code: ended.code.filter(|_| !late && !ended.over),
        stdout: ended.stdout,
        stderr: ended.stderr,
        why: ended.error.map_or(failed, |error| error.message),
    }
}
