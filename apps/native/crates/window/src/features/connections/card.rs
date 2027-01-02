//! What the walk in to a service says (the words of the renderer's `features/connections/ConnectFlow.tsx`): its ways in,
//! each step's heading, and the check's lines, what stands in the way and what puts it right. What draws them is
//! `flow_view`.

use althar_contract::{
    AccessLine, AccessLineRepositoryState, AccessNeed, AccessReason, CliSignIn, CliSignInTool,
    ConnectPlace, Product, Service,
};
use althar_words::dates::{self, Day};
use althar_words::types::AppConnectionsConnectFlow;
use althar_words::words;
use jiff::{Timestamp, tz::TimeZone};

use super::walk::Shown;
use super::ways::{StepKind, Way, WayKind, host_of, owner_of, places_at, places_of};
use crate::shared::words::{hosts_code, service_name};

pub fn text() -> &'static AppConnectionsConnectFlow {
    &words().app.connections.connect_flow
}

fn refs(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).collect()
}

fn once(words: impl Iterator<Item = String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for one in words {
        if !kept.contains(&one) {
            kept.push(one);
        }
    }
    kept
}

/// A product as the wire names it, which some words are picked by.
pub fn product_id(product: Product) -> &'static str {
    match product {
        Product::Github => "github",
        Product::Gitlab => "gitlab",
        Product::BitbucketCloud => "bitbucket_cloud",
        Product::BitbucketDc => "bitbucket_dc",
        Product::Linear => "linear",
        Product::JiraCloud => "jira_cloud",
        Product::JiraDc => "jira_dc",
        Product::Trello => "trello",
        Product::Clickup => "clickup",
    }
}

/// A product as it answers at an address: a company's own server, or a Jira site.
pub fn answers_as(product: Product) -> &'static str {
    match product {
        Product::Github => "GitHub Enterprise Server",
        Product::Gitlab => "GitLab",
        Product::BitbucketCloud => "Bitbucket",
        Product::BitbucketDc => "Bitbucket Data Center",
        Product::Linear => "Linear",
        Product::JiraCloud => "Jira Cloud",
        Product::JiraDc => "Jira Data Center",
        Product::Trello => "Trello",
        Product::Clickup => "ClickUp",
    }
}

/// gh or glab, as the person runs it.
pub fn tool_name(cli: &CliSignIn) -> &'static str {
    match cli.tool {
        CliSignInTool::Gh => "gh",
        CliSignInTool::Glab => "glab",
    }
}

/// The repositories of some places by their paths, each once.
pub fn paths_in(places: &[ConnectPlace]) -> Vec<String> {
    once(
        places
            .iter()
            .flat_map(|place| place.repositories.iter().cloned()),
    )
}

/// The same; on GitHub, whose token is made for one owner, by name where they share it.
pub fn repositories_in(places: &[ConnectPlace]) -> Vec<String> {
    let paths = paths_in(places);
    let github = places.iter().all(|place| place.product == Product::Github);
    if !github || owner_of(places).is_none() {
        return paths;
    }
    paths
        .into_iter()
        .map(|path| {
            path.split_once('/')
                .map(|(_, name)| name.to_owned())
                .unwrap_or_default()
        })
        .collect()
}

pub fn projects_in(places: &[ConnectPlace]) -> Vec<String> {
    once(places.iter().map(|place| place.project.clone()))
}

/// A day, as a sentence says it, in the words' own locale: 1 November 2026.
pub fn long_date(iso: &str) -> String {
    iso.parse::<Timestamp>()
        .map(|at| {
            let day = TimeZone::system().to_datetime(at).date();
            dates::day_in(words().tag, day, Day::LongMonthYear)
        })
        .unwrap_or_default()
}

pub fn minutes_left(iso: Option<&str>, now: Timestamp) -> Option<f64> {
    let at = iso?.parse::<Timestamp>().ok()?;
    let left = (at.as_millisecond() - now.as_millisecond()) as f64 / 60_000.;
    Some(left.round().max(0.))
}

const HOSTED: [&str; 3] = [
    "https://github.com",
    "https://gitlab.com",
    "https://bitbucket.org",
];

