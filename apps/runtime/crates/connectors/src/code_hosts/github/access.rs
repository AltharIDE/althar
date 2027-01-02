//! What a GitHub connection can do. GitHub tells three kinds of token apart by what it says of them: Althar's GitHub App signs
//! in by the device flow; a classic token, or an OAuth app's such as gh's, comes with its scopes in a header; a fine-grained
//! token comes with none, and its permissions can't be read at all. Of those, only refusing a read shows: pull requests,
//! issues, statuses and Actions are each asked of a repository it sees, and a write is said to be unknown.

use althar_kit::js::trim;
use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, stream};

use super::answers::{FullName, RepositoryAnswer, User};
use super::{HEADERS, repo_path};
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState, RepositoryAccess,
    SignedInBy,
};
use crate::checks::probe::{
    Answer, Asking, PushAnswer, Reached, probe, push_answer, reach_line, stopped, unreadable,
};
use crate::credentials::Credential;
use crate::dates::{date_parse, iso};
use crate::http::without_trailing_slashes;
use crate::json::Num;
use crate::model::Account;
use crate::products::classic_token_page;
use crate::products::escapes::encode_component;
use crate::shape::{Shape, shape};

/// How many pages of a hundred an App's installations, or an installation's repositories, are asked for at most.
const PAGES_ASKED: usize = 20;

/// How many repositories are asked about at once.
const AT_ONCE: usize = 4;

shape! {
    struct Login { login: String }

    /// Where Althar's GitHub App is installed for the person signed in: on which owner, and on all its repositories or some.
    struct Installation {
        id: Num,
        account: Option<Login>,
        repository_selection: String,
    }

    struct Installations { installations: Vec<Installation> }

    /// The repositories an installation of some is let into.
    struct InstallationRepositories { repositories: Vec<FullName> }
}

althar_kit::js::patterns! {
    /// GitHub's time a token runs out.
    EXPIRES = new(r"^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2}) (UTC|[+-]\d{2}:?\d{2})$");
    /// Where a token is authorized for an owner that signs in with SAML.
    SSO = new(r"^required; url=(\S+)");
    /// GitHub's refusal of an OAuth app an owner keeps out.
    RESTRICTED = any_case(r"OAuth App access restrictions");
}

/// GitHub's time a token runs out (`2027-01-08 00:00:00 UTC`, `2023-03-08 13:28:54 +0100`) as an ISO time; none when it isn't
/// one.
pub fn expiry_of(said: Option<&str>) -> Option<String> {
    let [_, date, time, zone] = EXPIRES.exec::<4>(trim(said?))?;
    let zone = match zone? {
        "UTC" => "Z".to_owned(),
        zone => {
            let (hours, minutes) = (zone.get(..3)?, zone.get(zone.len() - 2..)?);
            format!("{hours}:{minutes}")
        }
    };
    iso(date_parse(&format!("{}T{}{zone}", date?, time?))?)
}

/// Why the App's reach there isn't known: its installations, or the repositories of one, run past what is asked for.
fn too_many() -> AccessReason {
    AccessReason::Failed {
        message: "GitHub lists more of where Althar is installed than Althar reads, so whether it reaches this isn’t known"
            .to_owned(),
    }
}

/// How GitHub signs a connection in, as far as it tells.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    App,
    Fine,
    Classic,
}

/// A repository it sees: its owner as GitHub spells it, whether the account may push there (GitHub says so only to some), and
/// its default branch.
#[derive(Clone)]
struct Found {
    path: Vec<String>,
    owner: String,
    push: Option<bool>,
    branch: String,
}

/// A list, and whether all of it was read.
struct Listed<T> {
    items: Vec<T>,
    complete: bool,
}

/// Where the App is installed, and what of each owner's it reaches there.
struct Installed {
    installations: Result<Listed<Installation>, AccessReason>,
    /// The repositories an installation of some is let into, by its id.
    chosen: Vec<(Num, Result<Listed<String>, AccessReason>)>,
}

/// Whether the App reaches a repository.
enum Coverage {
    Yes,
    No,
    /// GitHub didn't say.
    Unsaid(AccessReason),
}

fn line(need: AccessNeed, state: AccessState, reason: Option<AccessReason>) -> AccessLine {
    AccessLine {
        reason,
        ..AccessLine::new(need, state)
    }
}

fn unsaid(need: AccessNeed) -> AccessLine {
    line(need, AccessState::Unknown, Some(AccessReason::Unreadable))
}

