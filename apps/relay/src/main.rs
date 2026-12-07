//! `althar-relay --config <file>`: one relay node. `--check` reads the configuration and every file it names, then
//! exits. `SIGTERM` or `SIGINT` drains the node; a second one stops it at once.

use std::{io::IsTerminal, path::PathBuf, process::ExitCode, sync::Arc};

use althar_relay::{
    config::{Config, LogFormat},
    node::{self, Listeners},
    time::SystemClock,
};
use tracing::{Level, error};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

const USAGE: &str = "Usage: althar-relay [--check] --config <file>\n       althar-relay --version";

fn main() -> ExitCode {
    let mut check = false;
    let mut path = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check = true,
            "--config" => path = args.next().map(PathBuf::from),
            "--version" => {
                println!("althar-relay {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("althar-relay: unknown argument {other:?}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(path) = path else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(problem) => {
            eprintln!("althar-relay: {}: {problem}", path.display());
            return ExitCode::from(2);
        }
    };
    logging(&config);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(problem) => {
            eprintln!("althar-relay: couldn't start the runtime: {problem}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(run(config, check))
}

/// JSON lines on stdout in production, plain text for a terminal; the libraries' own chatter only when it warns.
fn logging(config: &Config) {
    let filter = Targets::new()
        .with_default(config.log.level)
        .with_target("h2", Level::WARN)
        .with_target("hyper", Level::WARN)
        .with_target("rustls", Level::WARN)
        .with_target("tokio_rustls", Level::WARN);
    let registry = tracing_subscriber::registry().with(filter);
    let _ = match config.log.format {
        LogFormat::Json => registry
            .with(
                tracing_subscriber::fmt::layer()
                    .json()
                    .flatten_event(true)
                    .with_current_span(false)
                    .with_span_list(false)
                    .with_writer(std::io::stdout),
            )
            .try_init(),
        LogFormat::Text => registry
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(std::io::stdout().is_terminal())
                    .with_writer(std::io::stdout),
            )
            .try_init(),
    };
}

async fn run(config: Config, check: bool) -> ExitCode {
    let node = match node::prepare(config, Arc::new(SystemClock)) {
        Ok(node) => node,
        Err(problem) => {
            error!(%problem, "can't start");
            eprintln!("althar-relay: {problem}");
            return ExitCode::from(2);
        }
    };
    if check {
        println!("althar-relay: the configuration and every file it names are usable");
        return ExitCode::SUCCESS;
    }
    // Heard from before the node starts: a signal that comes as it does drains it, rather than ending the process.
    let mut signals = Signals::new();
    let listeners = match Listeners::bind(&node.config).await {
        Ok(listeners) => listeners,
        Err(problem) => {
            error!(%problem, "can't start");
            return ExitCode::FAILURE;
        }
    };
    let running = node::start(node, listeners);
    let node = running.node().clone();
    tokio::spawn(async move {
        signals.next().await;
        node.lifecycle.request_drain();
        signals.next().await;
        node.stop.cancel();
    });
    running.stopped().await;
    ExitCode::SUCCESS
}

/// `SIGTERM` and `SIGINT`, each heard from when this is made.
#[cfg(unix)]
struct Signals(Option<[tokio::signal::unix::Signal; 2]>);

#[cfg(unix)]
impl Signals {
    fn new() -> Self {
        use tokio::signal::unix::{SignalKind, signal};
        match (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
        ) {
            (Ok(terminate), Ok(interrupt)) => Self(Some([terminate, interrupt])),
            // Without signal handlers the node can only be stopped by its process ending; it runs on.
            _ => Self(None),
        }
    }

    /// Resolves on the next `SIGTERM` or `SIGINT`, or the first since it was made.
    async fn next(&mut self) {
        let Some([terminate, interrupt]) = &mut self.0 else {
            return std::future::pending().await;
        };
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
    }
}

/// Ctrl-C.
#[cfg(not(unix))]
struct Signals;

#[cfg(not(unix))]
impl Signals {
    fn new() -> Self {
        Self
    }

    /// Resolves on the next Ctrl-C.
    async fn next(&mut self) {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}
