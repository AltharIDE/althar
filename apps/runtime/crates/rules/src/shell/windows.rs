//! cmd's and PowerShell's commands.
//!
//! On Windows an agent's command may be cmd's or PowerShell's rather than a POSIX shell's: `rd /s /q C:\code\app`,
//! `Remove-Item -Recurse -Force $env:USERPROFILE\code`, `git.exe push --force`. The rules read each command also as the
//! POSIX command that does the same (`rm -rf …`), so every rule holds for it; a line handed to cmd or PowerShell
//! (`cmd /c …`, `powershell -Command …`) as the commands it runs; and, on Windows, a line also with its backslashes as
//! the folder separators they are there. A second reading only ever adds what a command is, never takes away.

use super::{Parsed, Words, is_redirect, parse};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};
use crate::system::System;

patterns! {
    /// How a program's file ends.
    PROGRAM_FILE = any_case(r"\.(exe|cmd|bat|com)$");
    /// One of cmd's switches: `/s`, `/Q`, `/a:h`, `/-y`.
    CMD_SWITCH = new(r"^\/-?[A-Za-z?](:\S*)?$");
    /// A PowerShell parameter, by the start of its name.
    PARAMETER_NAME = new(r"^-([A-Za-z]+)(?::|$)");
    /// A PowerShell parameter, with its value where the word has it.
    PARAMETER = new(r"^-([A-Za-z]+)(?::(.*))?$");
    /// The PowerShell options that take a value, so what follows one isn't its command.
    POWERSHELL_VALUED = any_case(r"^-(executionpolicy|ep|ex|windowstyle|w|version|v|outputformat|o|of|inputformat|if|configurationname|psconsolefile|workingdirectory|wd|settingsfile|custompipename)$");
    /// What hands cmd a line.
    CMD_HANDS = any_case(r"^\/[ck]$");
}

/// A program's name as Windows finds it: without its folder or `.exe`, in any case.
fn windows_name(word: &str) -> String {
    PROGRAM_FILE
        .without_first(js::after_last_slash(word))
        .to_lowercase()
}

/// Whether a word names a PowerShell parameter by the start of its name, as PowerShell takes it: `-fo` for `-Force`.
fn is_parameter(word: &str, name: &str, shortest: usize) -> bool {
    PARAMETER_NAME
        .exec::<2>(word)
        .and_then(|[_, given]| given)
        .map(str::to_ascii_lowercase)
        .is_some_and(|given| given.len() >= shortest && name.starts_with(&given))
}

