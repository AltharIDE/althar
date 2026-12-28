//! A project's rules by revision, what new projects start with, how long work goes on alone and the person's instructions,
//! held to the TypeScript's (packages/runtime/tests/policy/policyVectors.test.ts).
#![cfg(unix)]

#[path = "../../store/tests/support/mod.rs"]
mod support;

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::instructions;
use althar_rt_place::policy::revisions::{
    self, Reviser, RulesChange, Said, seed_rules, starting_rules,
};
use althar_rt_place::policy::rules::ProjectRules;
use althar_rt_place::settings::{new_project_defaults, plans_and_reviews};
use althar_rt_store::{ActError, Instance, ReadError};
use althar_rules::always::AlwaysRule;
use althar_rules::context::Mode;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use support::home::{Home, PERSON, PROJECT, list};
use support::vectors;

const SYSTEM: &str = "act_00000000000000000000000000000002";

fn instance() -> Instance {
    Instance {
        workspace_id: "ws_00000000000000000000000000000001".to_owned(),
        device_id: "dev_00000000000000000000000000000001".to_owned(),
        person_id: PERSON.to_owned(),
        system_id: SYSTEM.to_owned(),
        coordinator_id: PERSON.to_owned(),
    }
}

fn mode(mode: Mode) -> &'static str {
    match mode {
        Mode::Rules => "rules",
        Mode::Coordinator => "coordinator",
        Mode::Ask => "ask",
        Mode::Allow => "allow",
    }
}

fn json(value: &impl Serialize) -> Json {
    Json::parse(&serde_json::to_string(value).unwrap()).unwrap()
}

fn read_as<T: DeserializeOwned>(value: &Json) -> T {
    serde_json::from_str(&value.text()).unwrap()
}

/// The same whatever order each object's fields are in.
#[track_caller]
fn same(name: &str, mine: &Json, theirs: &Json) {
    assert_eq!(mine.canonical(), theirs.canonical(), "{name}");
}

