//! The runtime as the app starts it: `althar-runtime`, with its end of a socket pair on fd 3 and the profile in its
//! environment (docs/plans/native/runtime.md, 1.3). It stops when the app says so, or is gone.

use std::process::ExitCode;
use std::time::Instant;

use althar_kit::background::{Background, Scope};
use althar_protocol::pipe::pipe;
use althar_runtime::environment::{Environment, given_back};
use althar_runtime::ground::Ground;
use althar_runtime::host::{Ending, STOPS_WITHIN, run};
use althar_runtime::{log, parent};

/// Threads that answer: they only pass on what others work out, so few do whatever the computer has.
const ANSWERING: (usize, usize) = (2, 4);
/// Threads for what blocks: opening the store, and the places `Cpu` has, with some to spare. They go when idle.
const BLOCKING: usize = 8;

/// The stack each of its threads may use, as a program's first thread has on Linux. A tool that starts a task is polled
/// from the server down to git in one go, over a hundred calls deep, and went past the 2 MB a thread has otherwise in a
/// build without optimizations. Only what a thread has used takes memory.
const STACK: usize = 8 * 1024 * 1024;

fn main() -> ExitCode {
    let began = Instant::now();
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
    let environment = Environment::read(|name| std::env::var_os(name))?;
    let ground = Ground::read(|name| std::env::var_os(name))?;
    log::to_stdout();

    let cores = std::thread::available_parallelism().map_or(ANSWERING.0, usize::from);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(cores.clamp(ANSWERING.0, ANSWERING.1))
        .max_blocking_threads(BLOCKING)
        .thread_name("althar-runtime")
        .thread_stack_size(STACK)
        .enable_all()
        .build()?;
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
        let ending = run(environment, ground, pipe, began).await;
        control.flushed().await;
        Ok::<_, parent::NoParent>(ending)
    })?;
    // What still runs is nobody's: it isn't waited for.
    runtime.shutdown_background();
    Ok(ending)
}
