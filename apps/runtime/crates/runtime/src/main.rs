//! The runtime as the app starts it: `althar-runtime`, with its end of a socket pair on fd 3 and the profile in its
//! environment (docs/plans/native/runtime.md, 1.3). It stops when the app says so, or is gone. Started with a command, it is
//! the workspace on a server instead (`althar_runtime::standalone`).

use std::panic::AssertUnwindSafe;
use std::process::ExitCode;
use std::time::Instant;

use althar_kit::background::{Background, Scope};
use althar_protocol::pipe::pipe;
use althar_runtime::environment::{Environment, given_back};
use althar_runtime::ground::Ground;
use althar_runtime::host::{Ending, STOPS_WITHIN, run};
use althar_runtime::threads::threads;
use althar_runtime::{crashes, log, parent};
use althar_web::Proxies;
use futures_util::FutureExt as _;

fn main() -> ExitCode {
    let began = Instant::now();
    // Started with a command, it is a workspace's own, on a server.
    let asked: Vec<String> = (std::env::args_os().skip(1))
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    if !asked.is_empty() {
        return althar_runtime::standalone::main(asked);
    }
    match started(began) {
        Ok(Ending::Stopped) => ExitCode::SUCCESS,
        Ok(Ending::Failed(error)) => failed(&error),
        Err(error) => failed(&*error),
    }
}

/// What the app hears of a start it has no screen for: the program gone, and why on stderr, which it keeps.
fn failed(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("{error}");
    ExitCode::FAILURE
}

fn started(began: Instant) -> Result<Ending, Box<dyn std::error::Error>> {
    let said = |name: &str| std::env::var(name).ok();
    let (by, given) = (said("ALTHAR_PARENT"), said("ALTHAR_GIVE_BACK"));
    // The proxy the app found in the computer's settings, for the runtime's own requests: read before what it starts is given
    // the person's own back.
    let proxies = Proxies::of(said);
    let mut changes = vec![
        ("ALTHAR_PARENT".to_owned(), None),
        ("ALTHAR_GIVE_BACK".to_owned(), None),
    ];
    changes.extend(given_back(given.as_deref()));
    for (name, value) in changes {
        // SAFETY: no other thread runs yet, so none reads the environment while it changes. What the app said is taken
        // out as it is read, so nothing the runtime starts inherits it.
        unsafe {
            match value {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
    parent::started_by_app(by.as_deref())?;
    let taken = parent::take()?;
    let environment = Environment {
        proxies,
        ..Environment::read(|name| std::env::var_os(name))?
    };
    let ground = Ground::read(|name| std::env::var_os(name))?;
    log::to_stdout();

    let runtime = threads()?;
    let ending = runtime.block_on(async {
        let (reader, writer) = tokio::io::split(parent::open(taken)?);
        let (pipe, moving) = pipe(reader, writer);
        let scope = Scope::new();
        let control = pipe.control.clone();
        let background = Background::process();
        background.run("Pipe.move", &scope, move |_| moving);
        background.run("Pipe.gone", &scope, move |_| async move {
            control.gone().await;
            // One that hangs as it stops would hold the profile, and the next Althar couldn't open it.
            tokio::time::sleep(STOPS_WITHIN).await;
            eprintln!("The app is gone, and the runtime didn't stop in {STOPS_WITHIN:?}");
            std::process::exit(1);
        });
        let control = pipe.control.clone();
        crashes::watch(control.clone());
        let running = AssertUnwindSafe(run(environment, ground, pipe, began));
        let ending = running.catch_unwind().await;
        let ending = ending.map_err(|_| "The runtime panicked")?;
        control.flushed().await;
        Ok::<_, Box<dyn std::error::Error>>(ending)
    })?;
    // What still runs is nobody's: it isn't waited for.
    runtime.shutdown_background();
    Ok(ending)
}
