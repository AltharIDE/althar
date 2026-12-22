//! The sandbox's two lists, grouped by what each entry is for, the same way every time (the renderer's `sandboxGroups.ts`).
//!
//! A command is grouped by the program it runs: past variables set before it (`CI=1 vitest`), its path
//! (`$HOME/.cargo/bin/cargo`, `./gradlew`), and the runners that start another program (`bunx`, `npx`, `bundle exec`,
//! `env`), a package script by its name (`npm run test`) and a script file by its own (`node scripts/e2e.ts`). Known
//! programs have a group, some by what they're asked to do (`cargo test`, `cargo run`, `cargo fetch`); an unknown one goes
//! in Other. A site is grouped by who runs it, the longest known name it ends with winning (so Playwright's downloads on
//! Microsoft's servers are Playwright's); an unknown one by its own domain where it has more than one, else in Other.
//!
//! Groups come in one order whatever is added, and each one's entries are sorted, a program's or a domain's together, so
//! adding one never moves the rest. Every entry is in exactly one group.

use std::cmp::Ordering;
use std::sync::LazyLock;

use althar_words::words;
use indexmap::{IndexMap, IndexSet};
use regex::Regex;

use crate::shared::repositories::remotes::hostname_of;

/// Which of the sandbox's lists: the commands that run with full access, or the sites reached without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxKind {
    Commands,
    Hosts,
}

/// A group of a list, by its English name, which also sorts and matches it, and what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub items: Vec<String>,
}

const THIS_MAC: &str = "This Mac";
const OTHER: &str = "Other";

/// A group's name as it shows; a site's group named by its owner or its domain shows as it is.
pub fn group_name(name: &str) -> String {
    let t = &words().app.settings.sandbox_groups;
    match name {
        "Tests" => t.tests,
        "Servers and apps" => t.servers_and_apps,
        "Builds and packages" => t.builds_and_packages,
        "Apple and Android" => t.apple_and_android,
        "Git" => t.git,
        THIS_MAC => t.this_mac,
        OTHER => t.other,
        own => own,
    }
    .to_owned()
}

/// As JavaScript's `localeCompare` has plain words: by their letters whatever their case, lower case first between two
/// that are the same but for it.
fn compare(a: &str, b: &str) -> Ordering {
    let folded = |of: &str| of.to_lowercase();
    folded(a).cmp(&folded(b)).then_with(|| b.cmp(a))
}

/* ---- commands ---- */

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandGroup {
    Tests,
    Servers,
    Builds,
    Apple,
    Git,
    ThisMac,
    Other,
}

impl CommandGroup {
    /// In the order they come.
    pub const ALL: [CommandGroup; 7] = [
        CommandGroup::Tests,
        CommandGroup::Servers,
        CommandGroup::Builds,
        CommandGroup::Apple,
        CommandGroup::Git,
        CommandGroup::ThisMac,
        CommandGroup::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CommandGroup::Tests => "Tests",
            CommandGroup::Servers => "Servers and apps",
            CommandGroup::Builds => "Builds and packages",
            CommandGroup::Apple => "Apple and Android",
            CommandGroup::Git => "Git",
            CommandGroup::ThisMac => THIS_MAC,
            CommandGroup::Other => OTHER,
        }
    }
}

