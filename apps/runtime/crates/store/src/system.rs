//! This system's paths, as the TypeScript's `node:path` reads them.

use althar_rules::paths::Paths;

/// This system's paths; none of what is asked of them reads the folder the process works in.
pub fn paths() -> Paths {
    if cfg!(windows) {
        Paths::windows("", Vec::new())
    } else {
        Paths::posix("/")
    }
}
