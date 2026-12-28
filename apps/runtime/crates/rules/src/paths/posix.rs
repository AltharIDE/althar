//! Node's `path.posix`.

use super::normalized;
use crate::js;

fn is_separator(c: char) -> bool {
    c == '/'
}

pub fn resolve(parts: &[&str], cwd: &str) -> String {
    let mut path = String::new();
    let mut absolute = false;
    for part in parts.iter().rev().chain([&cwd]) {
        if absolute {
            break;
        }
        if part.is_empty() {
            continue;
        }
        path = format!("{part}/{path}");
        absolute = part.starts_with('/');
    }
    let path = normalized(&path, !absolute, "/", is_separator);
    if absolute {
        format!("/{path}")
    } else if path.is_empty() {
        ".".to_owned()
    } else {
        path
    }
}

pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut inner = normalized(path, !absolute, "/", is_separator);
    if inner.is_empty() {
        return match (absolute, trailing) {
            (true, _) => "/",
            (false, true) => "./",
            (false, false) => ".",
        }
        .to_owned();
    }
    if trailing {
        inner.push('/');
    }
    if absolute { format!("/{inner}") } else { inner }
}

pub fn join(parts: &[&str]) -> String {
    let given: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    normalize(&given.join("/"))
}

pub fn relative(from: &str, to: &str, cwd: &str) -> String {
    if from == to {
        return String::new();
    }
    let (from, to) = (resolve(&[from], cwd), resolve(&[to], cwd));
    if from == to {
        return String::new();
    }
    // Both are absolute and worked out, so what they share is whole parts: Node counts it by the character.
    let parts = |path: &str| -> Vec<String> {
        js::from(path, 1)
            .split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (from, to) = (parts(&from), parts(&to));
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    std::iter::repeat_n("..", from.len() - shared)
        .chain(js::rest(&to, shared).iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("/")
}

pub fn dirname(path: &str) -> &str {
    if path.is_empty() {
        return ".";
    }
    let rooted = path.starts_with('/');
    // The last separator before the last part, but for the one at the start.
    let inner = path.trim_end_matches('/');
    let end = inner.rfind('/').filter(|at| *at >= 1);
    // What is left of `/a` or `/` is the root, and of `//a` the two at its start.
    match end {
        None => {
            if rooted {
                "/"
            } else {
                "."
            }
        }
        Some(1) if rooted => "//",
        Some(at) => js::slice(path, 0, at),
    }
}

pub fn basename(path: &str) -> &str {
    js::after_last(path.trim_end_matches('/'), '/')
}