/// A program's group, by what it is asked to do first where that says it.
fn group_of_program(program: &str, next: &str) -> CommandGroup {
    use CommandGroup::{Apple, Builds, Git, Other, Servers, Tests, ThisMac};
    match program {
        "vitest" | "jest" | "playwright" | "mocha" | "ava" | "cypress" | "pytest" => Tests,
        "vite" | "next" | "nuxt" | "astro" | "remix" | "storybook" => match next {
            "build" => Builds,
            _ => Servers,
        },
        "vp" | "react-scripts" => match next {
            "test" => Tests,
            "build" => Builds,
            _ => Servers,
        },
        "webpack" => match next {
            "serve" => Servers,
            _ => Builds,
        },
        "wrangler" => match next {
            "deploy" | "publish" => Builds,
            _ => Servers,
        },
        "webpack-dev-server" | "electron" | "docker" | "docker-compose" | "deno" => Servers,
        "cargo" => match next {
            "test" | "bench" => Tests,
            "run" => Servers,
            _ => Builds,
        },
        "go" => match next {
            "test" => Tests,
            "run" => Servers,
            _ => Builds,
        },
        "swift" => match next {
            "test" => Tests,
            _ => Builds,
        },
        // A package manager's own word: `npm test` tests, `yarn dev` serves, `npm install` builds.
        "npm" | "pnpm" | "yarn" | "bun" => match next {
            "test" => Tests,
            "start" | "dev" | "serve" | "preview" => Servers,
            _ => Builds,
        },
        "pip" | "uv" | "make" | "tsc" | "brew" => Builds,
        "xcrun" | "xcodebuild" | "simctl" | "pod" | "fastlane" | "security" | "codesign"
        | "emulator" | "adb" | "gradle" | "gradlew" | "expo" | "eas" | "react-native" => Apple,
        "git" | "gh" => Git,
        "open" | "osascript" | "ps" | "env" | "rm" | "kill" | "pkill" | "lsof" | "defaults"
        | "launchctl" | "caffeinate" | "pbcopy" | "pbpaste" => ThisMac,
        _ => Other,
    }
}

/// Runners that start the program named after them.
const RUNNERS: [&str; 4] = ["bunx", "npx", "pnpx", "uvx"];
/// Two-word runners: `bundle exec vite` runs vite.
const RUNNER_PAIRS: [&str; 9] = [
    "bundle exec",
    "bun x",
    "pnpm dlx",
    "pnpm exec",
    "yarn dlx",
    "npm exec",
    "poetry run",
    "uv run",
    "pipx run",
];
/// Package managers' script runs: `npm run test` runs the script test.
const SCRIPT_RUNS: [&str; 4] = ["npm run", "pnpm run", "yarn run", "bun run"];
/// Programs that run a file: `node scripts/e2e.ts` is about e2e.
const FILE_RUNNERS: [&str; 8] = [
    "node", "tsx", "ts-node", "python", "python3", "ruby", "deno run", "bun",
];
/// Flags that take the word after them: `env -u NAME`, `npx -p pkg`.
const TAKES_ONE: [&str; 7] = ["-u", "-C", "-S", "-p", "--package", "--unset", "--chdir"];

fn script_group(name: &str) -> CommandGroup {
    let says = |any: &[&str]| any.iter().any(|one| name.contains(one));
    if says(&["test", "e2e", "spec", "bench"]) {
        CommandGroup::Tests
    } else if says(&[
        "build", "bundle", "compile", "package", "install", "prebuild",
    ]) {
        CommandGroup::Builds
    } else {
        CommandGroup::Servers
    }
}

fn is_variable(word: &str) -> bool {
    static VARIABLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*=").expect("a pattern"));
    VARIABLE.is_match(word)
}

fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// The words after a runner's own flags and variables.
fn past_flags<'a>(words: &'a [&'a str]) -> &'a [&'a str] {
    let mut at = 0;
    while at < words.len() && (words[at].starts_with('-') || is_variable(words[at])) {
        at += if TAKES_ONE.contains(&words[at]) { 2 } else { 1 };
    }
    words.get(at..).unwrap_or_default()
}

/// What a command runs: its program, the word after it, and the script or file it runs where it runs one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub program: String,
    pub next: String,
    pub script: Option<String>,
}

