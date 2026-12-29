//! Where the person keeps keys, tokens and sign-ins, and which requests read them.
//!
//! Agents inherit the person's code-host identity (ADR-097). Direct commands meet the same irreversible rules as
//! Althar's tools. Explicit credential reads, including the keychain, remain refused in every role.
//!
//! Reading credentials is what no project can change (ADR-013), and the keychain and git's helpers aren't all of them:
//! people keep keys, tokens and sign-ins in plain files under their home folder too. A request that names one, as a path
//! it reads or writes or as a word of a command, is refused for every role, whatever the project allows. This holds only
//! for what reaches Althar, and only for what a request names: a command that finds such a file itself (`grep -r token
//! ~`) isn't seen, and a command an agent's sandbox runs without asking never reaches Althar (docs/plans/safety-pass.md).

use super::{
    Folder, Following, HOME_WORD, climbs, paths_in_word, real_from, unsettled_anywhere,
    walk_folders,
};
use crate::context::{Kept, RuleContext, RuleId};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns, starts_with_any_case};
use crate::paths::Paths;
use crate::programs::subcommands_of;
use crate::request::PermissionRequest;
use crate::shell::{line_readings, name_of, readings};
use crate::system::{Asked, Machine, Platform, System};

const CREDENTIALS_REFUSED: &str = "Agents don't read the person's credentials or the keychain. Althar reaches the code host for the task; tell the person what's needed.";

const SECRETS_REFUSED: &str = "Agents don't read the person's keys, tokens or sign-ins, such as ~/.ssh, ~/.aws or ~/.npmrc. Tell the person what's needed.";

/// Where people keep keys, tokens and sign-ins under their home folder, as paths from it: a file, or a folder and
/// everything in it: `SECRET_PLACES` of packages/provider-adapters/src/registry/secrets.ts, which a test holds this to.
pub const SECRET_PLACES: [&str; 29] = [
    ".ssh",
    ".aws",
    ".azure",
    ".config/gcloud",
    ".kube",
    ".docker/config.json",
    ".gnupg",
    ".password-store",
    ".netrc",
    ".git-credentials",
    // Git's credential store where XDG_CONFIG_HOME isn't set, its passwords in plain text.
    ".config/git/credentials",
    ".npmrc",
    ".pypirc",
    ".gem/credentials",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".config/gh",
    ".config/glab-cli",
    ".config/hub",
    ".vault-token",
    ".terraform.d/credentials.tfrc.json",
    ".pgpass",
    ".my.cnf",
    ".boto",
    ".s3cfg",
    "Library/Keychains",
    ".local/share/keyrings",
    ".claude/.credentials.json",
    ".codex/auth.json",
];

/// The code hosts' own tools' folders, which an agent's sandboxed commands read, as those tools start with the person's
/// sign-in (`CLI_SIGN_INS`): a command or a read that names one is still refused by the rules.
pub const CLI_SIGN_INS: [&str; 3] = [".config/gh", ".config/glab-cli", ".config/hub"];

/// Where keys and sign-ins are kept that an agent's sandboxed commands don't read: all but the code hosts' tools' own
/// (`SANDBOX_SECRETS`).
pub fn sandbox_secrets() -> impl Iterator<Item = &'static str> {
    let places = SECRET_PLACES.into_iter();
    places.filter(|place| !CLI_SIGN_INS.contains(place))
}

patterns! {
    /// What of `security` reads no secret, and changes nothing: the identities a build signs with (`find-identity`),
    /// certificates, which are public, which keychains there are, and decoding a signed file (`cms -D`, a provisioning
    /// profile). Any other subcommand, or any word before it, may read a password or a key, or change the keychain.
    SECURITY_LOOKS = new(r"^(find-identity|find-certificate|list-keychains|show-keychain-info|verify-cert|cms|error|help)$");
    /// `list-keychains -s` sets the search list.
    SETS_KEYCHAINS = new(r"^-[a-z]*s");
    /// `cms -S` signs with a key from the keychain.
    SIGNS = new(r"^-[a-zA-Z]*S");
    /// What of `~/.ssh` holds no secret: public keys, the hosts it knows, and its config.
    SSH_PUBLIC = new(r"^\.ssh\/([^/]*\.pub|known_hosts(\.old)?|config|authorized_keys)$");
    ENV_FILE = new(r"^\.env(\.[\w.-]+)?$");
    ENV_EXAMPLE = new(r"\.(example|sample|template|dist|defaults?)$");
}

/// Whether `security`'s words only look: a subcommand that reads no secret, and none of its options that set or sign.
fn security_looks(args: &[String]) -> bool {
    let subcommand = js::word(args, 0);
    let options = js::rest(args, 1);
    SECURITY_LOOKS.test(subcommand)
        && match subcommand {
            "list-keychains" => !options.iter().any(|arg| SETS_KEYCHAINS.test(arg)),
            "cms" => !options.iter().any(|arg| SIGNS.test(arg)),
            _ => true,
        }
}