#[test]
fn a_revisions_rules_read_as_they_hold() {
    let read = vectors("policies.json");
    for case in read.iter().filter(|case| case.name.starts_with("read: ")) {
        let rules = ProjectRules::read(&case.input.text()).unwrap();
        let set = rules.rule_set();
        let commands = set.commands.iter().map(|rule| {
            let exact = rule.is_exact().then_some("exact");
            fields! { "pattern" => &rule.pattern, "decision" => json(&rule.decision), "match" if exact }
        });
        let resolves =
            [None, Some(true), Some(false)].map(|task| rules.resolves_conflicts_for(task));
        let resolves = [rules.resolves_conflicts()].into_iter().chain(resolves);
        let mine = fields! {
            "set" => fields! {
                "mode" => mode(set.mode),
                "ask" => json(&set.ask),
                "never" => json(&set.never),
                "allow" => json(&set.allow),
                "commands" => Json::List(commands.collect()),
                "web" => set.web,
            },
            "everything" => rules.allows_everything(),
            "mode" => mode(rules.mode()),
            "files" => json(&rules.repository_files()),
            "usage" => json(&rules.usage_limit()),
            "moves" => rules.moves_issues(),
            "links" => rules.links_issues(),
            "afterMerge" => json(&rules.after_merge_review()),
            "worksIn" => json(&rules.works_in()),
            "resolves" => Json::List(resolves.map(Json::from).collect()),
            "pushes" => rules.pushes_commits(),
            "posts" => rules.posts_screenshots(),
            "bots" => json(&rules.trusted_bots()),
            "accounts" => json(&rules.accounts()),
            "strategy" => json(&rules.account_strategy()),
        };
        // A prefix rule says so or not, and means the same.
        let theirs = case.output.text().replace(r#","match":"prefix""#, "");
        same(&case.name, &mine, &Json::parse(&theirs).unwrap());
        // Written again, it is what it was.
        same(&case.name, &rules.json().unwrap(), &case.input);
    }
}

/// What can be taken back, as a change says it: left out, null, or said.
fn said<T: DeserializeOwned>(change: &Json, name: &str) -> Said<T> {
    match change.get(name) {
        None => Said::Not,
        Some(Json::Null) => Said::Back,
        Some(value) => Said::As(read_as(value)),
    }
}

fn change_of(change: &Json) -> RulesChange {
    fn of<T: DeserializeOwned>(change: &Json, name: &str) -> Option<T> {
        change.get(name).map(read_as)
    }
    RulesChange {
        permissions: of(change, "permissions"),
        allow_everything: of(change, "allowEverything"),
        always_ask: of(change, "alwaysAsk"),
        never: of(change, "never"),
        always_allow: of(change, "alwaysAllow"),
        commands: of(change, "commands"),
        end: said(change, "end"),
        resolve_conflicts: of(change, "resolveConflicts"),
        push_commits: of(change, "pushCommits"),
        post_screenshots: of(change, "postScreenshots"),
        trusted_bots: of(change, "trustedBots"),
        leads_reach_web: of(change, "leadsReachWeb"),
        branch_pattern: said(change, "branchPattern"),
        title_pattern: said(change, "titlePattern"),
        repository_files: of(change, "repositoryFiles"),
        move_issues: of(change, "moveIssues"),
        link_issues: of(change, "linkIssues"),
        after_merge_review: of(change, "afterMergeReview"),
        works_in: of(change, "worksIn"),
        usage_limit: of(change, "usageLimit"),
        accounts: of(change, "accounts"),
        sandbox: of(change, "sandbox"),
    }
}

/// A refusal by the name of the TypeScript's error.
fn refused(error: ActError) -> Json {
    match error {
        ActError::Read(ReadError::NotFound { kind, id }) => {
            fields! { "refused" => "NotFound", "kind" => kind, "id" => id }
        }
        ActError::Refused(code) => {
            let mut said = fields! { "refused" => code.tag() };
            let facts = json(&*code);
            if let (Json::Fields(said), Some(facts)) = (&mut said, facts.fields()) {
                said.extend(facts.iter().filter(|(name, _)| name != "_tag").cloned());
            }
            said
        }
        other => panic!("{other}"),
    }
}

async fn step(home: &Home, project: &str, step: &Json) -> Json {
    let (project, step) = (project.to_owned(), step.clone());
    let done = home.ledger.write::<Json, ActError>(None, move |writing| {
        let instance = instance();
        let by = Reviser {
            instance: &instance,
            actor_id: PERSON,
        };
        let project = project.as_str();
        match step.text_of("do").unwrap() {
            "current" => {
                let now = revisions::current(writing, &instance, project)?;
                let rules = now.rules.json()?;
                return Ok(
                    fields! { "id" => now.id, "revision" => now.revision, "rules" => rules },
                );
            }
            "rulesOf" => {
                let of = step.text_of("policy").unwrap();
                let rules = writing
                    .read(|connection| Ok::<_, ActError>(revisions::rules_of(connection, of)?))?;
                return Ok(rules.json()?);
            }
            "set" => {
                let change = change_of(step.get("change").unwrap());
                let expected = step.get("expected").map(read_as);
                return Ok(by.set(writing, project, change, expected)?.json()?);
            }
            "remember" => {
                let rule: AlwaysRule = read_as(step.get("rule").unwrap());
                by.remember(writing, project, &rule)?;
            }
            "usage" => {
                let limit = read_as(step.get("limit").unwrap());
                by.set_usage_limit(writing, project, limit)?;
            }
            "accounts" => {
                let accounts = read_as(step.get("accounts").unwrap());
                by.set_accounts(writing, project, accounts)?;
            }
            kind => seed_rules(writing, &instance, project, kind == "computer")?,
        }
        Ok(Json::from("done"))
    });
    done.await.unwrap_or_else(refused)
}

/// JSON a row keeps as text, as what it says: the order of a revision's fields says nothing.
fn parsed(value: &Json) -> Json {
    match value {
        Json::Text(kept) if kept.starts_with("{\"") => parsed(&Json::parse(kept).unwrap()),
        Json::List(all) => Json::List(all.iter().map(parsed).collect()),
        Json::Fields(all) => {
            let field = |(name, value): &(String, Json)| (name.clone(), parsed(value));
            Json::Fields(all.iter().map(field).collect())
        }
        other => other.clone(),
    }
}

#[tokio::test]
async fn the_rules_change_by_revisions() {
    let read = vectors("policies.json");
    for case in read
        .iter()
        .filter(|case| case.name.starts_with("revisions: "))
    {
        let home = Home::of(&case.input);
        let project = case.input.text_of("project").unwrap();
        let mut after = Vec::new();
        for each in list(case.input.get("steps")) {
            after.push(step(&home, project, each).await);
        }
        let mut all = vec![("after".to_owned(), Json::List(after))];
        all.extend(home.rows(case.input.get("reads").unwrap()));
        // What the TypeScript's errors carry beside the code that a client is sent.
        let beside = |facts: &Json| match facts.text_of("refused") {
            Some("RulesChanged") => fields! { "refused" => "RulesChanged" },
            Some(_) => {
                let mut facts = facts.clone();
                facts.remove("_tag");
                facts
            }
            None => facts.clone(),
        };
        let mut theirs = case.output.clone();
        if let Some(Json::List(after)) = theirs.get_mut("after") {
            *after = after.iter().map(beside).collect();
        }
        same(&case.name, &home.said(&parsed(&Json::Fields(all))), &theirs);
    }
}

#[test]
fn work_goes_on_alone_and_projects_start_as_the_person_chose() {
    let read = vectors("policies.json");
    for case in read
        .iter()
        .filter(|case| case.name.starts_with("settings: "))
    {
        let home = Home::of(&case.input);
        let plans = plans_and_reviews(&home.beside).unwrap();
        let defaults = new_project_defaults(&home.beside).unwrap();
        let mine = fields! {
            "plans" => fields! {
                "countdown" => i64::from(plans.countdown),
                "rounds" => i64::from(plans.rounds),
                "roundsOut" => plans.rounds_out.as_str(),
            },
            "defaults" => fields! {
                "usageLimit" => defaults.usage_limit.as_str(),
                "rotateAccounts" => defaults.rotate_accounts,
                "accountStrategy" => defaults.account_strategy.as_str(),
                "end" => defaults.end.as_str(),
                "pushCommits" => defaults.push_commits,
                "postScreenshots" => defaults.post_screenshots,
                "resolveConflicts" => defaults.resolve_conflicts,
                "moveIssues" => defaults.move_issues,
                "afterMergeReview" => defaults.after_merge_review.as_str(),
            },
            "rules" => starting_rules(&defaults).json().unwrap(),
        };
        same(&case.name, &mine, &case.output);
    }
}

#[test]
fn a_brief_gives_the_persons_instructions() {
    let read = vectors("policies.json");
    for case in read
        .iter()
        .filter(|case| case.name.starts_with("instructions: "))
    {
        let home = Home::of(&case.input);
        let sets = instructions::sets(&home.beside, PROJECT).unwrap();
        let section = instructions::in_brief(&home.beside, PROJECT).unwrap();
        let section = section.as_deref();
        let brief = format!("Before.\n\n{}\n\nAfter.", section.unwrap_or_default());
        let gives = [
            instructions::gives(&brief, section),
            instructions::gives("Before.", section),
            instructions::gives(&brief, None),
            instructions::gives(&brief, Some("x")),
        ];
        let mine = fields! {
            "sets" => vec![sets.everywhere, sets.project],
            "section" => section.map_or(Json::Null, Json::from),
            "changed" => instructions::changed(section),
            "gives" => Json::List(gives.map(Json::from).into()),
        };
        assert_eq!(mine, case.output, "{}", case.name);
    }
}

#[test]
fn a_revision_that_doesnt_read_is_never_read_as_one_that_allows() {
    for kept in [
        "",
        "{}",
        r#"{"source":"mvp"}"#,
        r#"{"source":"mvp","alwaysAsk":[],"commands":[{"pattern":"x","decision":"yes"}]}"#,
    ] {
        assert!(ProjectRules::read(kept).is_err(), "{kept}");
    }
    let unknown: Value = serde_json::json!({ "source": "mvp", "alwaysAsk": [], "newer": 1 });
    assert!(ProjectRules::read(&unknown.to_string()).is_ok());
}
