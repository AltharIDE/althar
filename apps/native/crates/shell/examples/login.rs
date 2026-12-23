//! Turns opening at login on or off, as the app does for the person's switch, or says whether the system has it on: for
//! `scripts/moves/login.ts`, which checks it against the system itself.
//!
//! ```sh
//! cargo run --release -p althar-shell --example login -- on|off|says
//! ```

use althar_shell::preferences::login::{start_at_login, starts_at_login};

fn main() {
    let asked = std::env::args().nth(1).unwrap_or_default();
    let done = match asked.as_str() {
        "on" => start_at_login(true, true),
        "off" => start_at_login(false, true),
        "says" => Ok(()),
        _ => {
            eprintln!("on|off|says");
            std::process::exit(2);
        }
    };
    if let Err(why) = done {
        eprintln!("{why}");
        std::process::exit(1);
    }
    println!("{}", if starts_at_login() { "on" } else { "off" });
}