/// Why an agent may not run a command that reads credentials: the keychain's `security`, or git's credential helpers.
pub(crate) fn credential_reason(words: &[String], effort: &Effort) -> Option<&'static str> {
    let program = name_of(js::word(words, 0));
    let refused = match program {
        "security" => !security_looks(js::rest(words, 1)),
        "gh" | "glab" => {
            let shows = words.iter().any(|word| word == "--show-token");
            subcommands_of(words, effort)
                .iter()
                .any(|(command, action)| *command == "auth" && (shows || *action == "token"))
        }
        "git" => {
            // Git's own options before its command, and their values: `git -C dir -c k=v credential fill`.
            let mut index = 1;
            while js::word(words, index).starts_with('-') {
                index += match js::word(words, index) {
                    "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--exec-path" => 2,
                    _ => 1,
                };
            }
            js::word(words, index).starts_with("credential")
        }
        program => program.starts_with("git-credential"),
    };
    refused.then_some(CREDENTIALS_REFUSED)
}

/// Whether a place, as a path from the home folder, is where a secret is kept.
fn secret_from_home(from_home: &str, system: &System) -> bool {
    let paths = &system.paths;
    if from_home.is_empty() || climbs(paths, from_home) || paths.is_absolute(from_home) {
        return false;
    }
    let fold = |path: &str| {
        if system.caseless {
            path.to_lowercase()
        } else {
            path.to_owned()
        }
    };
    let path = fold(&from_home.replace(paths.separator(), "/"));
    !SSH_PUBLIC.test(&path)
        && SECRET_PLACES.iter().any(|place| {
            path.strip_prefix(&fold(place))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// Whether a path, named from a folder, is where a secret is kept: as written, and with symlinks followed, to a file not there yet too.
fn secret_path(path: &str, cwd: &str, system: &System, asked: &Asked<'_>) -> bool {
    let System { paths, home, .. } = system;
    let full = paths.resolve(&[cwd, &HOME_WORD.replaced(path, home)]);
    let real = |path: &str| real_from(paths, path, |path| asked.disk(path)?.real_path(path));
    let from_home = |from: &str, to: &str| {
        if system.caseless {
            paths.relative(&from.to_lowercase(), &to.to_lowercase())
        } else {
            paths.relative(from, to)
        }
    };
    secret_from_home(&from_home(home, &full), system)
        || secret_from_home(&from_home(&real(home), &real(&full)), system)
}

/// The home folder named anywhere in a line, quoted or inside `$(…)` too, with the path that follows it.
fn home_mentions<'a>(text: &'a str, home: &str) -> Vec<&'a str> {
    let with_slashes = home.replace('\\', "/");
    let mut names = vec![
        "~",
        "$HOME",
        "${HOME}",
        "$env:USERPROFILE",
        "$env:HOME",
        "%USERPROFILE%",
    ];
    // A home folder at the root would match every absolute path; then only `~` and `$HOME` name it. Windows's either way round.
    if home != "/" {
        names.extend([home, &with_slashes]);
    }
    let mut mentions = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = js::from(text, at);
        let named = names
            .iter()
            .filter_map(|name| starts_with_any_case(rest, name))
            .find(|length| matches!(js::byte(rest, *length), Some(b'/' | b'\\')));
        let Some(length) = named else {
            at += js::char_at(text, at).map_or(1, char::len_utf8);
            continue;
        };
        let from = at + length + 1;
        let to = js::from(text, from)
            .find(|c: char| js::is_space(c) || "'\"`;|&<>()".contains(c))
            .map_or(text.len(), |found| from + found);
        mentions.push(js::slice(text, from, to));
        at = to;
    }
    mentions
}

/// How to follow a line's `cd`s where the task's own places aren't known.
struct FromAnywhere<'a> {
    system: &'a System,
    asked: &'a Asked<'a>,
}

impl Following for FromAnywhere<'_> {
    fn resolve(&self, from: Option<&str>, path: &str) -> Option<String> {
        let paths = self.paths();
        let target = HOME_WORD.replaced(path, &self.system.home);
        if paths.is_absolute(&target) {
            Some(paths.resolve(&[&target]))
        } else {
            from.map(|from| paths.resolve(&[from, &target]))
        }
    }
    fn paths(&self) -> &Paths {
        &self.system.paths
    }
    fn is_folder(&self, path: &str) -> bool {
        self.asked
            .disk(path)
            .is_some_and(|disk| disk.is_folder(path))
    }
    fn unknown(&self) -> String {
        self.system.paths.root(&self.system.home).to_owned()
    }
    fn unsettled(&self, word: &str) -> bool {
        unsettled_anywhere(word)
    }
}