/// A PowerShell command's arguments: the values of the parameters among `valued` (`-Path x`, `-Path:x`, `-LiteralPath
/// x,y`), and the rest by position. Other parameters are switches; cmd's switches are left out.
struct Arguments {
    named: Vec<(&'static str, Words)>,
    positional: Words,
}

impl Arguments {
    fn read(args: &[String], valued: &[&'static str]) -> Self {
        let mut read = Self {
            named: Vec::new(),
            positional: Vec::new(),
        };
        let mut words = args.iter();
        while let Some(arg) = words.next() {
            if is_redirect(arg) {
                words.next();
                continue;
            }
            if CMD_SWITCH.test(arg) {
                continue;
            }
            let Some([_, Some(parameter), joined]) = PARAMETER.exec::<3>(arg) else {
                read.positional.extend(arg.split(',').map(str::to_owned));
                continue;
            };
            let parameter = parameter.to_ascii_lowercase();
            let Some(name) = valued.iter().find(|each| each.starts_with(&parameter)) else {
                continue;
            };
            if let Some(value) = joined.or_else(|| words.next().map(String::as_str)) {
                read.named
                    .push((name, value.split(',').map(str::to_owned).collect()));
            }
        }
        read
    }

    fn of(&self, names: &[&str]) -> Words {
        names
            .iter()
            .flat_map(|name| self.named.iter().filter(move |(each, _)| each == name))
            .flat_map(|(_, values)| values.iter().cloned())
            .collect()
    }
}

const ITEM_PATHS: [&str; 8] = [
    "path",
    "literalpath",
    "pspath",
    "filter",
    "include",
    "exclude",
    "credential",
    "stream",
];

const COPY_PATHS: [&str; 11] = [
    "path",
    "literalpath",
    "pspath",
    "filter",
    "include",
    "exclude",
    "credential",
    "stream",
    "destination",
    "tosession",
    "fromsession",
];

const WRITE_PATHS: [&str; 11] = [
    "path",
    "literalpath",
    "filepath",
    "value",
    "encoding",
    "itemtype",
    "type",
    "name",
    "credential",
    "stream",
    "inputobject",
];

/// Where a copy or move goes and what it takes, PowerShell's way or cmd's: `-Path` and `-Destination`, or by position.
fn from_to(program: &str, args: &[String]) -> Words {
    let read = Arguments::read(args, &COPY_PATHS);
    let mut rest = read.positional.clone();
    let mut sources = read.of(&["path", "literalpath", "pspath"]);
    let destination = read.of(&["destination"]).into_iter().next();
    if sources.is_empty() {
        let last = usize::from(destination.is_none());
        let take = rest.len().saturating_sub(last).max(1).min(rest.len());
        sources.extend(rest.drain(..take));
    }
    let target = destination.or_else(|| rest.pop());
    command(program, sources, target.or_else(|| Some(".".to_owned())))
}

fn command(program: &str, words: impl IntoIterator<Item = String>, last: Option<String>) -> Words {
    std::iter::once(program.to_owned())
        .chain(words)
        .chain(last)
        .collect()
}

/// The POSIX command that does what a cmd or PowerShell command does, as far as the rules read it; none where it's the same.
fn from_windows(words: &[String]) -> Option<Words> {
    let first = js::word(words, 0);
    let args = js::rest(words, 1);
    let name = windows_name(first);
    let has = |cmd: &[&str], parameter: &str, shortest: usize| {
        args.iter().any(|arg| {
            cmd.contains(&arg.to_lowercase().as_str()) || is_parameter(arg, parameter, shortest)
        })
    };
    Some(match name.as_str() {
        "remove-item" | "ri" | "del" | "erase" | "rd" | "rmdir" | "rm" => {
            let read = Arguments::read(args, &ITEM_PATHS);
            let flags = match (
                has(&["/s", "-r"], "recurse", 1),
                has(&["/q", "/f", "-f"], "force", 2),
            ) {
                (true, true) => Some("-rf"),
                (true, false) => Some("-r"),
                (false, true) => Some("-f"),
                (false, false) => None,
            };
            command(
                "rm",
                flags
                    .map(str::to_owned)
                    .into_iter()
                    .chain(read.of(&["path", "literalpath", "pspath"]))
                    .chain(read.positional),
                None,
            )
        }
        "move-item" | "mi" | "move" | "mv" => from_to("mv", args),
        "rename-item" | "rni" | "ren" | "rename" => {
            let read = Arguments::read(args, &["path", "literalpath", "newname", "credential"]);
            let to = read
                .of(&["newname"])
                .into_iter()
                .next()
                .or_else(|| read.positional.last().cloned())
                .unwrap_or_else(|| ".".to_owned());
            let from = read
                .of(&["path", "literalpath"])
                .into_iter()
                .chain(read.positional)
                .next();
            command("mv", from, Some(to))
        }
        "copy-item" | "cpi" | "copy" | "xcopy" | "cp" => from_to("cp", args),
        "robocopy" => {
            // `robocopy <from> <to> [files] [/options]`: /MIR and /PURGE delete in where it copies to, /MOV and /MOVE from where it copies from.
            let mut places = args.iter().filter(|arg| !arg.starts_with('/')).cloned();
            let mut place = || places.next().unwrap_or_else(|| ".".to_owned());
            let (from, to) = (place(), place());
            let options: Words = args.iter().map(|arg| arg.to_lowercase()).collect();
            let given = |names: [&str; 2]| {
                options
                    .iter()
                    .any(|option| names.contains(&option.as_str()))
            };
            let deletes = given(["/mir", "/purge"]).then(|| "--delete".to_owned());
            let moves = given(["/mov", "/move"]).then(|| "--remove-source-files".to_owned());
            command(
                "rsync",
                deletes.into_iter().chain(moves).chain([from]),
                Some(to),
            )
        }
        "set-content" | "sc" | "add-content" | "ac" | "clear-content" | "clc" | "out-file"
        | "new-item" | "ni" | "md" | "mkdir" | "tee-object" => {
            let read = Arguments::read(args, &WRITE_PATHS);
            let named = read.of(&["path", "literalpath", "filepath"]);
            // What replaces a file's content, as `truncate` does; adding to it or making it keeps what's there.
            let replaces = match name.as_str() {
                "set-content" | "sc" | "clear-content" | "clc" => true,
                "out-file" | "tee-object" => !has(&[], "append", 1),
                "new-item" | "ni" => has(&[], "force", 1),
                _ => false,
            };
            let places = if named.is_empty() {
                read.positional.into_iter().take(1).collect()
            } else {
                named
            };
            command(if replaces { "truncate" } else { "touch" }, places, None)
        }
        "set-location" | "sl" | "chdir" | "pushd" | "cd" => {
            let read = Arguments::read(args, &["path", "literalpath", "stackname"]);
            let to = read
                .of(&["path", "literalpath"])
                .into_iter()
                .chain(read.positional)
                .next();
            command("cd", to, None)
        }
        name if name == first => return None,
        name => command(name, args.iter().cloned(), None),
    })
}

/// A command as written, and as the POSIX command that does what it does on Windows, where that differs.
pub fn readings(words: &[String]) -> Vec<Words> {
    let read = from_windows(words).filter(|read| read != words);
    std::iter::once(words.to_vec()).chain(read).collect()
}

/// A line as a POSIX shell reads it and, on Windows, with its backslashes as folders' separators, first, so a reason names the path as written.
pub fn line_readings(text: &str, system: &System, effort: &Effort) -> Vec<Parsed> {
    let as_folders = (system.windows && text.contains('\\')).then(|| text.replace('\\', "/"));
    as_folders
        .iter()
        .map(String::as_str)
        .chain([text])
        .map(|text| parse(text, effort))
        .collect()
}

/// The script a line hands to cmd or PowerShell.
#[derive(Debug, PartialEq, Eq)]
pub enum Script {
    /// `cmd /c …`, `powershell -Command …`, and Windows PowerShell's bare `powershell Remove-Item …`.
    Read(String),
    /// One Althar can't read: `-EncodedCommand`, or from its input.
    Unreadable,
}

/// The script a command hands to cmd or PowerShell; none where it hands neither one.
pub fn windows_script(words: &[String]) -> Option<Script> {
    let name = windows_name(js::word(words, 0));
    let args = js::rest(words, 1);
    if name == "cmd" {
        let at = args.iter().position(|arg| CMD_HANDS.test(arg))?;
        return Some(Script::Read(js::rest(args, at + 1).join(" ")));
    }
    if name != "powershell" && name != "pwsh" {
        return None;
    }
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let Some(option) = arg.strip_prefix('-').map(str::to_lowercase) else {
            return Some(Script::Read(js::rest(args, index).join(" ")));
        };
        if option == "e"
            || option == "ec"
            || (option.len() >= 2 && "encodedcommand".starts_with(&option))
        {
            return Some(Script::Unreadable);
        }
        if !option.is_empty() && "command".starts_with(&option) {
            let script = js::rest(args, index + 1).join(" ");
            return Some(if script == "-" || script.is_empty() {
                Script::Unreadable
            } else {
                Script::Read(script)
            });
        }
        if !option.is_empty() && "file".starts_with(&option) {
            return None;
        }
        index += if POWERSHELL_VALUED.test(arg) { 2 } else { 1 };
    }
    None
}
