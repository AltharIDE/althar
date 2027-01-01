//! The workspace on a server: what this program does when it is started with a command, as `althar-host` does
//! (apps/host/src/main.ts). Started with none, it is the runtime the app starts (`main.rs`).
//!
//! What it is told, keeps and asks of the system is `althar-rt-host`'s; here are its commands, and the runtime it serves.

#[cfg(unix)]
mod commands;
#[cfg(unix)]
mod journal;
#[cfg(unix)]
mod login;
#[cfg(unix)]
mod network;
#[cfg(unix)]
mod setting_up;
#[cfg(unix)]
mod stops;
#[cfg(unix)]
mod updating;
#[cfg(unix)]
mod workers;
#[cfg(unix)]
mod workspace;

use std::io::Write as _;
use std::process::ExitCode;

use althar_rt_host::config::error::{Code, HostError};
use althar_rt_host::config::options::{Command, HostOptions, USAGE, parse_options};
#[cfg(unix)]
use althar_web::Proxies;

/// What systemd and an update hand the host alone: none of it is for what it starts.
#[cfg(unix)]
const CONTROLS: [&str; 7] = [
    "CREDENTIALS_DIRECTORY",
    "NOTIFY_SOCKET",
    "WATCHDOG_USEC",
    "WATCHDOG_PID",
    "ALTHAR_HOST_KEY_FILE",
    "ALTHAR_HOST_UPDATE_LOCKED",
    "ALTHAR_HOST_RELEASE_SIGNING_KEY",
];

/// What of it a command needs.
#[cfg(unix)]
struct Handed {
    notify_socket: Option<String>,
    update_locked: Option<String>,
}

/// The release this is.
pub fn version() -> String {
    crate::environment::worker_release().unwrap_or_else(|| "0.0.0".to_owned())
}

/// Says something to whoever ran the command. Nobody there to read it is no failure of the command's.
fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}").and_then(|()| out.flush());
}

/// Says why a command failed, and ends with its code.
fn failed(words: &str, code: u8) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "{words}");
    ExitCode::from(code)
}

/// Runs a command, from the program's start: no other thread runs yet.
pub fn main(args: Vec<String>) -> ExitCode {
    #[cfg(unix)]
    if args == [login::PRINTS] {
        login::print();
        return ExitCode::SUCCESS;
    }
    // A worker's own setup, as the window runs it on a worker: apart from the workspace's commands.
    #[cfg(unix)]
    if let [worker, args @ ..] = args.as_slice()
        && worker == "worker"
    {
        return setting_up::run(args);
    }
    let home = std::env::home_dir().unwrap_or_default();
    let said = |name: &str| std::env::var(name).ok();
    let options = match parse_options(&args, said, &home.to_string_lossy()) {
        Ok(options) => options,
        Err(error) => return failed(&error.message, error.exit_code()),
    };
    match options.command {
        Command::Help => say(USAGE),
        Command::Version => say(&version()),
        _ if !cfg!(target_os = "linux") => {
            let error = HostError::new(
                Code::UnsupportedPlatform,
                "The standalone host currently supports Linux. Desktop clients remain available on macOS, Windows and Linux.",
            );
            return failed(&error.message, error.exit_code());
        }
        _ => return run(options, said),
    }
    ExitCode::SUCCESS
}

/// The proxies this program's own requests go by, as Node has it: those the environment names only where that says so, as it
/// starts.
#[cfg(unix)]
fn proxies() -> Proxies {
    let said = |name: &str| std::env::var(name).ok();
    let proxied = said("NODE_USE_ENV_PROXY").is_some_and(|on| on == "1");
    Proxies::of(|name| said(name).filter(|_| proxied))
}

#[cfg(not(unix))]
fn run(_: HostOptions, _: impl Fn(&str) -> Option<String>) -> ExitCode {
    ExitCode::FAILURE
}

#[cfg(unix)]
fn run(options: HostOptions, said: impl Fn(&str) -> Option<String>) -> ExitCode {
    let handed = Handed {
        notify_socket: said("NOTIFY_SOCKET"),
        update_locked: said("ALTHAR_HOST_UPDATE_LOCKED"),
    };
    for control in CONTROLS {
        // SAFETY: no other thread runs yet, so none reads the environment while it changes.
        unsafe { std::env::remove_var(control) };
    }
    crate::log::to_journal();
    let serves = options.command == Command::Serve;
    let ended = started(&options, serves, handed);
    match ended {
        Ok(commands::Ended::Done) => ExitCode::SUCCESS,
        // Told to stop, a workspace that serves has done what it was to.
        Ok(commands::Ended::Interrupted) if serves => ExitCode::SUCCESS,
        Ok(commands::Ended::Interrupted) => ExitCode::from(130),
        Err(error) => {
            let (words, code) = error.said();
            failed(&words, code)
        }
    }
}

#[cfg(unix)]
fn started(
    options: &HostOptions,
    serves: bool,
    handed: Handed,
) -> Result<commands::Ended, commands::Failed> {
    use commands::{Ended, Failed, Io};

    // What the login shell says of them is for what it starts.
    let proxies = proxies();
    let other = |error: std::io::Error| Failed::Other(error.to_string());
    // One thread, for what is asked before any other may run; and told to stop from here on, by the same ears throughout.
    let alone = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(other)?;
    let mut stops = {
        let _in = alone.enter();
        stops::Stops::listening().map_err(other)?
    };
    if serves {
        // The workspace's agents run with what a terminal on it has, not the unit's bare PATH.
        let taken = alone.block_on(async {
            tokio::select! {
                biased;
                () = stops.asked() => None,
                taken = login::environment() => Some(taken),
            }
        });
        let Some(taken) = taken else {
            return Ok(Ended::Interrupted);
        };
        for (name, value) in taken {
            // SAFETY: the runtime that asked the shell is this thread's own and starts none, so no other reads it meanwhile.
            unsafe { std::env::set_var(name, value) };
        }
    }
    let io = Io {
        running: setting_up::running().map_err(other)?,
        program: std::env::current_exe().map_err(other)?,
        path: std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".to_owned()),
        notify_socket: handed.notify_socket,
        update_locked: handed.update_locked,
        proxies,
    };
    let runtime = crate::threads::threads().map_err(other)?;
    let ended = runtime.block_on(async {
        let stop = tokio_util::sync::CancellationToken::new();
        let hearing = async {
            stops.asked().await;
            stop.cancel();
            std::future::pending().await
        };
        tokio::select! {
            ended = commands::run(options, &io, &stop) => ended,
            never = hearing => never,
        }
    });
    // What still runs is nobody's: it isn't waited for.
    runtime.shutdown_background();
    ended
}