fn is_hosted(web_url: &str) -> bool {
    HOSTED.contains(&web_url) || ["https://linear.app", "https://trello.com"].contains(&web_url)
}

/// The line under the card's heading on the ways in: what it is for.
pub fn for_line(service: Service, places: &[ConnectPlace]) -> String {
    let t = text();
    if places.is_empty() {
        return if hosts_code(service) {
            t.hosts_for
        } else {
            t.trackers_for
        }
        .to_owned();
    }
    let (projects, paths) = (projects_in(places), paths_in(places));
    if paths.len() > 2 {
        return t.for_many(&refs(&projects), paths.len() as f64);
    }
    let instances = once(places.iter().map(|place| place.web_url.clone()));
    let server = match instances.as_slice() {
        [only] if !HOSTED.contains(&only.as_str()) => Some(host_of(only)),
        _ => None,
    };
    t.for_repositories(&refs(&projects), &refs(&paths), server.as_deref())
}

/// A way in's title and line; `home` is the computer the window's workspace is on, where a sign-in is kept.
pub fn way_words(way: &Way, shown: &Shown, home: &str) -> (String, String) {
    let t = text();
    let service = service_name(shown.service);
    let web_url = way.web_url.as_deref().unwrap_or_default();
    let host = host_of(web_url);
    let said = |title: &str, line: &str| (title.to_owned(), line.to_owned());
    match &way.kind {
        WayKind::Browser => {
            let places = places_at(places_of(shown.guide.as_deref()), way.product, web_url);
            let line = match (way.product, owner_of(&places)) {
                (Product::Github, Some(owner)) => t.approve_then_let(&owner),
                (Product::Gitlab, _) => t.in_your_browser(&host),
                _ => t.approve.to_owned(),
            };
            (t.continue_with(service), line)
        }
        WayKind::Cli(cli) => (
            t.use_cli(tool_name(cli)),
            if web_url == HOSTED[0] {
                t.cli_here(&cli.account, home)
            } else {
                t.cli_at(&host, &cli.account)
            },
        ),
        WayKind::Token if shown.again.is_some() => (t.new_token.to_owned(), t.made_on(&host)),
        WayKind::Token => match way.product {
            Product::BitbucketCloud => said(t.atlassian_token, t.atlassian_line),
            Product::Linear => said(t.linear_key, t.linear_line),
            Product::Clickup => said(t.clickup_token, t.clickup_line),
            Product::Github => (t.make_token.to_owned(), t.token_page("GitHub")),
            _ => (t.make_token.to_owned(), t.token_page(&host)),
        },
        WayKind::Key => said(t.trello_key, t.trello_line),
        WayKind::Server(place) => {
            let line = t.server_line(place.as_ref().map_or(&host, |place| &place.project));
            (host, line)
        }
        WayKind::Site => said(t.site, t.site_line),
    }
}

/// A step's heading.
pub fn step_title(shown: &Shown, step: StepKind, way: &Way) -> String {
    let t = text();
    let service = service_name(shown.service);
    let product = shown
        .instance
        .as_ref()
        .map_or(way.product, |instance| instance.product);
    let way_url = way.web_url.as_deref().unwrap_or_default();
    let host = host_of(
        shown
            .instance
            .as_ref()
            .map_or(way_url, |instance| &instance.web_url),
    );
    let again = shown.again.is_some();
    match step {
        StepKind::Code => t.type_code(service),
        StepKind::Install => {
            let places = places_at(places_of(shown.guide.as_deref()), product, way_url);
            t.let_in(owner_of(&places).as_deref().unwrap_or(service))
        }
        StepKind::Approve => t.approve_on(service),
        StepKind::Cli => t.use_cli(match &way.kind {
            WayKind::Cli(cli) => tool_name(cli),
            _ => "gh",
        }),
        StepKind::Server => match &way.kind {
            WayKind::Server(Some(place)) => t.projects_service(&place.project, service),
            _ => t.own_service(service),
        },
        StepKind::Site => t.site_title.to_owned(),
        StepKind::Key => t.trello_key_title.to_owned(),
        StepKind::Make => match product {
            Product::BitbucketCloud => t.make_atlassian.to_owned(),
            Product::JiraCloud if again => t.make_new_atlassian.to_owned(),
            Product::JiraCloud => t.make_atlassian.to_owned(),
            Product::Linear => t.make_linear.to_owned(),
            Product::Clickup => t.make_click_up.to_owned(),
            Product::Github if host == "github.com" => t.make_on("GitHub"),
            _ => t.make_on(&host),
        },
        StepKind::Allow => t.allow_title.to_owned(),
        StepKind::Paste => match product {
            Product::Linear => t.paste_key,
            Product::Trello => t.paste_trello,
            _ if again => t.paste_new_token,
            _ => t.paste_token,
        }
        .to_owned(),
        StepKind::Check => check_title(shown, product),
    }
}

