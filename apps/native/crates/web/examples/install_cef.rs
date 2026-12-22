//! Fetches CEF as the app does the first time a page opens: `cargo run --release -p althar-web --example install_cef
//! -- <data folder>`, from `ALTHAR_CEF_CDN` where that is set, as the app does. It prints each state the window would
//! show, and where CEF was unpacked.

use althar_web::install::{CDN, Installer, State, this_pin, url_of};

fn main() {
    let data = std::env::args().nth(1).expect("the data folder");
    let pin = this_pin().expect("a platform CEF builds for").clone();
    let cdn = std::env::var("ALTHAR_CEF_CDN").unwrap_or_else(|_| CDN.to_owned());
    let agent = althar_shell::net::agent_for(&url_of(&cdn, &pin), None);
    let installer = Installer {
        data: data.into(),
        pin,
        cdn,
        agent,
    };
    let mut last = String::new();
    let done = installer.install(&mut |state| {
        let line = match &state {
            State::Downloading { got, total } => {
                format!("downloading {}%", got * 100 / total.max(&1))
            }
            other => format!("{other:?}"),
        };
        if line != last {
            println!("{line}");
            last = line;
        }
    });
    println!("{done:?}");
}
