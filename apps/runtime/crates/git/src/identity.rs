//! Who a commit Althar makes for a task is written as (packages/runtime/src/kit/git/commitIdentity.ts). A repository's own
//! config wins over the person's global one, so a test identity (`T <t@t.test>`) that was ever written into a repository's
//! `.git/config`, which every worktree of it shares, is the author of every later commit of every task there, and the code
//! host shows it on the pull requests instead of the person. Where git resolves to what is plainly a test's, Althar says so
//! in the task's thread, naming the key, the value and the file it came from, and commits as itself instead: never as the
//! test's name, and never by changing the person's config.
//!
//! Git resolves the author and the committer each on its own, and in this order: the environment (`GIT_AUTHOR_EMAIL`), then
//! the role's own config key (`author.email`), then `user.email`. Each is resolved the same way here, and Althar's own
//! identity goes in through the environment, the one place nothing else outranks.

use std::collections::HashMap;
use std::path::Path;

use crate::commits::before_date;
use crate::environment::{Environment, Variables};
use crate::js;
use crate::paths;
use crate::runner::Git;

/// Where a value an environment variable gave came from.
const THE_ENVIRONMENT: &str = "the environment";

/// A value git resolved, and where it read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The value.
    pub value: String,
    /// The config key or the variable that gave it.
    pub key: String,
    /// The config file's path, or the environment.
    pub origin: String,
}

/// One role of a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Who made it.
    Author,
    /// Who committed it.
    Committer,
}

impl Role {
    /// Both roles, the author first.
    pub const ALL: [Self; 2] = [Self::Author, Self::Committer];

    fn key(self) -> &'static str {
        match self {
            Self::Author => "author",
            Self::Committer => "committer",
        }
    }

    fn upper(self) -> &'static str {
        match self {
            Self::Author => "AUTHOR",
            Self::Committer => "COMMITTER",
        }
    }
}

/// Which half of an identity.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Email,
}

impl Field {
    fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Email => "email",
        }
    }

    fn upper(self) -> &'static str {
        match self {
            Self::Name => "NAME",
            Self::Email => "EMAIL",
        }
    }
}

/// The variable git reads half of a role's identity from.
fn variable(role: Role, field: Field) -> String {
    format!("GIT_{}_{}", role.upper(), field.upper())
}

/// What git itself writes one role of a commit as (`git var GIT_AUTHOR_IDENT`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The name.
    pub name: String,
    /// The address.
    pub email: String,
}

/// One role of a commit in a folder: what git resolves it to, which is what is judged, and where each of its name and
/// email came from, which is what is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// What git resolves it to; none where it refuses to.
    pub resolved: Option<Resolved>,
    /// Where its name came from.
    pub name: Option<Source>,
    /// Where its address came from.
    pub email: Option<Source>,
}

/// Both roles of a commit, as git would write them in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// Who makes it.
    pub author: Person,
    /// Who commits it.
    pub committer: Person,
}

impl Identity {
    fn role(&self, role: Role) -> &Person {
        match role {
            Role::Author => &self.author,
            Role::Committer => &self.committer,
        }
    }
}

/// What a commit Althar makes in a folder runs with, and what to say about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committer {
    /// The environment for the commit: empty where git writes the person, Althar's own where it would write no one or a
    /// test.
    pub env: Variables,
    /// What to tell the person, where git's identity is a test's.
    pub warning: Option<String>,
}

/// Althar's own name, for one role of a commit, as the environment that outranks every config.
pub fn althar_as(role: Role) -> Variables {
    Variables::from([
        (variable(role, Field::Name), "Althar".to_owned()),
        (variable(role, Field::Email), "althar@localhost".to_owned()),
    ])
}

fn from_environment(environment: &Environment, role: Role, field: Field) -> Option<Source> {
    let key = variable(role, field);
    // Set though empty, it is still git's word for the role, over any config: so it is here.
    let value = environment.get(&key)?.to_owned();
    Some(Source {
        value,
        key,
        origin: THE_ENVIRONMENT.to_owned(),
    })
}