/// How a line of the check stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Can {
    Can,
    Cannot,
    Unknown,
    Checking,
    Waiting,
}

/// A line of the check, as the card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckLine {
    pub id: String,
    pub text: String,
    pub state: Can,
    pub fact: Option<String>,
    pub why: Option<String>,
}

/// The lines a product's check has, in its order, before the service has said anything: no server on a hosted service, no
/// reach where no repositories are known.
fn needs_of(product: Product, hosted: bool, reaches: bool) -> Vec<AccessNeed> {
    use AccessNeed::*;
    let needs: &[AccessNeed] = match product {
        Product::Github => &[Account, Reach, Push, Changes, Checks, Issues],
        Product::Gitlab => &[Server, Account, Reach, Push, Changes, Checks, Issues],
        Product::BitbucketCloud => &[Account, Reach, Push, Changes, Checks],
        Product::BitbucketDc => &[Server, Account, Reach, Push, Changes],
        Product::Linear | Product::Clickup => &[Account, Read, Comment, Move],
        Product::JiraCloud | Product::JiraDc => &[Site, Account, Read, Comment, Move],
        Product::Trello => &[Key, Account, Read, Comment, Move],
    };
    needs
        .iter()
        .copied()
        .filter(|need| (*need != Server || !hosted) && (*need != Reach || reaches))
        .collect()
}

/// A line of the check, as the walk says it.
fn line_text(need: AccessNeed, product: Product, shown: &Shown, repositories: &[String]) -> String {
    let t = &text().needs;
    let id = product_id(product);
    match need {
        AccessNeed::Server => t.server.to_owned(),
        AccessNeed::Site => t.site.to_owned(),
        AccessNeed::Key => t.key.to_owned(),
        AccessNeed::Account => t.account(
            id,
            service_name(shown.service),
            shown
                .instance
                .as_ref()
                .is_none_or(|instance| is_hosted(&instance.web_url)),
        ),
        AccessNeed::Reach if repositories.is_empty() => t.reach_all.to_owned(),
        AccessNeed::Reach => t.reach(&refs(repositories)),
        AccessNeed::Push => t.push.to_owned(),
        AccessNeed::Changes => t.changes(id),
        AccessNeed::Checks => t.checks(id),
        AccessNeed::Issues => t.issues.to_owned(),
        AccessNeed::Read => t.read(id),
        AccessNeed::Comment => t.comment(id),
        AccessNeed::Move => t.r#move(id),
    }
}

/// Why a line isn't ok, in the walk's words.
fn why_of(reason: &AccessReason, service: &str) -> String {
    let t = &text().why;
    match reason {
        AccessReason::Refused(_) => t.refused(service),
        AccessReason::Scope(reason) => t.scope(&reason.scope),
        AccessReason::Permission(reason) => t.permission(&reason.permission),
        AccessReason::Role(reason) => match reason.names.as_deref() {
            Some(names) if !names.is_empty() => t.read_only(&refs(names)),
            _ => t.role(reason.role.as_deref()),
        },
        AccessReason::Unseen(reason) => t.unseen(&refs(&reason.names)),
        AccessReason::NoPush(reason) => t.no_push(&refs(&reason.names)),
        AccessReason::NotInstalled(reason) => t.not_installed(&reason.owner),
        AccessReason::Restricted(reason) => t.restricted(&reason.owner),
        AccessReason::Sso(reason) => t.sso(&reason.owner),
        AccessReason::NoCheckRuns(_) => t.no_check_runs.to_owned(),
        AccessReason::Unreadable(_) => t.unreadable(service),
        AccessReason::Failed(reason) => reason.message.clone(),
    }
}

