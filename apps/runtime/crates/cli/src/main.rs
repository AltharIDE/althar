//! `althar`, as the person runs it in a terminal (apps/cli/src/main.ts).

mod attachment;
mod failure;
mod lines;
mod local;
mod terminal;

use std::io::Write as _;
use std::process::ExitCode;

use failure::Failure;
use terminal::Output;

/// Over once the person, or what runs this, asks it to stop: Ctrl-C, and on Unix a request to end.
async fn told_to_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut ending) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = ending.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// Says why it failed, and with what it ends.
fn fails(words: &str, code: u8) -> u8 {
    let _ = writeln!(std::io::stderr(), "{words}");
    code
}

/// A terminal on a workspace, or what one says of itself. Told to stop, it lets go of the workspace, whose work goes on.
async fn attached(args: &[String]) -> u8 {
    let options = match attachment::options::parse(args) {
        Ok(options) => options,
        Err(failure) => {
            return fails(
                &format!(
                    "{}\n\n{}",
                    failure.words(),
                    attachment::options::ATTACH_USAGE
                ),
                2,
            );
        }
    };
    let out = Output::default();
    let ran = tokio::select! {
        biased;
        () = told_to_stop() => Ok(()),
        ran = attachment::run(options, tokio::io::stdin(), &out) => ran,
    };
    match ran {
        Ok(()) => 0,
        Err(failure) => fails(&failure.words(), 1),
    }
}

async fn run(args: &[String]) -> u8 {
    match args.first().map(String::as_str) {
        Some("attach" | "inspect") => attached(args).await,
        // The workers' commands come next (docs/plans/native/runtime.md).
        Some("workers") => fails(
            &Failure::said("This Althar command isn’t in Rust yet.").words(),
            1,
        ),
        _ => match local::run(args).await {
            Ok(()) => 0,
            Err((words, code)) => fails(&words, code),
        },
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = (std::env::args_os().skip(1))
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let made = althar_runtime::threads::threads();
    let runtime = match made {
        Ok(runtime) => runtime,
        Err(error) => return fails(&error.to_string(), 1).into(),
    };
    let code = runtime.block_on(run(&args));
    // A read of the terminal under way holds a thread until a line comes: nothing waits for it.
    runtime.shutdown_background();
    ExitCode::from(code)
}
