//! What an adapter works out without asking its service anything, and its access check: called by name, as the TypeScript's
//! tests call them.

use althar_connectors::checks::access::{Access, AccessInput};
use althar_connectors::code_hosts::bitbucket::{self, CloudKnown, cloud, data_center};
use althar_connectors::code_hosts::github::{self, Known, PullRules, RulesetRule, Rulesets};
use althar_connectors::code_hosts::gitlab::{self, GitLabKnown};
use althar_connectors::model::{ChangeToReview, IssueQuery, from_outside};
use althar_connectors::products::{self, site_of};
use althar_connectors::service_api::{issue_comment_request, prepare_api};
use althar_connectors::shape::Shape;
use althar_connectors::trackers::jira::text::{
    AdfNode, adf_of, markdown_of_adf, markdown_of_wiki, wiki_of,
};
use althar_connectors::trackers::linear::resources::{
    LinearResource, linear_relation_change, linear_relations_request,
};
use althar_connectors::trackers::{clickup, jira, linear, trello};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use url::form_urlencoded::Serializer;

use crate::adapters::text;
use crate::replay::{Play, Stage, Step, credential, ended, ok, read};
use crate::service::discussed;

/// The calls that are of no adapter being played.
pub struct Helpers(pub Stage);

fn shaped<S: Shape>(value: &Value) -> S {
    S::fits(value).unwrap_or_else(|| panic!("not its shape: {value}"))
}

impl Helpers {
    fn asked_of(&self, kept: &Value) -> AccessInput {
        let of = |name: &str| kept.get(name).cloned().unwrap_or_default();
        AccessInput {
            fetch: std::sync::Arc::new(self.0.clone()),
            clock: self.0.clock.shared(),
            api_url: text(&kept["apiUrl"]).to_owned(),
            web_url: text(&kept["webUrl"]).to_owned(),
            hosted: read(&of("hosted")),
            credential: credential(&kept["credential"]),
            auth: read(&of("auth")),
            scopes: read(&of("scopes")),
            repositories: read(&of("repositories")),
            pushes: read(&of("pushes")),
            app_slug: read(&of("appSlug")),
        }
    }

    async fn access(&self, access: Access, kept: &Value) -> Option<Value> {
        ok(access(&self.asked_of(kept)).await)
    }
}

/// What a code host does its own way, as `hosting <product>.<what>` names it.
fn of_hosting(step: &Step) -> Option<Value> {
    let (product, what) = step.call.strip_prefix("hosting ")?.split_once('.')?;
    let hosting = products::product_info(product)?.hosting?;
    let input = &step.input;
    match what {
        "changeRef" => ok((hosting.change_ref)(read(&input[0]))),
        "says.tokenWrites" => ok(hosting.says.token_writes?(text(&input[0]))),
        "page" => ok((hosting.page)(
            text(&input[0]),
            &read::<Vec<String>>(&input[1]),
        )),
        "mentions" => ok((hosting.mentions)(text(&input[0]), text(&input[1]))),
        "calls.change" => ok(hosting.calls.change(&read(&input[0]), read(&input[1]))),
        _ => None,
    }
}

fn of_jira(step: &Step) -> Option<Value> {
    let first = step.input.first()?;
    match step.call.as_str() {
        "markdownOfAdf" => ok(markdown_of_adf(&shaped::<AdfNode>(first))),
        "markdownOfWiki" => ok(markdown_of_wiki(text(first))),
        "adfOf" => ok(adf_of(text(first))),
        "wikiOf" => ok(wiki_of(text(first))),
        "levelOf" => ok(jira::level_of(text(first))),
        "jiraLabelOf" => ok(jira::jira_label_of(text(first))),
        "siteOf" => ok(site_of(text(first))),
        "jqlFor" => {
            let names = |of: &str| read::<Vec<String>>(&step.input[1][of]);
            let found = jira::Found {
                people: names("people"),
                priorities: names("priorities"),
            };
            ok(jira::jql_for(&read(first), &found))
        }
        _ => None,
    }
}

