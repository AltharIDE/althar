//! Which worker takes a task, and why one can't, held to what the TypeScript says of the same workers and plans
//! (packages/runtime/tests/workspace/workers/placementVectors.test.ts).

use althar_rt_read::placement::{
    Lead, Refusal, Requirements, automatic, called, model_unfit, plan_unfit, repository_limit,
    worker_unfit,
};
use althar_rt_store::ActError;
use althar_wire::generated::ProjectWorker;
use serde_json::{Value, json};

fn vectors() -> Vec<Value> {
    serde_json::from_str(include_str!("vectors/placement.json")).unwrap()
}

fn lead(steps: &Value) -> Option<Lead<'_>> {
    let steps = steps.as_array().unwrap().iter();
    let mut leads = steps.filter(|step| step["key"] == "implement" && step["skipped"] != true);
    leads.next().map(|step| Lead {
        agent_id: step["agentId"].as_str().unwrap(),
        model: step["model"].as_str(),
    })
}

/// A refusal as its code has it, without its tag.
fn said(refusal: Option<Refusal>) -> Value {
    let Some(refusal) = refusal else {
        return Value::Null;
    };
    let ActError::Called { reason, code } = refusal.refused() else {
        panic!("a refusal without its code");
    };
    assert_eq!(reason, "Invalid");
    let mut code = serde_json::to_value(code).unwrap();
    assert_eq!(code["_tag"], "PlacementRefused");
    code.as_object_mut().unwrap().remove("_tag");
    code
}

fn worker_in(vector: &Value) -> Option<ProjectWorker> {
    serde_json::from_value(vector["input"]["worker"].clone()).unwrap()
}

#[test]
fn a_worker_is_refused_as_the_typescript_refuses_it() {
    let all = vectors();
    let each = all.iter().filter(|one| one["input"]["asked"].is_array());
    let mut seen = 0;
    for vector in each {
        let (worker, says) = (worker_in(vector), &vector["output"]);
        let worker = worker.as_ref();
        assert_eq!(says["name"], json!(worker.map(called)));
        let asked = vector["input"]["asked"].as_array().unwrap();
        for (asked, refusal) in asked.iter().zip(says["refusals"].as_array().unwrap()) {
            let (count, chosen) = (asked["count"].as_i64().unwrap(), asked["chosen"] == true);
            let refused = worker_unfit(worker, lead(&asked["steps"]), count, chosen);
            assert_eq!(said(refused), *refusal, "{} {asked}", vector["name"]);
            seen += 1;
        }
        // Each plan is asked of in eight ways.
        let plans = asked.iter().step_by(8).map(|asked| lead(&asked["steps"]));
        for (at, lead) in plans.enumerate() {
            let model = worker.and_then(|worker| model_unfit(worker, lead?));
            let model = model.map(|refusal| refusal.model);
            assert_eq!(json!(model), says["models"][at], "{} {at}", vector["name"]);
            if let Some(worker) = worker {
                let limit = repository_limit(worker, lead);
                assert_eq!(json!(limit), says["limits"][at], "{} {at}", vector["name"]);
            }
        }
    }
    assert!(seen > 1_000);
}

#[test]
fn any_free_one_is_the_typescripts_pick() {
    let all = vectors();
    let workers: Vec<ProjectWorker> = all
        .iter()
        .filter_map(|one| {
            one["input"]["asked"]
                .is_array()
                .then(|| worker_in(one))
                .flatten()
        })
        .collect();
    let plans = all
        .iter()
        .find(|one| one["input"]["asked"].is_array())
        .unwrap();
    let plans: Vec<&Value> = plans["input"]["asked"]
        .as_array()
        .unwrap()
        .iter()
        .step_by(8)
        .collect();
    let free = all
        .iter()
        .find(|one| one["name"] == "any free one")
        .unwrap();
    let (among, picks) = (&free["input"], &free["output"]);
    for (some, picks) in among
        .as_array()
        .unwrap()
        .iter()
        .zip(picks.as_array().unwrap())
    {
        let some = some.as_array().unwrap().iter();
        let some: Vec<ProjectWorker> = some
            .map(|id| {
                workers
                    .iter()
                    .find(|one| *id == one.worker_id)
                    .unwrap()
                    .clone()
            })
            .collect();
        for (plan, picks) in plans.iter().zip(picks.as_array().unwrap()) {
            let picked = [1, 2].map(|count| {
                let picked = automatic(&some, lead(&plan["steps"]), count);
                picked.map(|one| one.worker_id.clone())
            });
            assert_eq!(json!(picked), *picks, "{plan}");
        }
    }
}

#[test]
fn a_plan_no_worker_takes_is_refused_as_the_typescript_refuses_it() {
    let all = vectors();
    let plans = all.iter().find(|one| one["name"] == "plans").unwrap();
    let (given, says) = (plans["input"].as_array().unwrap(), &plans["output"]);
    for (plan, refusal) in given.iter().zip(says.as_array().unwrap()) {
        let of = &plan["requirements"];
        let refused = plan_unfit(&Requirements {
            workspace_only: of["workspaceOnly"] == true,
            reads: of["readOnly"] == true,
            is_local: plan["folder"] == "checkout",
            repositories: of["repositoryCount"].as_i64().unwrap(),
            lead: lead(&plan["steps"]),
        });
        assert_eq!(said(refused), *refusal, "{plan}");
    }
}
