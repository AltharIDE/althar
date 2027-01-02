//! What the kit and the window keep beside GPUI's frame, in statics and the app's globals, each said here with how it stands a part being copied
//! from the last frame, or drawn alone in it (`css::kept`): what fills one as it draws isn't run then. One not listed
//! fails here, to be thought of before a press is lost to it:
//!
//! - told by what is drawn, and emptied for each frame: through `Window::note`, which tells it again for a copy;
//! - set around what is drawn: given by `Provide`, or among what `css::kept` puts back (`Around`);
//! - neither: listed here, with why.
//!
//! A component's own state (`use_keyed_state`) isn't seen from here. One emptied by a frame and filled by parts in it goes
//! through `Window::note` too, as the lists' and the edges' do.

use std::{fs, path::Path};

/// Why a static is none the worse for a part being copied or drawn alone.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
enum Why {
    /// `css::kept`'s `Around` compares it, and puts it back for a part drawn alone.
    Around,
    /// Set and read within one call, or one element's laying out.
    Within,
    /// Written by an event or a model, or set as the app starts, not by drawing.
    Event,
    /// A value worked out once, whatever is drawn.
    Cache,
    /// For the tests, the gallery and the captures, which draw every frame whole.
    Observed,
    /// Kept from frame to frame, never emptied by one.
    Stays,
    /// `css::kept` refuses a part there, in the tests.
    Refused,
    /// Told through `Window::note`.
    Noted,
}
use Why::{Around, Cache, Event, Noted, Observed, Refused, Stays, Within};