/// A reach's level, as Bitbucket's API says it: a fact of its own, beside the repositories.
fn level_of(fact: &str) -> Option<&'static str> {
    let levels = &text().levels;
    match fact {
        "read" => Some(levels.read),
        "write" => Some(levels.write),
        "admin" => Some(levels.admin),
        _ => None,
    }
}

/// What was found, at a line's end, as the walk says it.
fn fact_of(line: &AccessLine, product: Product) -> Option<String> {
    if let Some(count) = &line.count {
        return Some(text().counted(product_id(product), count.0));
    }
    let fact = line.fact.as_deref()?;
    let level = (line.need == AccessNeed::Reach)
        .then(|| level_of(fact))
        .flatten();
    Some(level.unwrap_or(fact).to_owned())
}

fn need_id(need: AccessNeed) -> String {
    serde_json::to_value(need)
        .ok()
        .and_then(|need| need.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The check's lines, as they stand: being asked, as the service said, or stopped at a token it didn't take.
pub fn check_lines(shown: &Shown, product: Product) -> Vec<CheckLine> {
    let service = service_name(shown.service);
    let web_url = shown
        .instance
        .as_ref()
        .map(|instance| instance.web_url.clone())
        .unwrap_or_default();
    let places = places_at(places_of(shown.guide.as_deref()), product, &web_url);
    // What the check reaches, by owner and name where there are two at most, so the owner isn't a fact beside it.
    let (whole, names) = (paths_in(&places), repositories_in(&places));
    let few = whole.len() <= 2;
    let said = |need: AccessNeed| CheckLine {
        id: need_id(need),
        text: line_text(
            need,
            product,
            shown,
            if need == AccessNeed::Reach && few {
                &whole
            } else {
                &names
            },
        ),
        state: Can::Can,
        fact: None,
        why: None,
    };
    if let Some(check) = &shown.check {
        // A reason already said on a line above isn't said again under the next.
        let mut told: Vec<String> = Vec::new();
        return check
            .lines
            .iter()
            .map(|line| {
                let plain_reach = line.need == AccessNeed::Reach
                    && few
                    && line.count.is_none()
                    && level_of(line.fact.as_deref().unwrap_or_default()).is_none();
                let state = match line.state {
                    AccessLineRepositoryState::Ok => Can::Can,
                    AccessLineRepositoryState::No => Can::Cannot,
                    AccessLineRepositoryState::Unknown => Can::Unknown,
                };
                let why = line
                    .reason
                    .as_ref()
                    .filter(|_| state != Can::Can)
                    .map(|reason| why_of(reason, service))
                    .filter(|why| !told.contains(why));
                told.extend(why.clone());
                CheckLine {
                    state,
                    fact: (!plain_reach && state != Can::Cannot)
                        .then(|| fact_of(line, product))
                        .flatten(),
                    why,
                    ..said(line.need)
                }
            })
            .collect();
    }
    // Trello's key goes only with a token made for it: Althar's app signs in without one.
    let browser = shown
        .way
        .as_ref()
        .is_some_and(|(way, _)| way.kind == WayKind::Browser);
    needs_of(product, is_hosted(&web_url), !places.is_empty())
        .into_iter()
        .filter(|need| *need != AccessNeed::Key || !browser)
        .map(|need| {
            let line = said(need);
            // Known before the service is asked: the server answered, the site, the key typed.
            let known = match need {
                AccessNeed::Server | AccessNeed::Site => Some(host_of(&web_url)),
                AccessNeed::Key => Some(format!("····{}", last(shown.key.trim(), 4))),
                AccessNeed::Account if shown.refused.is_none() => shown
                    .connection
                    .as_ref()
                    .map(|made| made.login.clone())
                    .filter(|login| !login.is_empty()),
                _ => None,
            };
            if known.is_some() {
                return CheckLine {
                    fact: known,
                    ..line
                };
            }
            if shown.refused.is_some() && need == AccessNeed::Account {
                return CheckLine {
                    state: Can::Cannot,
                    why: Some(text().why.refused(service)),
                    ..line
                };
            }
            let waits = shown.refused.is_some() || shown.check_error.is_some();
            CheckLine {
                state: if waits { Can::Waiting } else { Can::Checking },
                ..line
            }
        })
        .collect()
}

/// A word's last letters.
pub fn last(word: &str, letters: usize) -> String {
    let skip = word.chars().count().saturating_sub(letters);
    word.chars().skip(skip).collect()
}

/// A token, without its middle: github_pat_11ABX····7Qx.
pub fn token_shown(token: &str) -> String {
    let first = |letters: usize| token.chars().take(letters).collect::<String>();
    if token.chars().count() <= 14 {
        format!("{}····", first(4))
    } else {
        format!("{}····{}", first(16), last(token, 3))
    }
}

/// The first line the connection can't do, if any.
pub fn first_no(shown: &Shown) -> Option<&AccessLine> {
    shown
        .check
        .as_ref()?
        .lines
        .iter()
        .find(|line| line.state == AccessLineRepositoryState::No)
}

fn check_title(shown: &Shown, product: Product) -> String {
    let t = text();
    let service = service_name(shown.service);
    let id = product_id(product);
    let didnt = || {
        if shown.again.is_none() {
            t.didnt_take(service)
        } else {
            t.didnt_work.to_owned()
        }
    };
    if shown.refused.is_some() {
        return didnt();
    }
    if shown.check_error.is_some() {
        return t.didnt_answer(service);
    }
    let Some(check) = &shown.check else {
        return t.checking.to_owned();
    };
    let Some(no) = first_no(shown) else {
        if shown.again.is_some() && shown.service == Service::Jira {
            return t.is_back(service);
        }
        let account = check
            .lines
            .iter()
            .find(|line| line.need == AccessNeed::Account)
            .and_then(|line| line.fact.clone())
            .or_else(|| shown.connection.as_ref().map(|made| made.login.clone()))
            .unwrap_or_default();
        // Linear's account is the person and the workspace: who you · Northwind.
        return match account.rsplit_once(" · ") {
            Some((_, workspace)) if product == Product::Linear => t.connected_to(workspace),
            _ => t.connected_as(&account),
        };
    };
    match (no.need, &no.reason) {
        (AccessNeed::Account, _) => didnt(),
        (AccessNeed::Server | AccessNeed::Site | AccessNeed::Key, _) => t.didnt_answer(service),
        (AccessNeed::Reach, Some(AccessReason::Restricted(reason))) => {
            t.restricted_title(&reason.owner)
        }
        (AccessNeed::Reach, Some(AccessReason::Sso(reason))) => t.sso_title(&reason.owner),
        (AccessNeed::Reach, _) => t.cant_see.to_owned(),
        (AccessNeed::Push, Some(AccessReason::Role(reason))) => match reason.names.as_deref() {
            Some(names) if !names.is_empty() => t.cant_push_to(&refs(names)),
            _ => t.role_cant_push.to_owned(),
        },
        (AccessNeed::Push, _) => t.cant_push.to_owned(),
        (AccessNeed::Changes, _) => t.cant_open(id),
        (AccessNeed::Checks, Some(AccessReason::NoCheckRuns(_))) => t.cant_read_runs.to_owned(),
        (AccessNeed::Checks, _) => t.cant_read_checks.to_owned(),
        (AccessNeed::Issues | AccessNeed::Read, _) => t.cant_read_issues.to_owned(),
        (_, Some(AccessReason::Role(_))) => t.role_cant_change.to_owned(),
        (_, _) => t.cant_change_issues.to_owned(),
    }
}

/// A press that puts right what a connection can't do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FixPress {
    /// Its settings, on the service's page.
    Change(String),
    /// A new token's page, and the paste step after it.
    Remake(String),
    PasteAnother,
    /// Another of the ways in, by its id: a token instead of a sign-in its owner restricts.
    TokenInstead(String),
    Authorize {
        owner: String,
        url: String,
    },
    ClassicToken(String),
    Fork(String),
    CheckAgain,
    AsItIs,
}

/// How to put right the first thing a connection can't do: the words, past two repositories the list of them, and the
/// presses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fix {
    pub note: Option<String>,
    pub names: Vec<String>,
    pub presses: Vec<FixPress>,
}