/// Every identity key in `git config --show-origin --get-regexp` output, with the file each came from: the last of a key
/// wins, as in git. A file in the folder's own repository is named from it (`.git/config`): said whole, so the person can
/// open it. Each line is `^([^\t\n]*)\t(\S+) ?(.*)$`.
pub fn configured_in(path: &Path, output: &str) -> HashMap<String, Source> {
    let mut keys = HashMap::new();
    // How much of the output is left after the last line read: a line starting before it is part of one read already.
    let mut left = output.len();
    for line in js::lines(output) {
        if line.len() > left {
            continue;
        }
        let (named, rest) = js::run(line, |c| !matches!(c, '\t' | '\n'));
        let Some(rest) = rest.strip_prefix('\t') else {
            continue;
        };
        let (key, rest) = js::run(rest, |c| !js::is_space(c));
        if key.is_empty() {
            continue;
        }
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        let value = js::line(rest);
        left = rest.len() - value.len();
        let key = key.to_lowercase();
        let origin = match named.strip_prefix("file:") {
            Some(file) => paths::resolve(path, file).to_string_lossy().into_owned(),
            None => named.to_owned(),
        };
        let source = Source {
            value: value.to_owned(),
            key: key.clone(),
            origin,
        };
        keys.insert(key, source);
    }
    keys
}

/// `Name <email> 1700000000 +0100`, as `git var` writes an identity: `^(.*?) <([^>]*)> \d+ [+-]\d{4}$`.
pub fn read_ident(said: &str) -> Option<Resolved> {
    let (who, _) = before_date(said)?;
    let start = who.rfind('>').map_or(0, |at| at + 1);
    let (at, _) = who.match_indices(" <").find(|(at, _)| at + 2 >= start)?;
    let name = who.get(..at)?;
    (js::line(name) == name).then_some(())?;
    Some(Resolved {
        name: name.to_owned(),
        email: who.get(at + 2..)?.to_owned(),
    })
}

impl Git {
    async fn configured(&self, path: &Path) -> HashMap<String, Source> {
        let args = [
            "config",
            "--show-origin",
            "--get-regexp",
            "^(user|author|committer)\\.(name|email)$",
        ];
        let found = self.outcome(path, args).await;
        configured_in(path, if found.is_ok() { &found.stdout } else { "" })
    }

    /// What git writes one role as here, with the environment's identity words over Althar's own: none where it refuses
    /// (an empty name).
    async fn resolved_in(
        &self,
        path: &Path,
        role: Role,
        environment: &Environment,
    ) -> Option<Resolved> {
        let words: Variables = Role::ALL
            .into_iter()
            .flat_map(|role| [variable(role, Field::Name), variable(role, Field::Email)])
            .filter_map(|name| {
                let value = environment.get(&name)?.to_owned();
                Some((name, value))
            })
            .collect();
        let asked = format!("GIT_{}_IDENT", role.upper());
        let said = self.outcome_with(words, path, ["var", &asked]).await;
        said.is_ok().then(|| read_ident(&said.stdout)).flatten()
    }

    /// Who git would write a commit as in a folder, each role as git itself resolves it, and where each value came from:
    /// the environment, the role's key, then `user.*`, as git reads them.
    pub async fn identity_in(&self, path: &Path, environment: &Environment) -> Identity {
        let (keys, author, committer) = tokio::join!(
            self.configured(path),
            self.resolved_in(path, Role::Author, environment),
            self.resolved_in(path, Role::Committer, environment),
        );
        let source = |role: Role, field: Field| {
            from_environment(environment, role, field)
                .or_else(|| {
                    keys.get(&format!("{}.{}", role.key(), field.key()))
                        .cloned()
                })
                .or_else(|| keys.get(&format!("user.{}", field.key())).cloned())
        };
        let person = |role: Role, resolved: Option<Resolved>| Person {
            resolved,
            name: source(role, Field::Name),
            email: source(role, Field::Email),
        };
        Identity {
            author: person(Role::Author, author),
            committer: person(Role::Committer, committer),
        }
    }