pub fn program_of(command: &str) -> Program {
    let all: Vec<&str> = command.split_whitespace().collect();
    let mut words = all.as_slice();
    let of = |program: &str, next: &str, script: Option<&str>| Program {
        program: program.to_owned(),
        next: next.to_owned(),
        script: script.map(str::to_owned),
    };
    let word = |words: &[&str], at: usize| words.get(at).copied().unwrap_or_default().to_owned();
    // A runner starts the program after it, which may be a runner too, a few deep at most.
    for _ in 0..6 {
        while words.first().is_some_and(|word| is_variable(word)) {
            words = &words[1..];
        }
        let whole = word(words, 0);
        let first = base_name(&whole);
        let next = word(words, 1);
        let pair = format!("{first} {next}");
        let runs = if first == "env" || RUNNERS.contains(&first) {
            past_flags(words.get(1..).unwrap_or_default())
        } else if RUNNER_PAIRS.contains(&pair.as_str()) {
            words.get(2..).unwrap_or_default()
        } else {
            &[]
        };
        if !runs.is_empty() {
            words = runs;
            continue;
        }
        if SCRIPT_RUNS.contains(&pair.as_str()) && words.len() > 2 {
            return of(first, "run", Some(words[2]));
        }
        // A file run by its interpreter, or by itself (`./scripts/dev.sh`), is about what its path says.
        let by = if FILE_RUNNERS.contains(&pair.as_str()) {
            2
        } else {
            usize::from(FILE_RUNNERS.contains(&first))
        };
        if by > 0
            && let Some(file) = words.get(by)
            && !file.starts_with('-')
            && file.contains(['.', '/'])
        {
            return of(first, file, Some(file));
        }
        let ends = [".sh", ".js", ".mjs", ".cjs", ".ts", ".py", ".rb"];
        let script = whole.contains('/') && ends.iter().any(|end| whole.ends_with(end));
        return of(first, &next, script.then_some(whole.as_str()));
    }
    of(base_name(&word(words, 0)), &word(words, 1), None)
}

/// The group a command goes in.
pub fn command_group_of(command: &str) -> CommandGroup {
    let runs = program_of(command);
    match &runs.script {
        Some(script) => script_group(script),
        None => group_of_program(&runs.program, &runs.next),
    }
}

pub fn command_groups(commands: &[String]) -> Vec<Group> {
    let commands: IndexSet<&String> = commands.iter().collect();
    CommandGroup::ALL
        .into_iter()
        .filter_map(|group| {
            let mut items: Vec<(String, String)> = commands
                .iter()
                .filter(|one| command_group_of(one) == group)
                .map(|one| (program_of(one).program, (*one).clone()))
                .collect();
            items.sort_by(|a, b| compare(&a.0, &b.0).then_with(|| compare(&a.1, &b.1)));
            (!items.is_empty()).then(|| Group {
                name: group.as_str().to_owned(),
                items: items.into_iter().map(|(_, one)| one).collect(),
            })
        })
        .collect()
}

/* ---- sites ---- */

/// Who runs a site, by the name it ends with; the longest that fits wins.
const OWNERS: [(&str, &str); 31] = [
    ("github.com", "GitHub"),
    ("githubusercontent.com", "GitHub"),
    ("githubassets.com", "GitHub"),
    ("ghcr.io", "GitHub"),
    ("npmjs.org", "npm"),
    ("npmjs.com", "npm"),
    ("yarnpkg.com", "npm"),
    ("crates.io", "Rust"),
    ("rust-lang.org", "Rust"),
    ("rustup.rs", "Rust"),
    ("playwright.dev", "Playwright"),
    ("playwright.azureedge.net", "Playwright"),
    ("playwright.download.prss.microsoft.com", "Playwright"),
    ("nodejs.org", "Node"),
    ("bun.sh", "Bun"),
    ("pypi.org", "Python"),
    ("pythonhosted.org", "Python"),
    ("docker.io", "Docker"),
    ("docker.com", "Docker"),
    ("cocoapods.org", "Apple"),
    ("apple.com", "Apple"),
    ("expo.dev", "Expo"),
    ("expo.io", "Expo"),
    ("linear.app", "Linear"),
    ("clickup.com", "ClickUp"),
    ("trello.com", "Trello"),
    ("atlassian.net", "Jira"),
    ("atlassian.com", "Jira"),
    ("gitlab.com", "GitLab"),
    ("bitbucket.org", "Bitbucket"),
    ("localhost", "This Mac"),
];

/// Names under which each customer has a domain of its own: `you.vercel.app` is yours, not Vercel's.
const SHARED: [&str; 8] = [
    "github.io",
    "pages.dev",
    "workers.dev",
    "vercel.app",
    "netlify.app",
    "herokuapp.com",
    "fly.dev",
    "web.app",
];