const KNOWN: &[(&str, &str, Why)] = &[
    ("kit/src/motion/arrivals.rs", "OPENED", Within),
    // Its own tests'.
    ("kit/src/motion/list_motion.rs", "DRAWN_EACH", Observed),
    ("kit-board/src/card.rs", "BEGAN", Event),
    ("kit-board/src/card.rs", "OWN", Event),
    // The pictures drawn so far, which don't fade in again: one in a part copied was drawn before.
    ("kit-reads/src/lightbox.rs", "HAD", Stays),
    ("kit-reads/src/markdown/long.rs", "WHOLE", Observed),
    ("kit-thread/src/thread_navigator.rs", "READY", Observed),
    ("words/src/clock.rs", "PASSED", Observed),
    ("kit/src/control.rs", "BEGAN_ON", Event),
    ("kit/src/control.rs", "ENDED_ON", Event),
    ("kit/src/control.rs", "FieldsetOff", Around),
    ("kit/src/css/el.rs", "ABOVE", Around),
    ("kit/src/css/el.rs", "CONTAINERS", Stays),
    ("kit/src/css/el.rs", "ROOT", Within),
    ("kit/src/css/reached.rs", "SEEN", Stays),
    ("kit/src/css/resolve.rs", "FRAMES", Cache),
    ("kit/src/primitives/choices.rs", "LIFTS", Cache),
    // Said as a style in them is worked out, once for good: a copy's was, when it was drawn.
    ("kit/src/css/resolve.rs", "ASKED", Stays),
    ("kit/src/css/resolve.rs", "MEASURED", Stays),
    ("kit/src/css/resolve.rs", "STYLES", Cache),
    // What a box measured, told where it is laid out: a copy stands as large as it did.
    ("kit/src/css/room.rs", "Rooms", Stays),
    ("kit/src/css/sticky.rs", "HOLDING", Around),
    ("kit/src/css/tree.rs", "MADE", Stays),
    ("kit/src/css/value.rs", "DEVICE", Within),
    ("kit/src/css/value.rs", "VIEWPORT_READ", Within),
    ("kit/src/editing.rs", "Editing", Stays),
    ("kit/src/files/picker.rs", "INPUTS", Observed),
    ("kit/src/forced.rs", "FORCERS", Observed),
    ("kit/src/half_written.rs", "KEPT", Event),
    // Read as a place is first made, under the block that makes it; what it read then is kept in its own state.
    ("kit/src/motion/arrivals.rs", "OPENED", Within),
    ("kit/src/motion/ended.rs", "WAITING", Observed),
    ("kit/src/motion/mod.rs", "SHUT", Observed),
    ("kit/src/motion/mod.rs", "SHUT_HEARD", Observed),
    // Said once, as what moves starts.
    ("kit/src/motion/mod.rs", "UNDISTURBED", Stays),
    ("kit/src/observe.rs", "ABOVE", Observed),
    ("kit/src/observe.rs", "AMONG", Observed),
    ("kit/src/observe.rs", "AWAITED", Observed),
    ("kit/src/observe.rs", "BY_SCRIPT", Observed),
    ("kit/src/observe.rs", "COPY", Observed),
    ("kit/src/observe.rs", "DOM_STACK", Observed),
    ("kit/src/observe.rs", "ENDLESS", Observed),
    ("kit/src/observe.rs", "FRAMES", Observed),
    ("kit/src/observe.rs", "GLIDE", Observed),
    ("kit/src/observe.rs", "LAST", Observed),
    ("kit/src/observe.rs", "LAYER", Around),
    ("kit/src/observe.rs", "LEFT", Observed),
    ("kit/src/observe.rs", "MADE_UP", Observed),
    ("kit/src/observe.rs", "NAMES", Cache),
    ("kit/src/observe.rs", "RECORDS", Observed),
    ("kit/src/observe.rs", "SAID_X", Observed),
    ("kit/src/observe.rs", "SLIDES", Observed),
    ("kit/src/observe.rs", "SNAPPED", Observed),
    ("kit/src/observe.rs", "SPANS", Observed),
    ("kit/src/observe.rs", "TRAVELS", Observed),
    ("kit/src/observe.rs", "WRITTEN", Observed),
    ("kit/src/primitives/merge_button.rs", "PRESSES", Event),
    ("kit/src/primitives/merge_feel.rs", "PLAYED", Observed),
    ("kit/src/primitives/overlay.rs", "BOUNDARIES", Around),
    ("kit/src/primitives/overlay.rs", "CURRENT", Around),
    ("kit/src/primitives/overlay.rs", "GIVES_BACK", Event),
    ("kit/src/primitives/overlay.rs", "OPENERS", Stays),
    ("kit/src/primitives/provide.rs", "PROVIDED", Around),
    ("kit/src/primitives/provide.rs", "READ", Around),
    ("kit/src/primitives/retheme.rs", "COPIES", Cache),
    ("kit/src/primitives/retheme.rs", "PAGE", Around),
    ("kit/src/primitives/tabbing.rs", "TABBED", Event),
    ("kit/src/text/clamp.rs", "WITHIN", Refused),
    ("kit/src/text/inline.rs", "ASKED", Refused),
    ("kit/src/text/inline.rs", "SAID", Refused),
    ("kit/src/text/inline.rs", "SHAPE", Within),
    ("kit/src/text/selection.rs", "WITHIN", Around),
    ("window/src/data/boards.rs", "BOARDS", Cache),
    ("window/src/data/merges.rs", "SHARED", Stays),
    ("window/src/data/models.rs", "SHARED", Stays),
    (
        "window/src/features/canvases/artifacts_view.rs",
        "LEFT",
        Event,
    ),
    ("window/src/features/canvases/model.rs", "SHOWN", Event),
    ("window/src/features/canvases/opening.rs", "ASKED", Event),
    (
        "window/src/features/canvases/opening.rs",
        "LISTENERS",
        Event,
    ),
    ("window/src/features/finder/matching.rs", "PREPARED", Cache),
    (
        "window/src/features/finder/reveal_search.rs",
        "LISTENERS",
        Event,
    ),
    (
        "window/src/features/finder/reveal_search.rs",
        "WANTED",
        Event,
    ),
    (
        "window/src/features/settings/appearance_view.rs",
        "PICTURES",
        Cache,
    ),
    ("window/src/features/task/away.rs", "PUT_ASIDE", Event),
    ("window/src/features/task/chosen_faces.rs", "CHOSEN", Event),
    ("window/src/model.rs", "HELD", Event),
    ("window/src/model.rs", "MOVED", Event),
    ("window/src/model.rs", "TICKED", Event),
    (
        "window/src/shared/computers/worker_updates.rs",
        "SHARED",
        Stays,
    ),
    // Which place each window is on: said by the window's own view, whenever that changes.
    ("window/src/shared/window/evenness.rs", "ON", Stays),
    ("window/src/shared/models/model_names.rs", "MADE", Cache),
    ("window/src/views/chrome.rs", "ASKED", Observed),
    ("window/src/views/chrome.rs", "MAXIMIZED", Observed),
    // Globals, by their type.
    ("kit-chrome/src/window_drag.rs", "BarDoubleClick", Event),
    ("kit-coordinator/src/task_card.rs", "GrownCards", Observed),
    ("kit-reads/src/markdown/diagram.rs", "Diagrams", Cache),
    ("kit-thread/src/virtual_blocks.rs", "Memories", Stays),
    ("kit/src/code/syntax.rs", "Syntax", Cache),
    ("kit/src/css/el.rs", "Environment", Observed),
    ("kit/src/css/gradient.rs", "Drawn", Cache),
    ("kit/src/css/titled.rs", "Titles", Event),
    ("kit/src/engine.rs", "EngineComing", Event),
    ("kit/src/files/picker.rs", "FilesPicked", Observed),
    ("kit/src/foundations/light/mod.rs", "Grains", Cache),
    ("kit/src/foundations/picture.rs", "Drawn", Cache),
    ("kit/src/foundations/picture.rs", "Read", Cache),
    // The scale each picture was last drawn at, told as it is painted: one copied stands at the scale it did.
    ("kit/src/foundations/picture.rs", "Scales", Stays),
    ("kit/src/links.rs", "OpenedBy", Event),
    ("kit/src/links.rs", "OutsideBy", Event),
    ("kit/src/motion/arrive.rs", "Openings", Event),
    ("kit/src/motion/named.rs", "Names", Noted),
    ("kit/src/primitives/filtered.rs", "Kept", Cache),
    ("kit/src/primitives/hover_card.rs", "PressedFocus", Event),
    ("kit/src/primitives/hover_card.rs", "Showing", Event),
    // A card takes where its Merge is and keeps it itself: a Merge copied stands where it stood, and one moved is drawn anew.
    ("kit/src/primitives/merge_button.rs", "Drawn", Stays),
    ("kit/src/primitives/merge_feel.rs", "Spell", Event),
    ("kit/src/primitives/overlay.rs", "Layers", Stays),
    ("kit/src/primitives/overlay.rs", "Overlays", Stays),
    ("kit/src/primitives/tabbing.rs", "AreaBound", Stays),
    ("kit/src/primitives/tabbing.rs", "Bound", Stays),
    ("kit/src/primitives/tabbing.rs", "Heard", Stays),
    ("kit/src/primitives/side_panel.rs", "OPENED", Event),
    ("kit/src/spelling.rs", "Checker", Event),
    ("kit/src/theme.rs", "Over", Event),
    ("kit/src/theme.rs", "Shown", Event),
    ("kit/src/theme.rs", "Theme", Event),
    ("window/src/features/browser/host.rs", "Host", Event),
    ("window/src/features/canvases/model.rs", "SHOWN", Event),
    ("window/src/features/foot/view.rs", "Feet", Stays),
    (
        "window/src/features/workspaces/behind_view.rs",
        "Updates",
        Cache,
    ),
    ("window/src/shared/code/kept_lines.rs", "LINES", Cache),
    ("window/src/shared/code/view.rs", "EditorsElsewhere", Event),
    ("window/src/shared/computer.rs", "Host", Event),
    ("window/src/shared/dictation/mod.rs", "Host", Event),
    ("window/src/views/mod.rs", "KeptHost", Event),
    ("window/src/views/mod.rs", "SharedPreferences", Event),
    ("window/src/views/opens.rs", "Shows", Stays),
    ("window/src/views/undisturbed.rs", "ANSWERED", Event),
    ("window/src/views/undisturbed.rs", "WAITING", Event),
];

