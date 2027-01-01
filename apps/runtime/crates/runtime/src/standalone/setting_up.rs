//! `althar-host worker …` (apps/host/src/worker.ts): a worker's own setup, run by the release it was given.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use althar_rt_host::worker::{Failed, Out, Worker, run as run_worker};
use althar_web::Web;

/// The release a program runs from: the folder above the one it is in, as every release is laid out.
pub fn running() -> std::io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    let release = program.parent().and_then(|folder| folder.parent());
    Ok(release.unwrap_or(&program).to_owned())
}

/// Says it as it is, a line's end and all. Nobody there to read it is no failure of the command's.
fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

fn done(args: &[String]) -> Result<u8, Failed> {
    let runtime = crate::threads::threads()?;
    let ended = runtime.block_on(async {
        let web = Web::new(super::proxies());
        let worker = Worker::here(running()?, super::version(), web, Out::new(say))?;
        Ok(run_worker(&worker, args).await)
    });
    // What still runs is nobody's: it isn't waited for.
    runtime.shutdown_background();
    ended
}

pub fn run(args: &[String]) -> ExitCode {
    match done(args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => super::failed(&error.message, 1),
    }
}
