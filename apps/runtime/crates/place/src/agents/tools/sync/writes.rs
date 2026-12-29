//! What is written in an agent's file: a server through its own command, or in its file's place where it has none for it;
//! and the copy of the file kept before Althar first writes to it.

use std::io;
use std::path::{Path, PathBuf};

use althar_agents::servers::keepers::{Keeps, keeper_of};
use althar_agents::servers::{ServerSpec, SyncedAgent, edit_in_place, put_back_in_place};
use althar_kit::js;

use super::SyncRecord;
use crate::agents::off_thread;
use crate::agents::tools::Io;
use crate::agents::tools::records;

/// What is written of a server in an agent's file.
pub enum Write<'a> {
    Server(&'a ServerSpec),
    /// An entry as it stood there, by its name.
    Entry(&'a str, &'a str),
    Out(&'a str),
}

/// Why it wasn't.
pub enum WriteFailed {
    /// The agent's own command failed: its exit code and what it said.
    Command(i64, String),
    /// Its file couldn't be written, or read.
    File(String),
}

impl WriteFailed {
    /// The last line a command said.
    fn last(output: &str) -> Option<&str> {
        let last = js::trim(output).rsplit('\n').next();
        last.filter(|last| !last.is_empty())
    }

    /// As sync says it: a command's in its own words, short, after the agent's name.
    pub fn said(&self, agent: SyncedAgent) -> String {
        match self {
            Self::File(why) => why.clone(),
            Self::Command(_, output) => {
                let last = Self::last(output).unwrap_or("it failed");
                format!("{}: {last}", keeper_of(agent).name)
            }
        }
    }

    /// As it follows "wasn't changed:".
    pub fn why(&self, agent: SyncedAgent) -> String {
        match self {
            Self::File(why) => why.clone(),
            Self::Command(127, _) => {
                let program = keeper_of(agent).program;
                format!("its `{program}` command isn’t on this computer")
            }
            Self::Command(_, output) => {
                let last = Self::last(output).unwrap_or("its command failed");
                last.to_owned()
            }
        }
    }
}

/// Writes one server into one agent, or takes it out, through its own command, or in its file where it has none for it.
pub async fn write(
    io: &Io,
    agent: SyncedAgent,
    path: &str,
    what: Write<'_>,
) -> Result<(), WriteFailed> {
    let keeper = keeper_of(agent);
    let (under, entry, fresh) = match keeper.keeps {
        Keeps::Command {
            add, remove, again, ..
        } => {
            let args = match what {
                Write::Server(spec) => add(spec),
                Write::Entry(name, entry) => again(name, entry),
                Write::Out(name) => remove(name),
            };
            let said = io.run.run(keeper.program, args).await;
            return match said.code {
                0 => Ok(()),
                code => Err(WriteFailed::Command(code, said.output)),
            };
        }
        Keeps::File {
            under,
            entry,
            fresh,
        } => (under, entry, fresh),
    };
    let path = path.to_owned();
    let (name, text, value) = match what {
        Write::Server(spec) => (&*spec.name, None, Some(entry(spec).into())),
        Write::Entry(name, entry) => (name, Some(entry.to_owned()), None),
        Write::Out(name) => (name, None, None),
    };
    let name = name.to_owned();
    let edited = off_thread(move || {
        let path = Path::new(&path);
        match text {
            Some(text) => put_back_in_place(path, under, fresh, &name, &text),
            None => edit_in_place(path, under, fresh, &name, value.as_ref()),
        }
    });
    edited
        .await
        .map_err(|error| WriteFailed::File(error.to_string()))
}

/// A copy of an agent's file, named by when it is made, or one there already that holds the same: none where there is no
/// file.
pub fn copied(
    folder: &Path,
    now: &str,
    agent: SyncedAgent,
    path: &str,
) -> io::Result<Option<String>> {
    if !std::fs::metadata(path).is_ok_and(|at| at.is_file()) {
        return Ok(None);
    }
    let ends = path
        .rfind('.')
        .and_then(|at| path.get(at..))
        .unwrap_or_default();
    let name = format!("{}-{}{ends}", agent.word(), now.replace([':', '.'], "-"));
    let copies = records::backups(folder);
    let copy = copies.join(name);
    // Made in this step already, before anything was written.
    if !copy.exists() {
        std::fs::create_dir_all(&copies)?;
        if let Some(same) = same_as(&copies, agent, &std::fs::read(path)?)? {
            return Ok(Some(same.to_string_lossy().into_owned()));
        }
        std::fs::copy(path, &copy)?;
    }
    Ok(Some(copy.to_string_lossy().into_owned()))
}

/// The first copy of an agent's file that holds just this.
fn same_as(copies: &Path, agent: SyncedAgent, now: &[u8]) -> io::Result<Option<PathBuf>> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(copies)? {
        all.push(entry?.path());
    }
    all.sort();
    let of_agent = format!("{}-", agent.word());
    let mut its = all.into_iter().filter(|copy| {
        let name = copy.file_name().unwrap_or_default();
        name.to_string_lossy().starts_with(&of_agent)
    });
    Ok(its.find(|copy| std::fs::read(copy).is_ok_and(|held| held == now)))
}

/// Keeps a copy of an agent's file before Althar first writes to it.
pub async fn back_up(
    io: &Io,
    record: &mut SyncRecord,
    agent: SyncedAgent,
    path: &str,
) -> Result<(), String> {
    if record.backups[agent].is_some() {
        return Ok(());
    }
    let (folder, now, path) = (io.folder.clone(), io.now.clone(), path.to_owned());
    let copy = off_thread(move || copied(&folder, &now, agent, &path)).await;
    record.backups[agent] = copy.map_err(|error| error.to_string())?;
    Ok(())
}
