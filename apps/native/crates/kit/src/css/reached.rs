//! What a run draws of the style modules, for the parity ledger (`conformance/ledger/parity.ts`): with `ALTHAR_REACHED`
//! naming a file, each class of each module is written there once by each process, the first time something is drawn
//! with it. Only the builds the specs and the gallery drive have it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::LazyLock;

static FILE: LazyLock<Option<PathBuf>> =
    LazyLock::new(|| std::env::var_os("ALTHAR_REACHED").map(PathBuf::from));

thread_local! {
    static SEEN: RefCell<HashSet<(&'static str, &'static str)>> = RefCell::default();
}

/// `class` of the module at `path` is drawn.
pub(super) fn drawn(path: &'static str, class: &'static str) {
    let Some(file) = FILE.as_ref() else { return };
    if SEEN.with(|seen| !seen.borrow_mut().insert((path, class))) {
        return;
    }
    // One write a line, so lines of several processes never mix.
    let line = format!("{path}\t{class}\n");
    let opened = OpenOptions::new().create(true).append(true).open(file);
    if let Err(error) = opened.and_then(|mut file| file.write_all(line.as_bytes())) {
        panic!("ALTHAR_REACHED can't be written: {error}");
    }
}
