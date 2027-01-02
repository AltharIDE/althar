//! What a lead's sandbox lets through from the start (docs/architecture/03): the commands that run outside it rather than
//! failing inside it first, as a browser, Electron or a test runner does on a Mac, the hosts it reaches without asking,
//! and the caches its tools write to. Neither lets through what the rules wouldn't: a command outside the sandbox still
//! asks and meets the project's rules, and a host is let through only where the rules would let it through without anyone.
//!
//! Each is worked out here from one repository on the disk, one remote or one connection. Putting a project's together,
//! from what the store keeps of it (`workedOutReach`), is for the layer that reads the store.

mod hosts;
mod native;
mod running;
mod scripts;

pub use hosts::{hosts_of_remote, hosts_of_tracker};

pub use running::{RunCommand, run_command_in, setup_in};
pub use scripts::{Installed, Script};

use native::native_in;
use scripts::Repository;

use crate::hosts::runs_outside;
use crate::js::{self, pattern::patterns};
use crate::system::{Machine, Platform};
use crate::tool_places::{TOOL_PLACES, ToolPlaces, caches_of};

patterns! {
    /// A script that runs tests or drives a browser, by its name.
    TESTING = new(r"^(dev|start|serve|test)(:|$)");
    DRIVING = new(r"e2e|playwright|screenshot");
    IOS = new(r"^ios(:|$)");
    ANDROID = new(r"^android(:|$)");
    /// What Windows tests before an install.
    IF_NOT_EXIST = any_case(r"^\s*if not exist \S+");
}

/// Servers and test runners, which open a port or a browser.
const SERVERS_AND_TESTS: [&str; 14] = [
    "vite",
    "next dev",
    "next start",
    "astro dev",
    "nuxt dev",
    "storybook dev",
    "webpack serve",
    "react-scripts start",
    "vitest",
    "jest",
    "playwright",
    "electron",
    "vp dev",
    "vp test",
];

/// The scripts worth running by hand of the repository in `folder`, whose root is `root` where that is above it: its
/// package.json's, then each workspace's, each with the command that runs it from `folder` with the package manager its
/// lockfile names. None where it has no package.json. It waits on the disk.
pub fn scripts_in(folder: &str, root: &str, machine: &Machine) -> Vec<Script> {
    let system = machine.system(None, None);
    let repository = Repository {
        folder,
        root,
        paths: &system.paths,
        disk: machine.disk.as_ref(),
    };
    repository.scripts()
}

/// Where the install the lockfile of the repository in `folder` names keeps its packages, from its root. It waits on the
/// disk.
pub fn installed_in(folder: &str, root: &str, machine: &Machine) -> Option<Installed> {
    let system = machine.system(None, None);
    let repository = Repository {
        folder,
        root,
        paths: &system.paths,
        disk: machine.disk.as_ref(),
    };
    repository.installed()
}

/// What installs the packages of the repository in `folder`, as what is in it says, whether or not it says how it runs: its
/// package.json's, or its workspaces', with the package manager its lockfile names. Run as it is, whatever is installed
/// already: a task's worktree isn't taken as set up for a `node_modules` an install cut short left. None for nothing to
/// install. It waits on the disk.
pub fn install_in(folder: &str, root: &str, machine: &Machine) -> Option<String> {
    let system = machine.system(None, None);
    let repository = Repository {
        folder,
        root,
        paths: &system.paths,
        disk: machine.disk.as_ref(),
    };
    repository.install().map(str::to_owned)
}

/// The commands that run outside even without a repository's match. Seatbelt blocks process listing with `ps`, Launch
/// Services and Apple Events, and container daemon sockets. Desktop tests use `env -i` to start with a clean environment.
pub fn always(platform: Platform) -> Vec<String> {
    let mut commands: Vec<String> = ["ps", "env -i"].map(str::to_owned).to_vec();
    if platform == Platform::MacOs {
        commands.extend(["open", "osascript", "docker", "docker-compose"].map(str::to_owned));
    }
    for command in SERVERS_AND_TESTS {
        commands.push(command.to_owned());
        commands.extend(
            ["npx", "bunx", "pnpm exec", "yarn"].map(|runner| format!("{runner} {command}")),
        );
    }
    for manager in ["npm", "pnpm", "yarn"] {
        for script in ["dev", "start", "test"] {
            commands.extend([
                format!("{manager} run {script}"),
                format!("{manager} {script}"),
            ]);
        }
    }
    commands
}

/// Tools a package names that start a browser, Electron or a test runner, which a Mac's sandbox stops: by the packages that
/// bring them.
const TOOLS: [(&[&str], &str); 4] = [
    (
        &["@playwright/test", "playwright", "playwright-core"],
        "playwright",
    ),
    (&["electron"], "electron"),
    (&["vitest"], "vitest"),
    (&["jest"], "jest"),
];

/// Words that only test or change folder before what a line runs: `test -d node_modules ||`, `cd web &&`.
const GUARDS: [&str; 7] = ["test", "[", "[[", "cd", "if", "true", "exit"];

/// A line's words with single spaces.
fn tidy(line: &str) -> String {
    js::single_spaced(js::trim(line))
}

fn first_word(line: &str) -> &str {
    line.split(' ').next().unwrap_or("")
}

/// The commands a line runs, each whole, as a sandbox matches them one by one: without what only tests or changes folder
/// first.
fn parts_of(line: &str) -> Vec<String> {
    line.replace("&&", ";")
        .replace("||", ";")
        .split([';', '\n'])
        .map(|part| {
            let part = IF_NOT_EXIST.without_first(part);
            tidy(&part.replace(['(', ')'], " "))
        })
        .filter(|part| !part.is_empty() && !GUARDS.contains(&first_word(part)))
        .collect()
}