fn of_github(step: &Step) -> Option<Value> {
    let input = &step.input;
    let first = || &input[0];
    match step.call.as_str() {
        "leftQueueOf" => ok(github::left_queue_of(first().as_str())),
        "checkRunState" => ok(github::check_run_state(text(first()), input[1].as_str())),
        "fromOutside" => {
            let change: ChangeToReview = read(first());
            ok(from_outside(change.member, change.fork.as_deref()))
        }
        "searchOf" => ok(github::search_of(
            &read::<Vec<String>>(first()),
            &read(&input[1]),
        )),
        "issueSearchOf" => {
            let resolved = input.get(2).cloned().unwrap_or_default();
            let resolved = github::IssueSearchResolved {
                assignee: resolved.get("assignee").map(read),
                project: resolved.get("project").and_then(read),
            };
            let query: IssueQuery = read(first());
            ok(github::issue_search_of(&query, text(&input[1]), &resolved))
        }
        "statusesOf" => ok(github::statuses_of(&read(first()))),
        "rulesetsOf" => {
            let rules: Vec<RulesetRule> = shaped(first());
            ok(github::rulesets_of(&rules))
        }
        "mergeRulesOf" => {
            let known = first();
            let pull: PullRules = shaped(&known["pull"]);
            let rulesets: Rulesets = read(&known["rulesets"]);
            ok(github::merge_rules_of(&Known {
                pull: &pull,
                rulesets: &rulesets,
                behind: read(&known["behind"]),
                strict: read(&known["strict"]),
                merges: &read::<Vec<_>>(&known["merges"]),
            }))
        }
        "issueCommentRequest" => {
            let product = products::product_info(text(&step.input[0]))?.product;
            let options = step.input.get(3).cloned().unwrap_or_default();
            let (id, parent) = (options["id"].as_str(), options["parent"].as_str());
            let (issue, body) = (discussed(&step.input[1]), text(&step.input[2]));
            ended(issue_comment_request(product, issue, body, id, parent))
        }
        "prepareApi" => {
            let product = read(first());
            ended(prepare_api(product, text(&input[1]), &read(&input[2])))
        }
        "classicTokenPage" => ok(products::classic_token_page(text(first()))),
        "expiryOf" => ok(github::expiry_of(first().as_str())),
        _ => None,
    }
}

fn of_gitlab(step: &Step) -> Option<Value> {
    let input = &step.input;
    let first = || &input[0];
    match step.call.as_str() {
        "readyTitle" => ok(gitlab::ready_title(text(first()))),
        "jobState" => ok(gitlab::job_state(text(first()), read(&input[1]))),
        "verdictOf" => ok(gitlab::verdict_of(&shaped(first()))),
        "issueStatesOf" => ok(gitlab::issue_states_of(&read(first()))),
        "issueParamsOf" => {
            let assignee = input.get(1).and_then(|resolved| resolved.get("assignee"));
            let resolved = gitlab::IssueParamsResolved {
                assignee: assignee.map(read),
            };
            let params = gitlab::issue_params_of(&read(first()), &resolved);
            ok(params.map(|params| {
                let asked = Serializer::new(String::new()).extend_pairs(params).finish();
                Value::String(asked)
            }))
        }
        "gitlabRulesOf" => {
            let known = first();
            ok(gitlab::gitlab_rules_of(&GitLabKnown {
                project: shaped(&known["project"]),
                request: shaped(&known["request"]),
                approvals: shaped(&known["approvals"]),
                state: shaped(&known["state"]),
                reviewers: shaped(&known["reviewers"]),
            }))
        }
        "roleOf" => ok(gitlab::role_of(read(first()))),
        _ => None,
    }
}