fn ok(need: AccessNeed) -> AccessLine {
    AccessLine::new(need, AccessState::Ok)
}

fn no(need: AccessNeed, reason: AccessReason) -> AccessLine {
    line(need, AccessState::No, Some(reason))
}

/// A check of one connection, once GitHub said who it signs in as.
struct Checking<'a> {
    input: &'a AccessInput,
    api: &'a str,
    web: &'a str,
    kind: Kind,
    scopes: Option<Vec<String>>,
    /// Where a token is put right: a classic one in the list of classic tokens.
    settings: String,
}

/// What GitHub is asked, with the headers every call carries.
async fn ask(input: &AccessInput, url: &str) -> Answer {
    let asking = Asking {
        headers: HEADERS,
        query: None,
    };
    probe(input, url, asking).await
}

impl Installed {
    fn covers(&self, path: &[String]) -> Coverage {
        let installs = match &self.installations {
            Ok(installs) => installs,
            Err(reason) => return Coverage::Unsaid(reason.clone()),
        };
        let owner = path.first().map(|owner| owner.to_lowercase());
        let on = |one: &&Installation| {
            let login = one
                .account
                .as_ref()
                .map(|account| account.login.to_lowercase());
            login.unwrap_or_default() == owner.clone().unwrap_or_default()
        };
        let past = |complete: bool| {
            if complete {
                Coverage::No
            } else {
                Coverage::Unsaid(too_many())
            }
        };
        let Some(install) = installs.items.iter().find(on) else {
            return past(installs.complete);
        };
        if install.repository_selection == "all" {
            return Coverage::Yes;
        }
        let chosen = self.chosen.iter().find(|(id, _)| *id == install.id);
        match chosen {
            None => Coverage::Unsaid(unreadable()),
            Some((_, Err(reason))) => Coverage::Unsaid(reason.clone()),
            Some((_, Ok(chosen))) if chosen.items.contains(&path.join("/").to_lowercase()) => {
                Coverage::Yes
            }
            Some((_, Ok(chosen))) => past(chosen.complete),
        }
    }
}

