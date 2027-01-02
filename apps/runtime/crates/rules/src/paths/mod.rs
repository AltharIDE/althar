//! Paths as Node's `path.posix` and `path.win32` work them out, function by function, whichever computer this runs on:
//! the rules name the places an agent names, and a reason says the path as the TypeScript would.
//!
//! `Paths` is one or the other, with what `path.resolve` asks of the process: the folder it works in, and on Windows
//! each drive's own.

mod posix;
mod win32;

/// How a system reads a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    windows: bool,
    /// `process.cwd()`.
    cwd: String,
    /// Windows's folder for each drive (`=C:` in the environment), by its drive as the environment names it.
    drives: Vec<(String, String)>,
}

impl Paths {
    /// A POSIX system's, for a process that works in `cwd`.
    pub fn posix(cwd: impl Into<String>) -> Self {
        Self {
            windows: false,
            cwd: cwd.into(),
            drives: Vec::new(),
        }
    }

    /// Windows's, for a process that works in `cwd`, with each drive's own folder where one was set.
    pub fn windows(cwd: impl Into<String>, drives: Vec<(String, String)>) -> Self {
        Self {
            windows: true,
            cwd: cwd.into(),
            drives,
        }
    }

    /// What stands between a path's parts.
    pub fn separator(&self) -> &'static str {
        if self.windows { "\\" } else { "/" }
    }

    /// `path.resolve(...parts)`.
    pub fn resolve(&self, parts: &[&str]) -> String {
        if self.windows {
            win32::resolve(parts, &self.cwd, &self.drives)
        } else {
            posix::resolve(parts, &self.cwd)
        }
    }

    /// `path.join(...parts)`.
    pub fn join(&self, parts: &[&str]) -> String {
        if self.windows {
            win32::join(parts)
        } else {
            posix::join(parts)
        }
    }

    /// `path.relative(from, to)`.
    pub fn relative(&self, from: &str, to: &str) -> String {
        if self.windows {
            win32::relative(from, to, &self.cwd, &self.drives)
        } else {
            posix::relative(from, to, &self.cwd)
        }
    }

    /// `path.dirname(path)`.
    pub fn dirname<'a>(&self, path: &'a str) -> &'a str {
        if self.windows {
            win32::dirname(path)
        } else {
            posix::dirname(path)
        }
    }

    /// `path.basename(path)`.
    pub fn basename<'a>(&self, path: &'a str) -> &'a str {
        if self.windows {
            win32::basename(path)
        } else {
            posix::basename(path)
        }
    }

    /// `path.isAbsolute(path)`.
    pub fn is_absolute(&self, path: &str) -> bool {
        if self.windows {
            win32::is_absolute(path)
        } else {
            path.starts_with('/')
        }
    }

    /// `path.parse(path).root`.
    pub fn root<'a>(&self, path: &'a str) -> &'a str {
        if self.windows {
            win32::root(path)
        } else if path.starts_with('/') {
            "/"
        } else {
            ""
        }
    }
}

/// `path.posix.normalize(path)`, which the rules ask for on every system.
pub fn normalize_posix(path: &str) -> String {
    posix::normalize(path)
}

/// Node's `normalizeString`: a path's parts after its root, with `.` and `..` worked out and `separator` between them.
fn normalized(
    path: &str,
    above_root: bool,
    separator: &str,
    is_separator: fn(char) -> bool,
) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(is_separator) {
        match part {
            "" | "." => {}
            ".." => match parts.last() {
                Some(&"..") | None => {
                    if above_root {
                        parts.push("..");
                    }
                }
                Some(_) => {
                    parts.pop();
                }
            },
            part => parts.push(part),
        }
    }
    parts.join(separator)
}
