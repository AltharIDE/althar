//! A disk that isn't there, for the corpus: its folders and files by path, and its links by where they lead
//! (packages/runtime/tests/support/ruleDisk.ts, which reads a path on it the same way).

use std::collections::BTreeMap;

use althar_rules::paths::Paths;
use althar_rules::system::Disk;
use serde::Deserialize;

/// The disk, as its vectors have it.
#[derive(Clone, Debug, Deserialize)]
pub struct MadeDisk {
    folders: Vec<String>,
    files: BTreeMap<String, String>,
    links: BTreeMap<String, String>,
}

/// Whether a path is one of Windows's, on a drive.
fn on_a_drive(path: &str) -> bool {
    let mut chars = path.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase()) && chars.next() == Some(':')
}

impl MadeDisk {
    /// A disk of files alone, with every folder they are in.
    #[allow(
        dead_code,
        reason = "each test file takes what it needs of this module"
    )]
    pub fn of_files(files: BTreeMap<String, String>) -> Self {
        let mut folders = vec!["/".to_owned()];
        for file in files.keys() {
            for (at, _) in file.match_indices('/').filter(|(at, _)| *at > 0) {
                let folder = file[..at].to_owned();
                if !folders.contains(&folder) {
                    folders.push(folder);
                }
            }
        }
        Self {
            folders,
            files,
            links: BTreeMap::new(),
        }
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        let files = self.files.keys();
        self.folders.iter().chain(files).chain(self.links.keys())
    }
}

impl Disk for MadeDisk {
    /// Its paths are as the TypeScript wrote them, on Linux, whatever this runs on.
    fn is_windows(&self) -> bool {
        false
    }
    fn real_path(&self, asked: &str) -> Option<String> {
        let paths = Paths::posix("/repo/packages/runtime");
        let path = if on_a_drive(asked) {
            asked.to_owned()
        } else {
            paths.resolve(&[asked])
        };
        let link = self.links.iter().find_map(|(from, to)| {
            let after = path.strip_prefix(from.as_str())?;
            (after.is_empty() || after.starts_with('/')).then(|| paths.join(&[to, after]))
        });
        let found = link.unwrap_or(path);
        (self.folders.contains(&found) || self.files.contains_key(&found)).then_some(found)
    }

    fn exists(&self, path: &str) -> bool {
        self.real_path(path).is_some()
    }

    fn is_folder(&self, path: &str) -> bool {
        self.real_path(path)
            .is_some_and(|found| self.folders.contains(&found))
    }

    fn names(&self, path: &str) -> Vec<String> {
        let Some(folder) = self
            .real_path(path)
            .filter(|found| self.folders.contains(found))
        else {
            return Vec::new();
        };
        self.all()
            .filter_map(|each| {
                let paths = if on_a_drive(each) {
                    Paths::windows("C:\\", Vec::new())
                } else {
                    Paths::posix("/")
                };
                (*each != folder && paths.dirname(each) == folder)
                    .then(|| paths.basename(each).to_owned())
            })
            .collect()
    }

    fn folders(&self, path: &str) -> Vec<String> {
        let Some(folder) = self.real_path(path) else {
            return Vec::new();
        };
        let mut names = self.names(path);
        names.retain(|name| {
            let inner = Paths::posix("/").join(&[&folder, name]);
            self.folders.contains(&inner)
        });
        names
    }

    fn read(&self, path: &str) -> Option<String> {
        self.files.get(&self.real_path(path)?).cloned()
    }
}