fn of_bitbucket(step: &Step) -> Option<Value> {
    let input = &step.input;
    let first = || &input[0];
    let strategies = || read::<Vec<String>>(first());
    let chosen = input.get(1).and_then(Value::as_str);
    match step.call.as_str() {
        "mergesOf" => ok(cloud::merges_of(&strategies(), chosen)),
        "strategyOf" => ok(cloud::strategy_of(&strategies(), chosen)),
        "statusState" => ok(cloud::status_state(text(first()))),
        "iso" => ok(cloud::time_as_kept(text(first()))),
        "slugOf" => ok(cloud::slug_of(text(first()))),
        "dataCenter.mergesOf" => ok(data_center::merges_of(&strategies(), chosen)),
        "dataCenter.strategyOf" => ok(data_center::strategy_of(&strategies(), chosen)),
        "dataCenter.buildState" => ok(data_center::build_state(text(first()))),
        "dataCenter.atLeast" => {
            let wanted: Vec<u32> = read(&input[1]);
            ok(data_center::at_least(text(first()), &wanted))
        }
        "globTakes" => ok(bitbucket::glob_takes(text(first()), text(&input[1]))),
        "cloudRulesOf" => {
            let known = first();
            let restrictions: Option<bitbucket::CloudRestrictions> = shaped(&known["restrictions"]);
            ok(bitbucket::cloud_rules_of(&CloudKnown {
                target: text(&known["target"]),
                pull: &shaped(&known["pull"]),
                restrictions: restrictions.as_ref(),
            }))
        }
        "dataCenterRulesOf" => {
            let reviewers: Vec<bitbucket::DataCenterReviewer> = shaped(&first()["reviewers"]);
            let merge = shaped(&first()["merge"]);
            ok(bitbucket::data_center_rules_of(&reviewers, &merge))
        }
        _ => None,
    }
}

fn of_linear(step: &Step) -> Option<Value> {
    let input = &step.input;
    let at = |at: usize| input.get(at).and_then(Value::as_str);
    match step.call.as_str() {
        "filterOf" => ok(linear::filter_of(&read(&input[0]))),
        "linearResourceRequest" => {
            let resource: LinearResource = read(&input[0]);
            let given = &input[2];
            let (id, fields) = (given["id"].as_str(), |name: &str| given[name].as_object());
            ok(match at(1)? {
                "list" => {
                    let limit = given.get("limit").map(read);
                    resource.list(given["cursor"].as_str(), limit, fields("filter"))
                }
                "read" => resource.read(id),
                _ => resource.save(id, fields("data")),
            })
        }
        "linearRelationsRequest" => ok(linear_relations_request(at(0)?, read(&input[1]), at(2))),
        "linearRelationChange" => {
            let kind = read(&input[2]);
            ok(linear_relation_change(at(0)?, at(1)?, kind, at(3)))
        }
        _ => None,
    }
}

fn of_trello(step: &Step) -> Option<Value> {
    let input = &step.input;
    match step.call.as_str() {
        "madeAt" => ok(trello::made_at(text(&input[0]))),
        "searchQuery" => {
            let archive = match text(&input[1]) {
                "open" => trello::Archive::Open,
                _ => trello::Archive::Archived,
            };
            let mut query = input[0].clone();
            query["state"] = json!("open");
            ok(trello::search_query(&read(&query), archive))
        }
        _ => None,
    }
}

impl Play for Helpers {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        Box::pin(async move {
            match step.call.as_str() {
                "accessGitHub" => self.access(github::access_github, &step.input[0]).await,
                "accessGitLab" => self.access(gitlab::access_gitlab, &step.input[0]).await,
                "accessLinear" => self.access(linear::access_linear, &step.input[0]).await,
                "accessTrello" => self.access(trello::access_trello, &step.input[0]).await,
                "accessClickUp" => self.access(clickup::access_clickup, &step.input[0]).await,
                "accessJira" => self.access(jira::access_jira, &step.input[0]).await,
                "accessBitbucketCloud" => {
                    let access = cloud::access_bitbucket_cloud;
                    self.access(access, &step.input[0]).await
                }
                "accessBitbucketDataCenter" => {
                    let access = data_center::access_bitbucket_data_center;
                    self.access(access, &step.input[0]).await
                }
                _ => of_hosting(step)
                    .or_else(|| of_github(step))
                    .or_else(|| of_gitlab(step))
                    .or_else(|| of_bitbucket(step))
                    .or_else(|| of_jira(step))
                    .or_else(|| of_linear(step))
                    .or_else(|| of_trello(step)),
            }
        })
    }
}
