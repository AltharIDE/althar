//! What every command reads of the computer and of whoever runs it: paths as the person gives them, the environment, and the
//! word to stop.

use std::path::{Component, Path, PathBuf};

use tokio::sync::watch;

pub fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// A path as the person gave it, from here, with no step back in it (Node's `resolve`).
pub fn resolved(path: &str) -> PathBuf {
    let whole = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    without_steps_back(&whole)
}

fn without_steps_back(path: &Path) -> PathBuf {
    path.components().fold(PathBuf::new(), |mut whole, part| {
        match part {
            Component::ParentDir => drop(whole.pop()),
            part => whole.push(part),
        }
        whole
    })
}

/// Over once the person asked it to stop.
pub async fn over(mut stopped: watch::Receiver<bool>) {
    if stopped.wait_for(|stopped| *stopped).await.is_err() {
        std::future::pending().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_from_here_with_no_step_back() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(resolved("a/../b"), here.join("b"));
        assert_eq!(resolved("."), here);
        let root: PathBuf = here.ancestors().last().unwrap().to_owned();
        assert_eq!(
            without_steps_back(&root.join("..").join("x")),
            root.join("x")
        );
    }
}