pub fn fix_of(shown: &Shown, line: &AccessLine, product: Product) -> Fix {
    use FixPress::{AsItIs, Change, CheckAgain, PasteAnother, Remake};
    let t = &text().fix;
    let service = service_name(shown.service);
    let settings = shown
        .check
        .as_ref()
        .map(|check| check.settings.clone())
        .unwrap_or_default();
    let remake = shown
        .instance
        .as_ref()
        .and_then(|instance| instance.token_page.clone())
        .map(Remake);
    let github = product == Product::Github;
    let row = |note: Option<String>, presses: Vec<Option<FixPress>>| Fix {
        note,
        names: Vec::new(),
        presses: presses.into_iter().flatten().collect(),
    };
    let listed = |note: String, names: &[String], presses: Vec<Option<FixPress>>| Fix {
        names: names.to_vec(),
        ..row(Some(note), presses)
    };
    let (again, as_is) = (Some(CheckAgain), Some(AsItIs));
    let Some(reason) = &line.reason else {
        return row(None, vec![again, as_is]);
    };
    match reason {
        AccessReason::Refused(_) => row(None, vec![remake, Some(PasteAnother)]),
        AccessReason::Scope(reason) if github => row(
            Some(t.github_scope(&reason.scope)),
            vec![
                Some(Change(reason.url.clone().unwrap_or(settings))),
                again,
                as_is,
            ],
        ),
        AccessReason::Scope(reason) => {
            row(Some(t.remake(service, &reason.scope)), vec![remake, as_is])
        }
        AccessReason::Permission(reason) => row(
            Some(t.github_set(&reason.permission, line.need == AccessNeed::Checks)),
            vec![
                Some(Change(reason.url.clone().unwrap_or(settings))),
                again,
                as_is,
            ],
        ),
        AccessReason::Unseen(reason) => match reason.url.clone().filter(|_| github) {
            Some(url) => listed(
                t.github_add(&refs(&reason.names)),
                &reason.names,
                vec![Some(Change(url)), again, as_is],
            ),
            None => row(None, vec![again, as_is]),
        },
        AccessReason::NoPush(reason) => {
            let owner = reason
                .names
                .first()
                .and_then(|name| name.split('/').next())
                .unwrap_or_default();
            // Althar's app: its owners let it write there; a token: given write access on its page, or one made that has
            // it.
            match &reason.url {
                None => listed(t.app_push(owner), &reason.names, vec![again, as_is]),
                Some(url) => listed(
                    if github {
                        t.github_push(&refs(&reason.names), owner)
                    } else {
                        t.push(service)
                    },
                    &reason.names,
                    vec![Some(Change(url.clone())), again, as_is],
                ),
            }
        }
        AccessReason::NotInstalled(_) => row(None, vec![again, as_is]),
        AccessReason::Restricted(reason) => row(
            Some(t.restricted(&reason.owner)),
            vec![
                shown
                    .ways
                    .iter()
                    .find(|way| way.kind == WayKind::Token)
                    .map(|way| FixPress::TokenInstead(way.id.clone())),
                again,
                as_is,
            ],
        ),
        AccessReason::Sso(reason) => row(
            Some(t.sso(&reason.owner)),
            vec![
                Some(FixPress::Authorize {
                    owner: reason.owner.clone(),
                    url: reason.url.clone(),
                }),
                again,
                as_is,
            ],
        ),
        AccessReason::NoCheckRuns(reason) => row(
            Some(t.classic.to_owned()),
            vec![Some(FixPress::ClassicToken(reason.url.clone())), as_is],
        ),
        AccessReason::Role(reason) => match reason.names.as_deref() {
            Some(names) if !names.is_empty() => {
                // One repository on GitHub: its own fork page, a press away.
                let fork = match (names, &shown.instance) {
                    ([only], Some(instance)) if github => {
                        Some(FixPress::Fork(format!("{}/{only}/fork", instance.web_url)))
                    }
                    _ => None,
                };
                listed(t.read_only(&refs(names)), names, vec![fork, again, as_is])
            }
            _ => row(Some(t.role.to_owned()), vec![again, as_is]),
        },
        AccessReason::Unreadable(_) => row(None, vec![as_is]),
        AccessReason::Failed(reason) => row(Some(reason.message.clone()), vec![again, as_is]),
    }
}
