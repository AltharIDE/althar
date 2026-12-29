//! Running another program to its end, with a limit on how long it may take.

use std::{ffi::OsStr, io::ErrorKind, process::Stdio, time::Duration};

use tokio::{process::Command, time::timeout};

use crate::wire::Error;

/// How much of what a program said as it failed is kept: its end, where it says why.
const SAID: usize = 2_000;

/// What `program` wrote, once it ended well. One that takes longer than `within` is killed.
pub async fn run<A: AsRef<OsStr>>(
    program: &OsStr,
    args: impl IntoIterator<Item = A>,
    within: Duration,
) -> Result<String, Error> {
    let name = || program.to_string_lossy().into_owned();
    let ran = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = timeout(within, ran)
        .await
        .map_err(|_| Error::Slow {
            program: name(),
            seconds: within.as_secs(),
        })?
        .map_err(|error| cannot_start(program, &error))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    // baguette says why on its output, simctl beside it.
    let said = [&output.stderr, &output.stdout]
        .map(|said| String::from_utf8_lossy(said).trim().to_owned())
        .join("\n");
    Err(Error::Failed {
        program: name(),
        said: end_of(said.trim()).to_owned(),
    })
}

/// Why `program` never ran.
pub fn cannot_start(program: &OsStr, error: &std::io::Error) -> Error {
    let program = program.to_string_lossy().into_owned();
    if error.kind() == ErrorKind::NotFound {
        Error::Missing { program }
    } else {
        Error::Failed {
            program,
            said: error.to_string(),
        }
    }
}

fn end_of(said: &str) -> &str {
    let mut from = said.len().saturating_sub(SAID);
    while !said.is_char_boundary(from) {
        from += 1;
    }
    &said[from..]
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn sh(script: &str, within: Duration) -> Result<String, Error> {
        run(OsStr::new("sh"), ["-c", script], within).await
    }

    #[tokio::test]
    async fn says_what_a_program_wrote_or_why_it_failed() {
        assert_eq!(
            sh("echo hello", Duration::from_secs(5)).await.unwrap(),
            "hello\n"
        );
        let failed = sh("echo no such device >&2; exit 3", Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(failed.to_string(), "sh failed: no such device");
    }

    #[tokio::test]
    async fn gives_up_on_one_too_slow_and_names_one_not_there() {
        assert_eq!(
            sh("sleep 20", Duration::from_millis(50))
                .await
                .unwrap_err()
                .code(),
            "slow"
        );
        let missing = run(
            OsStr::new("althar-no-such-program"),
            ["x"],
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(missing.unwrap_err().code(), "missing");
    }

    #[test]
    fn keeps_the_end_of_what_was_said_whole() {
        let said = "é".repeat(SAID);
        assert!(end_of(&said).len() <= SAID && end_of(&said).chars().all(|one| one == 'é'));
        assert_eq!(end_of("short"), "short");
    }
}