/// Why a command line may not run because it names where the person keeps a secret, or nothing: as [`command_reason`], on
/// a machine, for a person at home in `home` on a `platform`, or as the machine has them.
pub fn secret_command_reason(
    text: &str,
    cwd: Option<&str>,
    platform: Option<Platform>,
    home: Option<&str>,
    machine: &Machine,
) -> Option<&'static str> {
    let asked = Asked::of(machine);
    let reason = command_reason(text, cwd, &machine.system(platform, home), &asked);
    if asked.effort.is_over() {
        return Some(SECRETS_REFUSED);
    }
    reason
}

/// Why a command line may not run because it names where the person keeps a secret, or nothing. Each command's words are
/// read from the folder it runs in, after any `cd`; where that isn't known (`cwd` none), only paths named from the home
/// folder or the root count. A line read whole too, so a path inside quotes or `$(…)` counts.
pub(crate) fn command_reason(
    text: &str,
    cwd: Option<&str>,
    system: &System,
    asked: &Asked<'_>,
) -> Option<&'static str> {
    let System { paths, home, .. } = system;
    asked.effort.spend(text.len());
    let mentioned = home_mentions(text, home).into_iter().any(|from_home| {
        secret_from_home(&from_home.replace(['/', '\\'], paths.separator()), system)
    });
    if mentioned {
        return Some(SECRETS_REFUSED);
    }
    // There a file's bare name is a secret's (`cd / && cd home/alice/.ssh && cat id_ed25519`), as `cd ~/.ssh` says.
    let in_secret = |folders: &[Folder]| {
        folders.iter().any(|folder| {
            folder
                .at
                .as_deref()
                .is_some_and(|at| secret_path(at, paths.separator(), system, asked))
        })
    };
    // Where Althar can't read a `cd`, a path could be from anywhere, the home folder too.
    let names = |folder: &Folder, path: &str| {
        let at = folder.at.as_deref();
        ((at.is_some() || HOME_WORD.starts(path) || paths.is_absolute(path))
            && secret_path(path, at.unwrap_or(paths.separator()), system, asked))
            || (folder.blind && secret_path(path, home, system, asked))
    };
    let mut refused = false;
    let following = FromAnywhere { system, asked };
    for line in line_readings(text, system, &asked.effort) {
        let last = walk_folders(
            &line,
            cwd,
            false,
            &following,
            &asked.effort,
            |written, folders| {
                refused = refused
                    || in_secret(folders)
                    || readings(written).iter().any(|words| {
                        js::rest(words, 1)
                            .iter()
                            .flat_map(|word| paths_in_word(word))
                            .any(|path| folders.iter().any(|folder| names(folder, path)))
                    });
            },
        );
        if refused || in_secret(&last) {
            return Some(SECRETS_REFUSED);
        }
    }
    None
}

/// Why a request may not go ahead because it reads or writes where the person keeps a secret, or nothing.
pub(crate) fn secret_reason(
    request: &PermissionRequest,
    cwd: Option<&str>,
    system: &System,
    asked: &Asked<'_>,
) -> Option<&'static str> {
    // A sandbox's network request names a host, not a command: nothing in it runs.
    if request.runs()
        && request.network_host().is_none()
        && command_reason(&request.command(), cwd, system, asked).is_some()
    {
        return Some(SECRETS_REFUSED);
    }
    let paths = &system.paths;
    request
        .every_path()
        .iter()
        .any(|path| {
            (cwd.is_some() || HOME_WORD.starts(path) || paths.is_absolute(path))
                && secret_path(path, cwd.unwrap_or(paths.separator()), system, asked)
        })
        .then_some(SECRETS_REFUSED)
}

/// Why a request reads a secret, its paths read from the worktree's top and from where the agent says its shell is,
/// either of which may be where it runs: a false or stale record of the shell can't hide a key it reads.
pub(crate) fn secret_of(
    request: &PermissionRequest,
    context: &RuleContext,
    system: &System,
    asked: &Asked<'_>,
) -> Option<&'static str> {
    std::iter::once(&context.worktree)
        .chain(&context.shell)
        .find_map(|cwd| secret_reason(request, Some(cwd), system, asked))
}

/// A `.env` file, which holds a project's secrets; not one that only shows what goes in it (`.env.example`).
pub(crate) fn env_file(path: &str) -> bool {
    let name = js::after_last_slash(path);
    ENV_FILE.test(name) && !ENV_EXAMPLE.test(name)
}

/// A `.env` file outside the task's worktree, which the person keeps: it asks, whoever else would answer.
pub(crate) fn env_kept(path: &str) -> Kept {
    Kept::new(
        format!(
            "Reading {path}, outside the task's worktree, always asks: a .env file holds the person's secrets."
        ),
        RuleId::Outside,
    )
}

#[cfg(test)]
mod held {
    use super::SECRET_PLACES;

    /// The places are the TypeScript's, which `reachVectors.test.ts` keeps.
    #[test]
    fn are_where_the_typescript_says() {
        let kept: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/vectors/reach.json")).unwrap();
        let secrets = kept.iter().find(|case| case["name"] == "secrets").unwrap();
        assert_eq!(serde_json::json!(SECRET_PLACES), secrets["output"]);
    }
}