/// Two-part endings a country's domains have: `shop.example.co.uk`'s domain is `example.co.uk`.
fn second_level(two: &str) -> bool {
    static ENDING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(co|com|org|net|ac|gov|edu|ne|or)\.[a-z]{2}$").expect("a pattern")
    });
    ENDING.is_match(two)
}

fn bare(host: &str) -> String {
    let host = host.to_lowercase();
    let host = host.strip_prefix("*.").unwrap_or(&host);
    host.strip_suffix('.').unwrap_or(host).to_owned()
}

/// A site's own domain: its last two names, or three under a shared or a country's two-part ending.
pub fn domain_of(host: &str) -> String {
    let host = bare(host);
    let names: Vec<&str> = host.split('.').collect();
    let last = names.last().copied().unwrap_or_default();
    if names.len() <= 2 || (!last.is_empty() && last.bytes().all(|one| one.is_ascii_digit())) {
        return host;
    }
    let two = names[names.len() - 2..].join(".");
    if SHARED.contains(&two.as_str()) || second_level(&two) {
        names[names.len() - 3..].join(".")
    } else {
        two
    }
}

/// Who runs a site, where it's one known; none for one that isn't.
pub fn owner_of(host: &str) -> Option<&'static str> {
    static ADDRESS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d{1,3}(\.\d{1,3}){3}$").expect("a pattern"));
    let name = bare(host);
    if ADDRESS.is_match(&name) {
        return name.starts_with("127.").then_some(THIS_MAC);
    }
    OWNERS
        .iter()
        .filter(|(suffix, _)| {
            name.strip_suffix(suffix)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'))
        })
        .max_by_key(|(suffix, _)| suffix.len())
        .map(|(_, owner)| *owner)
}

fn by_site(a: &str, b: &str) -> Ordering {
    compare(&domain_of(a), &domain_of(b))
        .then_with(|| a.len().cmp(&b.len()))
        .then_with(|| compare(a, b))
}

pub fn site_groups(hosts: &[String]) -> Vec<Group> {
    let mut owned: IndexMap<String, Vec<String>> = IndexMap::new();
    let mut domains: IndexMap<String, Vec<String>> = IndexMap::new();
    for one in hosts.iter().collect::<IndexSet<_>>() {
        match owner_of(one) {
            Some(owner) => owned.entry(owner.to_owned()),
            None => domains.entry(domain_of(one)),
        }
        .or_default()
        .push(one.clone());
    }
    let (several, single): (Vec<_>, Vec<_>) =
        domains.into_iter().partition(|(_, items)| items.len() > 1);
    let mut groups: Vec<_> = owned.into_iter().chain(several).collect();
    // This computer's own sites come last of those named.
    groups.sort_by(|(a, _), (b, _)| {
        (a == THIS_MAC)
            .cmp(&(b == THIS_MAC))
            .then_with(|| compare(a, b))
    });
    let other: Vec<String> = single.into_iter().flat_map(|(_, items)| items).collect();
    if !other.is_empty() {
        groups.push((OTHER.to_owned(), other));
    }
    groups
        .into_iter()
        .map(|(name, mut items)| {
            items.sort_by(|a, b| by_site(a, b));
            Group { name, items }
        })
        .collect()
}

pub fn groups_of(list: SandboxKind, values: &[String]) -> Vec<Group> {
    match list {
        SandboxKind::Commands => command_groups(values),
        SandboxKind::Hosts => site_groups(values),
    }
}

/// Where a typed entry would go, for the add field to say before it's added.
pub fn group_of_typed(list: SandboxKind, value: &str, all: &[String]) -> String {
    match list {
        SandboxKind::Commands => command_group_of(value).as_str().to_owned(),
        SandboxKind::Hosts => {
            let all: Vec<String> = all.iter().cloned().chain([value.to_owned()]).collect();
            site_groups(&all)
                .into_iter()
                .find(|group| group.items.iter().any(|one| one == value))
                .map_or_else(|| OTHER.to_owned(), |group| group.name)
        }
    }
}

/* ---- what is typed (the contract's `projects/sandbox.ts`) ---- */

