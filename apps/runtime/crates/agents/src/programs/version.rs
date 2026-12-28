//! An agent's own version, as its CLI says it (`claude --version`: "2.1.263 (Claude Code)"), for Settings to show under
//! its name.

use std::time::Duration;

use althar_kit::machine::spawner::{Command, Spawner};

use crate::registry::{LaunchSpec, StartsIn};
use crate::system::Variables;

/// How long a CLI is given to say it.
const SAYS_WITHIN: Duration = Duration::from_secs(10);

/// The version a command says (`Agent::version`), run in all of the environment Althar runs in, `own`, as an
/// npm-installed one found off the `PATH` finds its Node by it; none where it doesn't answer.
pub async fn version_said(
    spec: &LaunchSpec,
    own: &Variables,
    spawner: &dyn Spawner,
) -> Option<String> {
    let env = own.clone().with(&spec.env);
    // A command that lives out on the device (a Flatpak's host) is run there, with what this put together.
    let out = spec.on_device.as_ref().map(|out| {
        out.at(&StartsIn {
            cwd: None,
            env: env.clone(),
        })
    });
    let launched = out.as_ref().unwrap_or(spec);
    let mut command = Command::new(&launched.command).args(&launched.args);
    command.env = env
        .iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    command.detached = true;
    let started = spawner.start(command);
    let stopper = started.stopper();
    let Ok(ended) = tokio::time::timeout(SAYS_WITHIN, started.ended()).await else {
        stopper.stop();
        return None;
    };
    let answered = ended.error.is_none() && ended.code == Some(0) && !ended.over;
    answered
        .then(|| version_in(&ended.stdout).map(str::to_owned))
        .flatten()
}

/// The first version number in what a CLI printed: where a run of digits starts, with a dot and digits after it.
pub fn version_in(output: &str) -> Option<&str> {
    let digits = |from: usize| {
        let rest = output.get(from..).unwrap_or_default();
        rest.bytes().take_while(u8::is_ascii_digit).count()
    };
    let mut at = 0;
    while at < output.len() {
        let run = digits(at);
        if run == 0 {
            at += output.get(at..)?.chars().next()?.len_utf8();
            continue;
        }
        // Each `.` with digits after it, twice at most.
        let mut end = at + run;
        let mut parts = 1;
        while parts < 3 && output.as_bytes().get(end) == Some(&b'.') && digits(end + 1) > 0 {
            end += 1 + digits(end + 1);
            parts += 1;
        }
        if parts > 1 {
            return output.get(at..end);
        }
        at = end;
    }
    None
}

/// A version's major number: 2 for `2.0.29`; none where it isn't a version.
pub fn major_of(version: &str) -> Option<u64> {
    let (major, _) = version.split_once('.')?;
    let whole = !major.is_empty() && major.bytes().all(|b| b.is_ascii_digit());
    whole.then(|| major.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_version_said() {
        let cases = [
            ("2.1.263 (Claude Code)", Some("2.1.263")),
            ("codex-cli 0.155.0", Some("0.155.0")),
            ("v1.2.3.4", Some("1.2.3")),
            ("7 of 12.5", Some("12.5")),
            ("é1.", None),
            ("", None),
        ];
        for (output, version) in cases {
            assert_eq!(version_in(output), version, "{output}");
        }
        assert_eq!((major_of("2.0.29"), major_of("v2.0")), (Some(2), None));
    }
}
