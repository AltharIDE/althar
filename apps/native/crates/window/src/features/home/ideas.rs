//! Ideas of what to ask on the home, over its composer: each the end of "Ask Althar to …" (the kit's Ideas), from the
//! pool of the place picked for what is asked. With no project, this computer itself, its files, a bit of code,
//! something to learn, write or sort out; in a project, its code, its tests, its build, its issues and pull requests.

use althar_words::words;

use crate::shared::words::{Platform, device, platform};

/// With a project: its code, its tests, its build, its issues and pull requests.
pub fn in_a_project() -> &'static [&'static str] {
    words().app.projects.ideas.in_a_project
}

/// The ideas with no project, for the system Althar runs on, said of this computer as it names it.
pub fn on_this_computer() -> Vec<String> {
    let node_name = match platform() {
        Platform::Mac => "darwin",
        Platform::Windows => "win32",
        Platform::Linux => "linux",
    };
    words()
        .app
        .projects
        .ideas
        .on_this_computer(node_name, device().this)
}

/// The idea as it is put in the composer: a sentence of its own.
pub fn as_asked(idea: &str) -> String {
    let mut letters = idea.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}
