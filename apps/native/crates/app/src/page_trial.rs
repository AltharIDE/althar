//! A page tried as the app opens one: `--althar-trial-page <folder>` downloads the engine into that folder as the app does the
//! first time a page opens, starts the helper that lies beside this very app, has it draw a page, and ends: 0 where the
//! page was drawn, else 1 and what went wrong. What the package's check asks of an app as a person has it
//! (`scripts/package/smoke.ts`), in which nothing else can be told to open one. It reads and writes nothing outside the folder.

use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use althar_web::install::State;
use althar_web::process::Launch;
use althar_web::protocol::Purpose;
use althar_web::web::{Opening, PageEvent, Web};

const ASKED: &str = "--althar-trial-page";

/// How long the page has to be drawn, once the engine is there: the first start of one is the system's to look through.
const LONGEST: Duration = Duration::from_secs(120);

/// The page's ground, as its frame has it: blue, green, red.
const GROUND: [u8; 3] = [0x35, 0x8a, 0x1c];
const PAGE: &str = "data:text/html,<body style='margin:0;background:%231c8a35'>";

/// The folder of a page's trial, where this launch is one.
pub fn asked() -> Option<PathBuf> {
    asked_in(althar_shell::arguments().into_iter().skip(1))
}

fn asked_in(mut args: impl Iterator<Item = String>) -> Option<PathBuf> {
    args.next()
        .filter(|first| first == ASKED)
        .and_then(|_| args.next())
        .map(PathBuf::from)
}

/// Tries, and ends the process.
pub fn run(folder: &Path) -> ! {
    match draws(folder) {
        Ok(()) => {
            println!("Althar's own helper drew a page");
            exit(0);
        }
        Err(why) => {
            eprintln!("No page was drawn: {why}");
            exit(1);
        }
    }
}

fn draws(folder: &Path) -> Result<(), String> {
    let installer =
        crate::pages::installer(folder).ok_or("there is no engine for this computer")?;
    let mut unpacking = false;
    let engine = installer
        .install(&mut |state| {
            if matches!(state, State::Unpacking { .. }) && !std::mem::replace(&mut unpacking, true)
            {
                println!("The engine is here, and is unpacked");
            }
        })
        .map_err(|why| format!("the engine didn't come: {why:?}"))?;
    let program = Launch::beside_this(PathBuf::new(), PathBuf::new()).program;
    println!("The helper is {}", program.display());
    let cache = folder.join("web").join("cache");
    let web = Web::new(program, cache, std::process::id().to_string());
    web.on_exit(|exited| eprintln!("The helper ended: {exited:?}"));
    web.set_cef(engine);
    let (tell, events) = mpsc::channel();
    let opening = Opening {
        url: PAGE.into(),
        width: 200,
        height: 100,
        scale: 1.0,
        purpose: Purpose::Beside,
        profile: Some("trial".into()),
        listening: vec![],
        allowed: vec![],
    };
    web.open(opening, move |event| {
        let _ = tell.send(event);
    })
    .map_err(|why| format!("{why:?}"))?;
    let drawn = is_drawn(&events, Instant::now() + LONGEST);
    web.stop_now();
    drawn
}

/// Waits for the page's own ground: its first frame may be blank.
fn is_drawn(events: &mpsc::Receiver<PageEvent>, until: Instant) -> Result<(), String> {
    let mut frames = 0;
    loop {
        match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(PageEvent::Frame { pixels, .. }) => {
                frames += 1;
                if pixels.get(..3) == Some(&GROUND[..]) {
                    return Ok(());
                }
            }
            Ok(PageEvent::Gone) => return Err("the helper went before it drew".into()),
            Ok(_) => {}
            Err(_) => {
                return Err(format!(
                    "{frames} frames came in {} seconds, none of them the page",
                    LONGEST.as_secs()
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked_with(args: &[&str]) -> Option<PathBuf> {
        asked_in(args.iter().map(|one| (*one).to_owned()))
    }

    #[test]
    fn a_page_is_tried_in_the_folder_named_and_only_where_asked_first() {
        assert_eq!(asked_with(&[ASKED, "/tried"]), Some("/tried".into()));
        assert_eq!(asked_with(&[ASKED]), None);
        assert_eq!(asked_with(&["althar://open", ASKED, "/tried"]), None);
    }

    #[test]
    fn a_blank_frame_is_no_page_and_the_ground_is_one() {
        let frame = |of: [u8; 4]| PageEvent::Frame {
            width: 1,
            height: 1,
            pixels: std::sync::Arc::new(of.to_vec()),
        };
        let (tell, events) = mpsc::channel();
        let soon = Instant::now() + Duration::from_secs(5);
        let [b, g, r] = GROUND;
        for of in [[255; 4], [b, g, r, 255]] {
            tell.send(frame(of)).expect("it listens");
        }
        assert_eq!(is_drawn(&events, soon), Ok(()));
        tell.send(frame([255; 4])).expect("it listens");
        tell.send(PageEvent::Gone).expect("it listens");
        assert!(is_drawn(&events, soon).is_err());
    }
}
