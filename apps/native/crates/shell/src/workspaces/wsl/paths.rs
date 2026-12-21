//! A folder in a WSL distro, as Windows reaches it (`\\wsl.localhost\Ubuntu\home\you\code\site`, or `\\wsl$\…` as WSL
//! called it before): the distro, and its path there. Picked or dropped on New project on this PC, it's offered as a
//! project in that distro, where git, tasks and terminals run beside it rather than across a file share.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use super::arguments::is_distro;

static SHARE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[\\/]{2}(?:wsl\.localhost|wsl\$)[\\/]([^\\/]+)((?:[\\/][^\\/]*)*)$")
        .expect("a pattern")
});
static HOME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/home/[^/]+(/|$)").expect("a pattern"));

/// A folder in a distro: the distro, and its Linux path there.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InDistro {
    pub distro: String,
    pub path: String,
}

/// The distro and Linux path a Windows path names, where it's in a WSL distro; none where it isn't, or where it climbs
/// out of where it says it is.
pub fn wsl_path_of(path: &str) -> Option<InDistro> {
    let found = SHARE.captures(path)?;
    let distro = &found[1];
    if !is_distro(distro) {
        return None;
    }
    let parts: Vec<&str> = found[2]
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts
        .iter()
        .any(|part| *part == "." || *part == ".." || part.contains(['\0', '\r', '\n']))
    {
        return None;
    }
    Some(InDistro {
        distro: distro.to_owned(),
        path: format!("/{}", parts.join("/")),
    })
}

/// Where a folder is in its distro, as the person knows the place: under a home, from `~`.
pub fn where_in_distro(path: &str) -> String {
    if let Some(home) = HOME.find(path) {
        let rest = &path[home.end()..];
        return if home.as_str().ends_with('/') {
            format!("~/{rest}")
        } else {
            "~".to_owned()
        };
    }
    match path.strip_prefix("/root") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

/// What the window is told of a folder held: an id to give back, the distro, the folder's name and where it is, never
/// a path the shell would take back from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WslFolder {
    pub id: String,
    pub distro: String,
    pub name: String,
    pub r#where: String,
}

/// The WSL folders picked or dropped in this run, by an id the window holds them by.
#[derive(Default)]
pub struct WslFolders {
    held: HashMap<String, InDistro>,
}

impl WslFolders {
    pub fn new() -> WslFolders {
        WslFolders::default()
    }

    /// A folder in a distro, held: what the window is told of it. The same folder twice is the same id.
    pub fn hold(&mut self, distro: &str, path: &str) -> WslFolder {
        let folder = InDistro {
            distro: distro.to_owned(),
            path: path.to_owned(),
        };
        let known = self
            .held
            .iter()
            .find(|(_, one)| **one == folder)
            .map(|(id, _)| id.clone());
        let id = known.unwrap_or_else(|| {
            let id = format!("wslfolder_{}", uuid::Uuid::new_v4().simple());
            self.held.insert(id.clone(), folder);
            id
        });
        let name = path.rsplit('/').next().filter(|name| !name.is_empty());
        WslFolder {
            id,
            distro: distro.to_owned(),
            name: name.unwrap_or(distro).to_owned(),
            r#where: where_in_distro(path),
        }
    }

    /// The folder an id the window gave stands for; none for one the shell didn't give.
    pub fn of(&self, id: &str) -> Option<&InDistro> {
        self.held.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(distro: &str, path: &str) -> Option<InDistro> {
        Some(InDistro {
            distro: distro.to_owned(),
            path: path.to_owned(),
        })
    }

    #[test]
    fn names_a_folder_in_a_distro_from_the_windows_path_either_way_wsl_spells_it_and_refuses_one_that_climbs_out()
     {
        assert_eq!(
            wsl_path_of("\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api"),
            at("Ubuntu", "/home/maya/code/api")
        );
        assert_eq!(
            wsl_path_of("\\\\wsl$\\Debian\\srv\\site\\"),
            at("Debian", "/srv/site")
        );
        assert_eq!(
            wsl_path_of("//wsl.localhost/Ubuntu-24.04/root"),
            at("Ubuntu-24.04", "/root")
        );
        assert_eq!(wsl_path_of("\\\\WSL.LOCALHOST\\Ubuntu"), at("Ubuntu", "/"));
        assert_eq!(
            wsl_path_of("\\\\wsl.localhost\\Ubuntu\\home\\..\\etc"),
            None
        );
        assert_eq!(wsl_path_of("\\\\wsl.localhost\\..\\x"), None);
        assert_eq!(wsl_path_of("C:\\Users\\maya\\code"), None);
        assert_eq!(wsl_path_of("\\\\server\\share\\code"), None);
        assert_eq!(where_in_distro("/home/maya/code/api"), "~/code/api");
        assert_eq!(where_in_distro("/home/maya"), "~");
        assert_eq!(where_in_distro("/root"), "~");
        assert_eq!(where_in_distro("/root/code"), "~/code");
        assert_eq!(where_in_distro("/rooted"), "/rooted");
        assert_eq!(where_in_distro("/srv/site"), "/srv/site");
    }

    #[test]
    fn holds_a_folder_by_an_id_the_window_is_given_never_its_path_and_knows_only_the_ids_it_gave() {
        let mut folders = WslFolders::new();
        let held = folders.hold("Ubuntu", "/home/maya/code/api");
        let hex = held.id.strip_prefix("wslfolder_").expect("its prefix");
        assert!(hex.len() == 32 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(
            (
                held.distro.as_str(),
                held.name.as_str(),
                held.r#where.as_str()
            ),
            ("Ubuntu", "api", "~/code/api")
        );
        assert_eq!(folders.hold("Ubuntu", "/home/maya/code/api").id, held.id);
        assert_eq!(
            folders.of(&held.id),
            at("Ubuntu", "/home/maya/code/api").as_ref()
        );
        assert_eq!(folders.of("wslfolder_made_up"), None);
        // A distro's root is named after the distro.
        assert_eq!(folders.hold("Debian", "/").name, "Debian");
    }
}
