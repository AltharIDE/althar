//! A launch that stops with the person's words still owed, for the TypeScript to give again what the Rust left
//! (`apps/runtime/compare/switch.test.ts`).
//!
//!   owe <database> <project> <thread> <input>

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use althar_domain::MovePolicy;
use althar_kit::background::{Background, Scope};
use althar_kit::clock::{Clock as _, SystemClock};
use althar_record::{Ledger, Making, Options, Store, WriteError};
use althar_rt_store::Launch;
use althar_rt_store::follow_ups::{End, FollowUps, PersonSaid};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [database, project, thread, input] = arguments.as_slice() else {
        eprintln!("usage: owe <database> <project> <thread> <input>");
        return ExitCode::from(2);
    };
    let said = PersonSaid {
        thread_id: thread.clone(),
        input_id: input.clone(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime to owe on");
    match runtime.block_on(owe(PathBuf::from(database), project.clone(), said)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn owe(
    database: PathBuf,
    project: String,
    said: PersonSaid,
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::open(Options::file(database))?;
    let making = Making::new(
        Arc::new(|| SystemClock.now_millis()),
        MovePolicy::refusing(),
    );
    let ledger = Ledger::new(store, making, || {});
    let launch = Launch::begin(&ledger, "0.0.0-test", "Host").await?;
    let (background, scope) = (Background::new(SystemClock::shared()), Scope::new());
    let follow_ups = FollowUps::new(ledger.clone(), background, scope.child(), launch.id);
    let owed = ledger.write::<_, WriteError>(None, move |writing| {
        follow_ups.owe(writing, &project, End::PersonSaid(said))
    });
    // Let go of ungiven, as where the runtime stops before it is.
    drop(owed.await?);
    scope.close().await;
    Ok(())
}
