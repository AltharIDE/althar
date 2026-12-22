//! Drives attention outside the window on this computer's desktop, as the runtime would: for checking, on a real
//! session bus, that notifications show and say what became of them, that the launcher's count goes out, and that
//! this computer is held awake while work runs, or refused and said. Each line read is a step:
//!
//! ```sh
//! printf 'nudge Althar needs you\nwaiting 3\nworking true\nsleep 2\nstate\n' |
//!   cargo run --release -p althar-shell --example attention -- /tmp/profile
//! ```
//!
//! `nudge TITLE`, `waiting N`, `working true|false`, `test` (Settings' test notification), `state`, `sleep SECONDS`.
//! What the window would be told is printed; main.log is in the profile's `logs` folder.

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;

use althar_contract::HeardAttention;
use althar_shell::attention::notify::NotificationsState;
use althar_shell::attention::{Attention, AttentionHooks};
use althar_shell::diagnostics::logs::MainLog;
use althar_shell::preferences::Preferences;
use serde_json::json;

/// The window, as far as attention tells it: printed.
struct Printed;

impl AttentionHooks for Printed {
    fn focused_workspace(&self) -> Option<String> {
        None
    }
    fn open_thread(&self, workspace: &str, thread_id: &str) {
        println!("open thread {thread_id} on {workspace}");
    }
    fn bring_forward(&self) {
        println!("comes forward");
    }
    fn workspace_name(&self, _workspace_id: &str) -> Option<String> {
        None
    }
    fn working(&self, now: bool) {
        println!("working {now}");
    }
    fn waiting(&self, count: u64) {
        println!("waiting {count}");
    }
    fn badge(&self, count: u64) {
        println!("badge {count}");
    }
    fn notifications(&self, state: &NotificationsState) {
        println!("notifications {:?}", state.notifications);
    }
    fn awake_refused(&self, refused: bool) {
        println!("awake refused {refused}");
    }
}

fn main() {
    let Some(profile) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("PROFILE");
        std::process::exit(2);
    };
    let log = MainLog::open(&profile.join("logs"));
    let held = profile.clone();
    let preferences = Preferences::read(move || held.clone());
    let attention = Attention::start(preferences, Arc::new(Printed), false, log.clone());
    let mut said = 0;
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap_or_default();
        let (step, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
        match step {
            "nudge" => {
                said += 1;
                let nudge = serde_json::from_value::<HeardAttention>(json!({
                    "_tag": "Nudge", "kind": "call", "key": format!("call_{said}"), "title": rest,
                    "body": "Answer it.", "threadId": format!("thr_{said}"),
                }))
                .expect("a nudge");
                attention.heard(&nudge);
            }
            "waiting" => {
                let count: i64 = rest.parse().unwrap_or(0);
                attention.heard(
                    &serde_json::from_value(json!({ "_tag": "Waiting", "count": count }))
                        .expect("waiting"),
                );
            }
            "working" => {
                let working = rest == "true";
                attention.heard(
                    &serde_json::from_value(json!({ "_tag": "Working", "working": working }))
                        .expect("working"),
                );
            }
            "test" => attention.notifications_test(),
            "state" => println!(
                "state notifications={:?} awake_refused={} waiting={}",
                attention.notifications_state().notifications,
                attention.awake_refused(),
                attention.waiting()
            ),
            "sleep" => std::thread::sleep(std::time::Duration::from_secs_f64(
                rest.parse().unwrap_or(1.0),
            )),
            _ => eprintln!("what's {step}?"),
        }
    }
    log.file.flush(std::time::Duration::from_secs(1));
}