/// The statics in `thread_local!` in `text`, by name, and the types that are the app's globals.
fn statics(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for block in text.split("thread_local! {").skip(1) {
        let end = block.find("\n}").unwrap_or(block.len());
        found.extend((block[..end].lines()).filter_map(|line| {
            let named = line
                .trim()
                .trim_start_matches("pub(super) ")
                .trim_start_matches("pub ");
            let name = named.strip_prefix("static ")?.split(':').next()?;
            Some(name.to_owned())
        }));
    }
    found.extend((text.lines()).filter_map(|line| {
        let of = line.strip_prefix("impl ")?.split_once("Global for ")?.1;
        Some(of.split([' ', '<']).next()?.to_owned())
    }));
    found.extend((text.split("noted::<").skip(1)).filter_map(|of| {
        let name = of.split([',', '>']).next()?;
        name.chars()
            .all(char::is_alphanumeric)
            .then(|| name.to_owned())
    }));
    found
}

fn files(folder: &Path, each: &mut dyn FnMut(&Path)) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => files(&path, each),
            false if path.extension().is_some_and(|kind| kind == "rs") => each(&path),
            false => {}
        }
    }
}

#[test]
fn everything_kept_beside_the_frame_says_how_it_stands_a_part_copied() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = Vec::new();
    for entry in fs::read_dir(crates).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if !["kit", "window", "words"].contains(&name.as_str()) && !name.starts_with("kit-") {
            continue;
        }
        files(&crates.join(&name).join("src"), &mut |path| {
            let file = (path.strip_prefix(crates).unwrap().to_str().unwrap()).replace('\\', "/");
            for name in statics(&fs::read_to_string(path).unwrap()) {
                found.push((file.clone(), name));
            }
        });
    }
    found.sort();
    found.dedup();
    let known = |file: &str, name: &str| KNOWN.iter().any(|one| (one.0, one.1) == (file, name));
    let new: Vec<_> = (found.iter())
        .filter(|(file, name)| !known(file, name))
        .collect();
    assert!(
        new.is_empty(),
        "filled as something is drawn, it is forgotten where that is copied: see this file's top. {new:#?}"
    );
    let gone: Vec<_> = (KNOWN.iter())
        .filter(|(file, name, _)| !found.iter().any(|one| (&*one.0, &*one.1) == (*file, *name)))
        .collect();
    assert!(gone.is_empty(), "listed and not there: {gone:#?}");
}
