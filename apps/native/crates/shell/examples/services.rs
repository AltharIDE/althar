//! Starts Althar's real runtime with the app's services around it, as the native app does, in a folder of its own:
//! for checking, against the runtime, that the services hear it (attention over a connection of the app's own, the
//! computer online, seals answered with the keyring) and quit with it. It needs Node 24 (`ALTHAR_NODE`) and
//! apps/desktop's runtime bundle.
//!
//! ```sh
//! ALTHAR_NODE=/path/to/node24 cargo run --release -p althar-shell --example services -- /tmp/services-check
//! ```

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use althar_shell::runtime::{FromRuntime, Runtime, RuntimeEvent, RuntimeOptions};
use althar_shell::services::{Services, ServicesOptions};

fn main() {
    let Some(root) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("FOLDER");
        std::process::exit(2);
    };
    let started = Instant::now();
    let profile = root.join("profile");
    let services = Services::start(ServicesOptions::here(
        started,
        "0.0.0",
        Arc::new(move || profile.clone()),
        root.join("logs"),
        root.join("window"),
        false,
    ));
    let options = {
        let root = root.clone();
        move || RuntimeOptions {
            node: None,
            bundle: None,
            program: None,
            profile: root.join("profile"),
            worktrees: root.join("worktrees"),
            chosen_worktrees: None,
            logs: root.join("logs"),
            compile_cache: root.join("compile-cache"),
            app_version: "0.0.0".into(),
            locale: "en".into(),
            language: None,
            accounts: false,
            env: vec![("ALTHAR_FAKE_AGENTS".into(), "1".into())],
        }
    };
    let (runtime, events) = Runtime::start(options).expect("the runtime starts");
    let runtime = Arc::new(runtime);
    services.serve(runtime.clone());
    let (ready, readied) = mpsc::channel();
    {
        let services = services.clone();
        std::thread::spawn(move || {
            while let Ok(event) = events.recv() {
                match &event {
                    RuntimeEvent::Said(FromRuntime::RuntimeReady) => {
                        let _ = ready.send(());
                    }
                    RuntimeEvent::Said(said) => println!("said {said:?}"),
                    other => println!("{other:?}"),
                }
                services.heard(&event);
            }
        });
    }
    readied
        .recv_timeout(Duration::from_secs(60))
        .expect("the runtime is ready");
    println!("ready after {:?}", started.elapsed());
    services.first_screen();
    std::thread::sleep(Duration::from_secs(3));
    println!(
        "waiting {} awake refused {}",
        services.attention().waiting(),
        services.attention().awake_refused()
    );
    let work = services.ask_work(Duration::from_secs(4));
    println!("work {work:?}");
    services.quit(|| {
        let stopped = runtime.stop();
        println!("stopped {stopped:?}");
    });
    println!("--- main.log");
    print!(
        "{}",
        std::fs::read_to_string(root.join("logs").join("main.log")).unwrap_or_default()
    );
}