impl Checking<'_> {
    fn repo(&self, path: &[String]) -> String {
        format!("{}{}", self.api, repo_path(path))
    }

    async fn ask(&self, url: &str) -> Answer {
        ask(self.input, url).await
    }

    /// Where the token's own access is changed; the App's is nowhere of the person's.
    fn token_settings(&self) -> Option<String> {
        (self.kind != Kind::App).then(|| self.settings.clone())
    }

    /// Every page of a list GitHub gives a hundred at a time, or why it couldn't be read.
    async fn every_page<A: Shape, B>(
        &self,
        upto: &str,
        items: impl Fn(A) -> Vec<B>,
    ) -> Result<Listed<B>, AccessReason> {
        let mut all = Vec::new();
        for page in 1..=PAGES_ASKED {
            let answer = self.ask(&format!("{upto}{page}")).await;
            if !answer.answered() {
                return Err(answer.failed());
            }
            let read = items(answer.read::<A>().ok_or_else(unreadable)?);
            // A page short of a hundred is the last.
            let last = read.len() < 100;
            all.extend(read);
            if last {
                return Ok(Listed {
                    items: all,
                    complete: true,
                });
            }
        }
        // More than it asks for: what isn't among them may be on a page it didn't ask.
        Ok(Listed {
            items: all,
            complete: false,
        })
    }

    /// Where the App is installed, asked of GitHub itself: a repository's own answer can't say, since GitHub shows a public
    /// one to any token, and hides a private one for more reasons than the App's absence. An installation on some of an
    /// owner's repositories names them. None for a token that isn't the App's.
    async fn installed(&self) -> Option<Installed> {
        let input = self.input;
        if self.kind != Kind::App || input.repositories.is_empty() {
            return None;
        }
        let owner = |path: &Vec<String>| path.first().cloned().unwrap_or_default().to_lowercase();
        let owners: Vec<String> = input.repositories.iter().map(owner).collect();
        let at = format!("{}/user/installations", self.api);
        let installations = self
            .every_page(
                &format!("{at}?per_page=100&page="),
                |read: Installations| read.installations,
            )
            .await;
        let mut chosen = Vec::new();
        for install in installations.iter().flat_map(|all| &all.items) {
            let login = install.account.as_ref().map(|one| one.login.to_lowercase());
            if install.repository_selection == "all" || !owners.contains(&login.unwrap_or_default())
            {
                continue;
            }
            let at = format!("{at}/{}/repositories?per_page=100&page=", install.id);
            let named = |read: InstallationRepositories| {
                let names = read.repositories.into_iter();
                names.map(|one| one.full_name.to_lowercase()).collect()
            };
            chosen.push((install.id, self.every_page(&at, named).await));
        }
        Some(Installed {
            installations,
            chosen,
        })
    }

    /// What it finds of one repository, or why it doesn't see it.
    async fn seen(
        &self,
        path: &[String],
        installed: Option<&Installed>,
    ) -> Result<Found, AccessReason> {
        let answer = self.ask(&self.repo(path)).await;
        let owner = path.first().cloned().unwrap_or_default();
        match installed.map_or(Coverage::Yes, |installed| installed.covers(path)) {
            Coverage::Yes => {}
            Coverage::No => {
                let slug = self.input.app_slug.as_ref();
                let url = slug.map(|slug| format!("{}/apps/{slug}/installations/new", self.web));
                return Err(AccessReason::NotInstalled { owner, url });
            }
            Coverage::Unsaid(reason) => return Err(reason),
        }
        if answer.answered() {
            let found: RepositoryAnswer = answer.read().ok_or_else(unreadable)?;
            let spelt = found.full_name.split('/').next();
            return Ok(Found {
                path: path.to_vec(),
                owner: spelt.map_or(owner, str::to_owned),
                push: found.permissions.and_then(|can| can.push),
                branch: found.default_branch,
            });
        }
        // The App is installed there, so a repository it doesn't see is one that isn't there for this account.
        if answer.status == 404 {
            return Err(AccessReason::Unseen {
                names: vec![path.join("/")],
                url: self.token_settings(),
            });
        }
        if answer.status == 403 && !answer.limited() {
            let sso = answer.headers.get("x-github-sso").unwrap_or_default();
            if let Some([_, Some(url)]) = SSO.exec::<2>(&sso) {
                let url = url.to_owned();
                return Err(AccessReason::Sso { owner, url });
            }
            if RESTRICTED.test(&answer.message) {
                return Err(AccessReason::Restricted { owner });
            }
        }
        Err(answer.failed())
    }

    fn has_repo_scope(&self) -> bool {
        self.scopes.iter().flatten().any(|scope| scope == "repo")
    }

    fn lacks_repo(&self) -> AccessReason {
        AccessReason::Scope {
            scope: "repo".to_owned(),
            url: Some(self.settings.clone()),
        }
    }

    /// A line a classic token's `repo` scope decides.
    fn by_scope(&self, need: AccessNeed) -> AccessLine {
        if self.has_repo_scope() {
            ok(need)
        } else {
            no(need, self.lacks_repo())
        }
    }

    /// Why a fine-grained token's read was refused, by the permission its page names; none where it wasn't.
    fn refused_for(&self, answer: &Answer, permission: &str) -> Option<AccessReason> {
        if answer.troubled() {
            return Some(answer.failed());
        }
        (answer.status == 403).then(|| AccessReason::Permission {
            permission: permission.to_owned(),
            url: Some(self.settings.clone()),
        })
    }

    /// A fine-grained token's line for a write, from a read of the same permission: no where it was refused, and unknown
    /// otherwise.
    async fn write_of(&self, need: AccessNeed, url: &str, permission: &str) -> AccessLine {
        let refused = self.refused_for(&self.ask(url).await, permission);
        refused.map_or_else(|| unsaid(need), |reason| no(need, reason))
    }

    /// A fine-grained token's checks: check runs, which GitHub gives it none of, then the commit's statuses and Actions' runs.
    async fn checks_of(&self, found: &Found) -> AccessLine {
        let need = AccessNeed::Checks;
        let here = self.repo(&found.path);
        let head = format!("{here}/commits/{}", encode_component(&found.branch));
        let runs = self.ask(&format!("{head}/check-runs?per_page=1")).await;
        if runs.troubled() {
            return no(need, runs.failed());
        }
        if runs.status == 403 {
            let url = classic_token_page(self.web);
            return no(need, AccessReason::NoCheckRuns { url });
        }
        let statuses = self.ask(&format!("{head}/status")).await;
        if let Some(reason) = self.refused_for(&statuses, "Commit statuses") {
            return no(need, reason);
        }
        let actions = self.ask(&format!("{here}/actions/runs?per_page=1")).await;
        let refused = self.refused_for(&actions, "Actions");
        refused.map_or_else(|| ok(need), |reason| no(need, reason))
    }

    /// What pushing to a repository it sees comes to: the account's role there, a classic token's scope, then what git's own
    /// first question of a push was answered.
    async fn pushes(&self, found: &Found) -> RepositoryAccess {
        let path = found.path.join("/");
        let outcome = |state, reason, account_push| RepositoryAccess {
            path: path.clone(),
            state,
            reason,
            account_push,
        };
        // What GitHub said of the account there, kept apart from what it didn't say.
        let refused = |reason| outcome(AccessState::No, Some(reason), Some(found.push));
        if found.push == Some(false) {
            return refused(AccessReason::Role {
                role: None,
                names: Some(vec![path.clone()]),
            });
        }
        if self.scopeless() {
            return refused(self.lacks_repo());
        }
        // Signed in as a push is: a public one reads with any token, and GitHub's own answers say what the account may do,
        // not what this token may, so only this shows a token kept to reading, or made for another owner.
        let credential = &self.input.credential;
        let authorization = match credential {
            Credential::Bearer { .. } => credential.as_git_user("x-access-token"),
            _ => credential.authorization(),
        };
        let git_url = format!("{}/{path}.git", self.web);
        match push_answer(self.input, &git_url, authorization).await {
            PushAnswer::No => refused(AccessReason::NoPush {
                names: vec![path.clone()],
                url: self.token_settings(),
            }),
            PushAnswer::Unsaid if self.kind == Kind::Fine => {
                outcome(AccessState::Unknown, Some(AccessReason::Unreadable), None)
            }
            _ => outcome(AccessState::Ok, None, None),
        }
    }

    fn scopeless(&self) -> bool {
        self.kind == Kind::Classic && !self.has_repo_scope()
    }

    /// The push line, from what each repository's pushing came to.
    fn push_line(&self, outcomes: Vec<RepositoryAccess>, reaches: bool) -> AccessLine {
        let need = AccessNeed::Push;
        let named = |of: fn(&AccessReason) -> bool| -> Vec<String> {
            let refused = outcomes.iter().filter(|one| one.state == AccessState::No);
            let refused = refused.filter(|one| one.reason.as_ref().is_some_and(of));
            refused.map(|one| one.path.clone()).collect()
        };
        let by_role = named(|reason| matches!(reason, AccessReason::Role { .. }));
        let by_token = named(|reason| matches!(reason, AccessReason::NoPush { .. }));
        let all_ok =
            || !outcomes.is_empty() && outcomes.iter().all(|one| one.state == AccessState::Ok);
        let said = if !by_role.is_empty() {
            // Where GitHub says the account itself may not push, no token of it may: which repositories, by their owner and
            // name.
            let names = Some(by_role);
            no(need, AccessReason::Role { role: None, names })
        } else if self.scopeless() {
            // A classic token without repo says so by its scope, which is what puts it right.
            self.by_scope(need)
        } else if !by_token.is_empty() {
            let url = self.token_settings();
            let names = by_token;
            no(need, AccessReason::NoPush { names, url })
        } else if self.kind == Kind::App && !reaches {
            // The App's push is its registration's, but where it reaches none of the repositories, nothing is known of them
            // yet.
            unsaid(need)
        } else if self.kind != Kind::Fine || all_ok() {
            ok(need)
        } else {
            unsaid(need)
        };
        AccessLine {
            repositories: (!outcomes.is_empty()).then_some(outcomes),
            ..said
        }
    }

    /// What it may do of pull requests, checks and issues, each its own line.
    async fn other_lines(&self, first: Option<&Found>, reaches: bool) -> Vec<AccessLine> {
        let needs = [AccessNeed::Changes, AccessNeed::Checks, AccessNeed::Issues];
        let first = match (self.kind, first) {
            (Kind::Classic, _) => return needs.map(|need| self.by_scope(need)).into(),
            // The App's permissions are its registration's, so they hold wherever it is installed; where it reaches none of
            // the repositories, nothing is known of them yet.
            (Kind::App, _) if reaches => return needs.map(ok).into(),
            (Kind::App, _) | (Kind::Fine, None) => return needs.map(unsaid).into(),
            (Kind::Fine, Some(first)) => first,
        };
        let here = self.repo(&first.path);
        let changes = format!("{here}/pulls?per_page=1&state=all");
        let issues = format!("{here}/issues?per_page=1");
        vec![
            self.write_of(AccessNeed::Changes, &changes, "Pull requests")
                .await,
            self.checks_of(first).await,
            self.write_of(AccessNeed::Issues, &issues, "Issues").await,
        ]
    }
}