/// A host as a sandbox's list takes it: its name alone, in lower case, from an address or a name with a port. None for
/// what isn't one host's name.
pub fn host_of(typed: &str) -> Option<String> {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[a-z0-9-]+(\.[a-z0-9-]+)+$").expect("a pattern"));
    let words = typed.trim().to_lowercase();
    if words.is_empty() || words.contains('*') {
        return None;
    }
    let name = hostname_of(&if words.contains("://") {
        words
    } else {
        format!("https://{words}")
    });
    (NAME.is_match(&name) || name == "localhost").then_some(name)
}

/// Whether a line that starts so runs outside its sandbox where its list names it: never one that starts with `bun`,
/// though `bunx` it does.
pub fn runs_outside(command: &str) -> bool {
    base_name(command.split_whitespace().next().unwrap_or_default()) != "bun"
}

/// A command as a sandbox's list takes it: how it starts, its words with single spaces. None for nothing, and for what
/// never runs outside the sandbox however it is listed.
pub fn command_start_of(typed: &str) -> Option<String> {
    let words = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = words.strip_suffix(" *").unwrap_or(&words);
    (!words.is_empty() && words != "*" && runs_outside(words)).then(|| words.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASES: [(&str, CommandGroup); 71] = [
        ("playwright", CommandGroup::Tests),
        ("vitest", CommandGroup::Tests),
        ("jest", CommandGroup::Tests),
        ("vp test", CommandGroup::Tests),
        ("bunx vp test run", CommandGroup::Tests),
        ("bunx vp test run --coverage", CommandGroup::Tests),
        ("bunx vp test bench --run", CommandGroup::Tests),
        (
            "bunx vp test run --config vite.agents.config.ts",
            CommandGroup::Tests,
        ),
        ("node scripts/e2e.ts", CommandGroup::Tests),
        ("npm run test", CommandGroup::Tests),
        ("electron", CommandGroup::Servers),
        ("node dist/althar.js", CommandGroup::Servers),
        ("node dist/althar-host.js", CommandGroup::Servers),
        ("node relay/main.ts", CommandGroup::Servers),
        ("bunx wrangler dev", CommandGroup::Servers),
        ("vp dev", CommandGroup::Servers),
        ("vite", CommandGroup::Servers),
        ("next dev", CommandGroup::Servers),
        ("next start", CommandGroup::Servers),
        ("astro dev", CommandGroup::Servers),
        ("nuxt dev", CommandGroup::Servers),
        ("storybook dev", CommandGroup::Servers),
        ("webpack serve", CommandGroup::Servers),
        ("react-scripts start", CommandGroup::Servers),
        ("docker", CommandGroup::Servers),
        ("docker-compose", CommandGroup::Servers),
        ("npm run dev", CommandGroup::Servers),
        ("npm run start", CommandGroup::Servers),
        (
            "$HOME/.cargo/bin/cargo run -- migrate",
            CommandGroup::Servers,
        ),
        ("$HOME/.cargo/bin/cargo run -- serve", CommandGroup::Servers),
        ("cargo fetch", CommandGroup::Builds),
        ("xcrun simctl", CommandGroup::Apple),
        ("xcrun devicectl", CommandGroup::Apple),
        ("xcrun xctrace", CommandGroup::Apple),
        ("xcodebuild", CommandGroup::Apple),
        ("pod install", CommandGroup::Apple),
        ("bundle exec pod install", CommandGroup::Apple),
        ("emulator", CommandGroup::Apple),
        ("gradle", CommandGroup::Apple),
        ("./gradlew", CommandGroup::Apple),
        ("expo run:ios", CommandGroup::Apple),
        ("expo run:android", CommandGroup::Apple),
        ("bunx expo start --dev-client", CommandGroup::Apple),
        ("npx expo prebuild -p ios", CommandGroup::Apple),
        (
            "security find-identity -v -p codesigning",
            CommandGroup::Apple,
        ),
        ("git submodule", CommandGroup::Git),
        ("git submodule update --init", CommandGroup::Git),
        ("rm -rf vendor/althar", CommandGroup::ThisMac),
        ("ps", CommandGroup::ThisMac),
        ("env -i", CommandGroup::ThisMac),
        ("open", CommandGroup::ThisMac),
        ("osascript", CommandGroup::ThisMac),
        ("CI=1 NODE_ENV=test vitest run", CommandGroup::Tests),
        ("env -u HOME FOO=1 jest", CommandGroup::Tests),
        ("npx -y playwright test", CommandGroup::Tests),
        (
            "npx -p @playwright/test playwright install",
            CommandGroup::Tests,
        ),
        ("bun x vite build", CommandGroup::Builds),
        ("pnpm dlx storybook dev", CommandGroup::Servers),
        ("npm test", CommandGroup::Tests),
        ("yarn dev", CommandGroup::Servers),
        ("npm install", CommandGroup::Builds),
        ("node_modules/.bin/vitest", CommandGroup::Tests),
        ("./scripts/e2e.sh", CommandGroup::Tests),
        ("./scripts/release-build.sh", CommandGroup::Builds),
        ("python3 manage.py runserver", CommandGroup::Servers),
        ("deno run server.ts", CommandGroup::Servers),
        ("cargo test", CommandGroup::Tests),
        ("go run ./cmd/api", CommandGroup::Servers),
        ("gh pr view", CommandGroup::Git),
        ("terraform", CommandGroup::Other),
        ("my-own-tool --flag", CommandGroup::Other),
    ];

    fn all(of: &[&str]) -> Vec<String> {
        of.iter().map(|one| (*one).to_owned()).collect()
    }

    #[test]
    fn a_command_goes_by_what_it_runs() {
        for (command, group) in CASES {
            assert_eq!(command_group_of(command), group, "{command}");
        }
        assert_eq!(program_of("CI=1 bunx --bun vite").program, "vite");
        assert_eq!(program_of("env -i").program, "env");
        assert_eq!(program_of("$HOME/.cargo/bin/cargo run").program, "cargo");
    }

    #[test]
    fn a_groups_commands_keep_a_program_together() {
        let groups = command_groups(&all(&[
            "vitest",
            "ps",
            "jest",
            "bunx vp test run",
            "vp test",
            "terraform",
            "vitest",
        ]));
        let names: Vec<_> = groups.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["Tests", THIS_MAC, OTHER]);
        assert_eq!(
            groups[0].items,
            all(&["jest", "vitest", "bunx vp test run", "vp test"])
        );
    }

    #[test]
    fn a_site_goes_by_who_runs_it() {
        assert_eq!(
            owner_of("playwright.download.prss.microsoft.com"),
            Some("Playwright")
        );
        assert_eq!(owner_of("api.github.com"), Some("GitHub"));
        assert_eq!(owner_of("notgithub.com"), None);
        assert_eq!(owner_of("127.0.0.1"), Some(THIS_MAC));
        assert_eq!(domain_of("shop.example.co.uk"), "example.co.uk");
        assert_eq!(domain_of("a.you.vercel.app"), "you.vercel.app");
        let groups = site_groups(&all(&[
            "localhost",
            "one.acme.dev",
            "acme.dev",
            "registry.npmjs.org",
            "alone.io",
        ]));
        let names: Vec<_> = groups.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["acme.dev", "npm", THIS_MAC, OTHER]);
        assert_eq!(groups[0].items, all(&["acme.dev", "one.acme.dev"]));
        assert_eq!(
            group_of_typed(SandboxKind::Hosts, "two.alone.io", &all(&["alone.io"])),
            "alone.io"
        );
    }

    #[test]
    fn what_is_typed_is_kept_as_the_list_has_it() {
        assert_eq!(
            host_of("https://API.acme.dev:8080/v1").as_deref(),
            Some("api.acme.dev")
        );
        assert_eq!(host_of("*.acme.dev"), None);
        assert_eq!(host_of("acme"), None);
        assert_eq!(
            command_start_of("  vp   test *").as_deref(),
            Some("vp test")
        );
        assert_eq!(command_start_of("bun test"), None);
        assert_eq!(command_start_of("bunx vp").as_deref(), Some("bunx vp"));
    }
}
