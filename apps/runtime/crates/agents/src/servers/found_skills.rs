//! The person's own skills, found in the folders an agent reads them from: each a folder with a `SKILL.md` in it.

use std::fs::{self, OpenOptions};
use std::io::{self, Read as _};

use althar_kit::js;

use super::skills::{AgentCommand, SeenSkill};
use crate::paths::join;
use crate::system::System;

/// More than a frontmatter's `name` and `description` come to, as it is at the top of the file.
const TOP_OF_A_SKILL: u64 = 64 * 1024;

/// A skill found.
struct Found {
    name: String,
    path: String,
    description: Option<String>,
}

/// The top of a `SKILL.md`, if it is a file: a checkout decides what is there, and a link to a device or a pipe would hold
/// up the runtime for good. A link to a file is how a dotfiles manager keeps a person's, and what an agent would read.
fn top_of(path: &str) -> io::Result<Option<String>> {
    let mut options = OpenOptions::new();
    options.read(true);
    // Not held up opening a pipe. Windows has neither that flag nor those pipes.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NONBLOCK.bits().cast_signed(),
    );
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Ok(None);
    }
    let mut top = Vec::new();
    file.take(TOP_OF_A_SKILL).read_to_end(&mut top)?;
    Ok(Some(String::from_utf8_lossy(&top).into_owned()))
}

/// What is between a `SKILL.md`'s first two lines of dashes.
fn frontmatter(skill: &str) -> Option<&str> {
    let rest = skill.strip_prefix("---")?;
    let rest = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))?;
    let within = rest.get(..rest.find("\n---")?)?;
    Some(within.strip_suffix('\r').unwrap_or(within))
}

/// A field of a frontmatter, on its one line, unquoted.
fn field<'a>(frontmatter: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = frontmatter.split(['\n', '\r', '\u{2028}', '\u{2029}']);
    let value = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?;
    let value = js::trim(value);
    let unquoted = ['"', '\'']
        .iter()
        .find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote));
    Some(unquoted.unwrap_or(value)).filter(|value| !value.is_empty())
}

/// The names in a folder, in the order Node gives them: their bytes'.
fn names_in(folder: &str) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    names.sort_unstable();
    let names = names.iter();
    names
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

fn found_in(folders: &[String]) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for folder in folders {
        for entry in names_in(folder) {
            let path = join(System::here(), &[folder, &entry, "SKILL.md"]);
            // Not a skill: a file, or a folder with none in it. Without a name, an agent loads none.
            let Ok(Some(top)) = top_of(&path) else {
                continue;
            };
            let Some(said) = frontmatter(&top) else {
                continue;
            };
            let Some(name) = field(said, "name") else {
                continue;
            };
            if found.iter().all(|one| one.name != name) {
                found.push(Found {
                    name: name.to_owned(),
                    path,
                    description: field(said, "description").map(str::to_owned),
                });
            }
        }
    }
    found
}

/// The skills in these folders: the first of a name, as folders may repeat one.
pub fn skills_in(folders: &[String]) -> Vec<SeenSkill> {
    let found = found_in(folders).into_iter();
    found
        .map(|Found { name, path, .. }| SeenSkill { name, path })
        .collect()
}

/// The skills in these folders as the composer's `/` lists them before the agent says what it has: each named to it as its
/// commands are, or with `$` where it names skills so.
pub fn skills_found_in(folders: &[String], said_by: char) -> Vec<AgentCommand> {
    let found = found_in(folders).into_iter();
    found
        .map(|one| AgentCommand {
            said: format!("{said_by}{}", one.name),
            name: one.name,
            description: one.description,
            skill: true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_field_on_its_one_line() {
        let said = |skill: &str, name: &str| field(frontmatter(skill)?, name).map(str::to_owned);
        for (skill, name) in [
            ("---\nname: \"a b\" \n---\n", Some("a b")),
            ("---\r\nname: 'a\"\r\n---", Some("'a\"")),
            ("---\nname: \"\n---\n", Some("\"")),
            ("---\nname: \"\"\n---\n", None),
            ("---\n\n---\nname: late\n---\n", None),
            ("--- \nname: a\n---\n", None),
            ("---\nname: a\n", None),
            ("---\n name: a\nname:b\n---", Some("b")),
        ] {
            assert_eq!(said(skill, "name").as_deref(), name, "{skill:?}");
        }
    }
}