    /// The environment for a commit Althar makes in a folder, and what to say about it: for each role git would write a
    /// person as, nothing, so it is the person, as their own git commits are; for a role it would write a test as, or no
    /// one, Althar's own.
    pub async fn committer_identity(&self, path: &Path, environment: &Environment) -> Committer {
        let identity = self.identity_in(path, environment).await;
        Committer {
            env: althars_roles(&identity),
            warning: test_identity_warning(&identity),
        }
    }
}

/// Althar's own name, for each role git would write no one or a test as.
fn althars_roles(identity: &Identity) -> Variables {
    Role::ALL
        .into_iter()
        .filter(|role| {
            let person = identity.role(*role);
            is_unnamed(person) || !test_in(person).is_empty()
        })
        .flat_map(althar_as)
        .collect()
}

/// Whether half of an identity is plainly a test's: the name `T`, or an address on a `.test` domain, `@[^@\s]*\.test$` in
/// any case.
fn is_test(value: &str, field: Field) -> bool {
    let value = js::trim(value);
    if field == Field::Name {
        return value == "T";
    }
    let Some((_, domain)) = value.rsplit_once('@') else {
        return false;
    };
    let ends = domain
        .len()
        .checked_sub(".test".len())
        .and_then(|at| domain.get(at..))
        .is_some_and(|end| end.eq_ignore_ascii_case(".test"));
    ends && !domain.contains(js::is_space)
}

/// What of one role is plainly a test's, judged on what git resolves it to (`<t@t.test>` in a config is `t@t.test`): the
/// name `T`, or an address on a `.test` domain. Each is said by where it came from.
fn test_in(person: &Person) -> Vec<Source> {
    let Some(resolved) = &person.resolved else {
        return Vec::new();
    };
    [
        (Field::Name, &resolved.name, &person.name),
        (Field::Email, &resolved.email, &person.email),
    ]
    .into_iter()
    .filter(|(field, value, _)| is_test(value, *field))
    .map(|(field, value, source)| {
        source.clone().unwrap_or_else(|| Source {
            value: value.clone(),
            key: format!("user.{}", field.key()),
            origin: "git’s own default".to_owned(),
        })
    })
    .collect()
}

/// Whether git would write one role as no one Althar can stand behind: it refuses, or has no address for it.
fn is_unnamed(person: &Person) -> bool {
    person.email.is_none()
        || person
            .resolved
            .as_ref()
            .is_none_or(|resolved| resolved.email.is_empty())
}

/// Whatever of an identity is plainly a test's, each value once, though both roles read it.
pub fn test_identity_in(identity: &Identity) -> Vec<Source> {
    let mut seen: Vec<Source> = Vec::new();
    for source in Role::ALL.map(|role| test_in(identity.role(role))).concat() {
        let same = |was: &&mut Source| was.key == source.key && was.origin == source.origin;
        match seen.iter_mut().find(same) {
            Some(was) => *was = source,
            None => seen.push(source),
        }
    }
    seen
}

/// What to tell the person, where git's identity is a test's: each value with its key and where it came from, and how to
/// remove it. None where it is fine.
pub fn test_identity_warning(identity: &Identity) -> Option<String> {
    let bad = test_identity_in(identity);
    if bad.is_empty() {
        return None;
    }
    let found: Vec<String> = bad
        .iter()
        .map(|Source { value, key, origin }| {
            if origin == THE_ENVIRONMENT {
                format!("“{value}” from {key} in Althar’s environment")
            } else {
                format!("“{value}” ({key}) from {origin}")
            }
        })
        .collect();
    Some(format!(
        "Git here would write commits as a test’s identity ({}), not as you, so Althar commits as itself. Remove it with \
         git config --unset in that file; your own, in ~/.gitconfig, stays.",
        found.join(" and ")
    ))
}