/// The commands a kept run command implies: each it runs, whole, as it is what runs (`bun --filter @althar/ui storybook`).
pub fn run_commands_of(line: &str) -> Vec<String> {
    parts_of(line)
}

/// The commands a setup implies, by how each starts, as a lead would run it again: `bun install` from
/// `test -d node_modules || bun install --frozen-lockfile`.
pub fn setup_commands_of(setup: &str) -> Vec<String> {
    parts_of(setup)
        .into_iter()
        .map(|part| {
            let mut words = part.split(' ');
            let first = words.next().unwrap_or("");
            match words.next() {
                Some(second) if !second.starts_with('-') => format!("{first} {second}"),
                _ => first.to_owned(),
            }
        })
        .collect()
}

/// Whether a command is one a list names by how it starts.
fn starts_with(command: &str, start: &str) -> bool {
    command
        .strip_prefix(start)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// The commands the repository in `folder` runs outside a lead's sandbox, as what is in it says: its native tools, the
/// tools its packages bring that start a browser or test runner, and its test and end-to-end scripts, run from where they
/// are. Bun's scripts by what they run, as Claude Code keeps a line that starts with `bun` in its sandbox. `root` is its
/// repository's root, where that is above it, and `platform` the system the sandbox is on.
pub fn commands_in(folder: &str, root: &str, platform: Platform, machine: &Machine) -> Vec<String> {
    let system = machine.system(None, None);
    let repository = Repository {
        folder,
        root,
        paths: &system.paths,
        disk: machine.disk.as_ref(),
    };
    let manager = repository.manager().unwrap_or("npm");
    let runner = match manager {
        "bun" => "bunx",
        "pnpm" => "pnpm exec",
        "yarn" => "yarn",
        _ => "npx",
    };
    let packages = repository.packages();
    let native = (platform == Platform::MacOs).then(|| native_in(&repository, &packages, runner));
    let native_commands = native.as_ref().map_or(&[][..], |native| &native.commands);
    let uses = |package: &str| packages.iter().any(|name| name == package);
    let brought: Vec<&str> = TOOLS
        .iter()
        .filter(|(names, _)| names.iter().any(|name| uses(name)))
        .map(|(_, bin)| *bin)
        .collect();
    let mut tools: Vec<String> = brought
        .iter()
        .map(|bin| format!("{runner} {bin}"))
        .collect();
    tools.extend(native_commands.iter().cloned());
    // A package's own command as a lead types it, through the runner; anything else, `node scripts/e2e.ts`, as it is.
    let own_command = |program: &str| {
        uses(program)
            || brought.contains(&program)
            || [folder, root].iter().any(|at| {
                let bin = system.paths.join(&[at, "node_modules", ".bin", program]);
                machine.disk.exists(&bin)
            })
    };
    let typed = |part: String| {
        let through_runner = format!("{runner} {part}");
        let own = own_command(first_word(&part))
            || native_commands
                .iter()
                .any(|command| starts_with(&through_runner, command));
        if own { through_runner } else { part }
    };
    let mut commands = tools.clone();
    for script in repository.scripts() {
        let is_native = native.as_ref().is_some_and(|native| {
            (native.ios && IOS.test(&script.name)) || (native.android && ANDROID.test(&script.name))
        });
        if !is_native && !TESTING.test(&script.name) && !DRIVING.test(&script.name) {
            continue;
        }
        if manager == "bun" {
            commands.extend(parts_of(&script.body).into_iter().map(typed));
            continue;
        }
        commands.push(format!("{manager} run {}", script.name));
        if is_native {
            commands.push(script.command);
            if manager == "yarn" || manager == "pnpm" {
                commands.push(format!("{manager} {}", script.name));
            }
        }
    }
    // Without what a tool already covers: `bunx playwright test` runs outside as `bunx playwright` does.
    let covered = |command: &str| {
        tools
            .iter()
            .any(|tool| command != tool && starts_with(command, tool))
    };
    let mut commands = js::once(commands);
    commands.retain(|command| runs_outside(command) && !covered(command));
    commands
}

/// The tools the repository in `folder` uses, as `TOOL_PLACES` tells them: a package manager by its files, a tool by its
/// packages.
fn tools_in(folder: &str, root: &str, machine: &Machine) -> Vec<&'static ToolPlaces> {
    let system = machine.system(None, None);
    let repository = Repository {
        folder,
        root,
        paths: &system.paths,
        disk: machine.disk.as_ref(),
    };
    let packages = repository.packages();
    TOOL_PLACES
        .iter()
        .filter(|tool| {
            tool.files.iter().any(|file| repository.has(file))
                || (tool.packages.iter()).any(|name| packages.iter().any(|own| own == name))
        })
        .collect()
}

/// The hosts the repository in `folder` installs from: its package managers' registries, and what its packages download.
pub fn hosts_in(folder: &str, root: &str, machine: &Machine) -> Vec<String> {
    tools_in(folder, root, machine)
        .iter()
        .flat_map(|tool| tool.hosts)
        .map(|&host| host.to_owned())
        .collect()
}

/// The caches its tools write to, from the home folder as `~/…`, on the system the sandbox is on.
pub fn writes_in(folder: &str, root: &str, platform: Platform, machine: &Machine) -> Vec<String> {
    tools_in(folder, root, machine)
        .into_iter()
        .flat_map(|tool| caches_of(tool, platform))
        .collect()
}

/// What is worked out with what the person changed: what they took out goes, what they added comes after; each once.
pub fn with_edits(worked_out: &[String], added: &[String], removed: &[String]) -> Vec<String> {
    let mut all = js::once(worked_out.iter().chain(added).map(|each| tidy(each)));
    all.retain(|each| !each.is_empty() && !removed.contains(each));
    all
}
