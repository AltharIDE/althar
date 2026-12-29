//! What an agent on a worker is given of the person's own: a server that starts as a command, as its machine can run it
//! (packages/runtime/src/agents/tools/workerMcp.ts), and the skills laid out for its session (workerSkills.ts). The servers
//! at an address, passed on over the worker's own connection, are the workers' to port.

use std::io::{self, Read as _};
use std::path::Path;

use althar_agents::connection::McpServer;
use althar_agents::paths::basename;
use althar_agents::system::System;
use althar_kit::js::{self, patterns};
use althar_skills::skill::looks_executable;

patterns! {
    DRIVE = new(r"^[A-Za-z]:[\\/]");
    ENDING = any_case(r"\.(?:cmd|exe|bat)$");
    SERVER_PROGRAM = new(r"^(?:[A-Za-z0-9_@+][A-Za-z0-9_.@+-]{0,127}|\/[A-Za-z0-9_@+][A-Za-z0-9_.@+/-]{0,1023})$");
}

/// The program a worker looks for to start a server's command: the command itself, a name on its PATH or an absolute path
/// (one of the person's computer's that isn't there is looked for by its name, and a package runner installed), and a
/// Windows computer's path by its name (`npx` for `C:\…\npx.cmd`). None for a path within the repository
/// (`./scripts/mcp.sh`), which the task's folder there has as here, nor for no command.
pub fn program_of(command: &str) -> Option<String> {
    if DRIVE.test(command) {
        let name = ENDING.replace_all(basename(System::Windows, command), "");
        return Some(name).filter(|name| !name.is_empty());
    }
    let within = command.contains('/') && !command.starts_with('/');
    (!command.is_empty() && !within).then(|| command.to_owned())
}

/// Why a server of the person's isn't given to an agent on a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// The worker's release is older than the person's servers running there.
    Update,
    /// Its program, this one, isn't on the worker, and isn't one the worker installs (or couldn't).
    Missing(String),
    /// The worker hasn't looked for its program yet: it was asked for it just now.
    Checking(String),
}

/// A program a worker was asked for, and where it is there; none where it isn't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerProgram {
    pub name: String,
    pub path: Option<String>,
}

/// What a worker's check said of its programs.
#[derive(Clone, Copy, Debug)]
pub enum Programs<'a> {
    /// Its release doesn't run the person's servers.
    Older,
    /// It doesn't look for their programs (set up by hand: its programs are its operator's).
    NotLooked,
    Found(&'a [ServerProgram]),
}

/// A server of the person's that starts as a command, as an agent on a worker is given it: with its arguments and
/// environment, its secrets among them, which reach the worker only on the agent's own input, as on this computer; its
/// program where the worker's check found it. One its operator registered there by the same name (`registered`, each with
/// what it runs) runs as they set it up, with none of these. One at an address isn't this one's to say, and is given back.
pub fn worker_server(
    server: McpServer,
    registered: &[(String, String)],
    programs: Programs<'_>,
) -> Result<McpServer, LeftOut> {
    let McpServer::Stdio {
        name,
        command,
        args,
        env,
    } = server
    else {
        return Ok(server);
    };
    if let Some((_, theirs)) = registered.iter().find(|(of, _)| *of == name) {
        return Ok(McpServer::Stdio {
            name,
            command: theirs.clone(),
            args: Vec::new(),
            env: Default::default(),
        });
    }
    let command = match (programs, program_of(&command)) {
        (Programs::Older, _) => return Err(LeftOut::Update),
        (Programs::NotLooked, _) | (_, None) => command,
        (Programs::Found(found), Some(program)) => {
            match found.iter().find(|one| one.name == program) {
                // One it can't be asked for (a name with a space, say) is no more there than one it lacks.
                None if SERVER_PROGRAM.test(&program) => return Err(LeftOut::Checking(program)),
                None => return Err(LeftOut::Missing(program)),
                Some(one) => one.path.clone().ok_or(LeftOut::Missing(program))?,
            }
        }
    };
    Ok(McpServer::Stdio {
        name,
        command,
        args,
        env,
    })
}

const MOST_BYTES: usize = 8 * 1024 * 1024;
const MOST_FILES: usize = 512;

/// A file of a session's skills, as a worker is sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillFile {
    pub path: String,
    pub data: Vec<u8>,
    pub executable: bool,
}

/// The files of the folder laid out for this session, and no other: the worker receives no provider or home settings.
/// Refused where one is a link, or they are too large. Never on a thread that answers.
pub fn worker_skill_files(folder: &Path) -> io::Result<Vec<SkillFile>> {
    let (mut files, mut bytes) = (Vec::new(), 0);
    skill_files(folder, "", &mut files, &mut bytes)?;
    Ok(files)
}

fn skill_files(
    folder: &Path,
    within: &str,
    files: &mut Vec<SkillFile>,
    bytes: &mut usize,
) -> io::Result<()> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().into_string();
        let name = name.map_err(|_| invalid())?;
        entries.push((name, entry));
    }
    entries.sort_by(|(one, _), (other, _)| js::by_language(one, other));
    for (name, entry) in entries {
        let path = match within {
            "" => name.clone(),
            within => format!("{within}/{name}"),
        };
        let bad = matches!(&*name, ".git" | ".." | ".") || name.contains('\\');
        if path.len() > 512 || path.chars().any(char::is_control) || bad {
            return Err(invalid());
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            skill_files(&entry.path(), &path, files, bytes)?;
            continue;
        }
        if !kind.is_file() || files.len() >= MOST_FILES {
            return Err(io::Error::other(
                "The selected worker skills are too large or contain links.",
            ));
        }
        let too_large = || io::Error::other("The selected worker skills are too large.");
        let source = opened(&entry.path())?;
        let there = source.metadata()?;
        let size = usize::try_from(there.len()).map_err(|_| too_large())?;
        if !there.is_file() || size > MOST_BYTES - *bytes {
            return Err(too_large());
        }
        let mut data = Vec::with_capacity(size);
        source.take(there.len() + 1).read_to_end(&mut data)?;
        if data.len() != size {
            return Err(io::Error::other(
                "A selected worker skill changed during setup.",
            ));
        }
        *bytes += size;
        files.push(SkillFile {
            executable: looks_executable(&path),
            path,
            data,
        });
    }
    Ok(())
}

fn invalid() -> io::Error {
    io::Error::other("The selected worker skill has an invalid path.")
}

/// A file opened as itself: a link put in its place since it was listed is refused.
fn opened(path: &Path) -> io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed());
    }
    options.open(path)
}