/// Asks each of these at once, so many at a time, and gives what they said in their order.
async fn each<T>(all: Vec<BoxFuture<'_, T>>) -> Vec<T> {
    stream::iter(all).buffered(AT_ONCE).collect().await
}

/// What a connection to GitHub can do.
pub fn access_github(input: &AccessInput) -> BoxFuture<'_, AccessReport> {
    Box::pin(check(input))
}

async fn check(input: &AccessInput) -> AccessReport {
    let api = without_trailing_slashes(&input.api_url);
    let web = without_trailing_slashes(&input.web_url);
    let me = ask(input, &format!("{api}/user")).await;
    let account = |reason| stopped(vec![no(AccessNeed::Account, reason)]);
    if !me.answered() {
        return account(me.refusal());
    }
    let Some(user) = me.read::<User>() else {
        return account(unreadable());
    };
    let scopes = me.headers.get("x-oauth-scopes").map(|said| {
        let scopes = said.split(',').map(trim).filter(|scope| !scope.is_empty());
        scopes.map(str::to_owned).collect::<Vec<_>>()
    });
    let kind = match &scopes {
        _ if input.auth == SignedInBy::DeviceFlow => Kind::App,
        None => Kind::Fine,
        Some(_) => Kind::Classic,
    };
    // Where a person's tokens are listed: fine-grained ones on github.com; on a company's own server, which may predate them,
    // classic ones.
    let settings = if kind == Kind::Classic || web != "https://github.com" {
        format!("{web}/settings/tokens")
    } else {
        format!("{web}/settings/personal-access-tokens")
    };
    let checking = Checking {
        input,
        api,
        web,
        kind,
        scopes,
        settings,
    };

    let installed = checking.installed().await;
    let installed = installed.as_ref();
    let checking = &checking;
    let mut asking: Vec<BoxFuture<'_, Reached<Found>>> = Vec::new();
    for path in &input.repositories {
        asking.push(Box::pin(async move {
            let seen = checking.seen(path, installed).await;
            let path = path.clone();
            Reached { path, seen }
        }));
    }
    let reached = each(asking).await;
    let seen: Vec<&Found> = reached
        .iter()
        .filter_map(|one| one.seen.as_ref().ok())
        .collect();
    let owners = super::rules::unique(seen.iter().map(|found| found.owner.clone())).join(", ");
    let mut lines = vec![AccessLine {
        fact: Some(user.login.clone()),
        ..ok(AccessNeed::Account)
    }];
    if !reached.is_empty() {
        lines.push(reach_line(
            &reached,
            Some(owners).filter(|all| !all.is_empty()),
        ));
    }
    let reaches = !seen.is_empty() || input.repositories.is_empty();

    // Only where a task's work is pushed: a fork's own, never the repository it came from, which it only reads.
    let named = |path: &[String]| path.join("/").to_lowercase();
    let to: Option<Vec<String>> = input
        .pushes
        .as_ref()
        .map(|pushes| pushes.iter().map(|path| named(path)).collect());
    // Each one's own outcome, asked as git asks before a push.
    let mut asking: Vec<BoxFuture<'_, RepositoryAccess>> = Vec::new();
    for found in &seen {
        let to = to.as_ref();
        if to.is_none_or(|to| to.contains(&named(&found.path))) {
            asking.push(Box::pin(checking.pushes(found)));
        }
    }
    let outcomes = each(asking).await;
    lines.push(checking.push_line(outcomes, reaches));
    lines.extend(checking.other_lines(seen.first().copied(), reaches).await);

    let reached = reached.iter().filter(|one| one.seen.is_ok());
    let said = me.headers.get("github-authentication-token-expiration");
    AccessReport {
        account: Some(Account {
            id: user.id.to_string(),
            login: user.login,
            name: user.name.flatten(),
            workspace: None,
        }),
        lines,
        expires_at: expiry_of(said.as_deref()),
        scopes: checking.scopes.clone(),
        reached: Some(reached.map(|one| one.path.join("/")).collect()),
    }
}
