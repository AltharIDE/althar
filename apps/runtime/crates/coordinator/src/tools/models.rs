//! What can lead a task, as an agent plans one: the models usable now, and the person's presets (`listModels` and
//! `list_presets`, packages/runtime/src/coordinator/coordinator.ts).

use althar_rt_place::agents::models::preferences::agents_off;
use althar_rt_place::agents::models::presets::{PresetModels, describe, presets_in};
use althar_rt_place::agents::models::usable::{COORDINATORS_USE, describe_models, usable_models};
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::Parts;

/// `list_models`: by who makes them, with how each scores, whether a plan pays for it, and the efforts it takes.
pub(super) async fn list_models(parts: Parts, call: Call) -> Result<Answer, Failure> {
    let project_id = call.access.project_id;
    let usable = usable_models(&parts.limits, &parts.plan_usage, Some(&project_id)).await;
    let usable = usable.map_err(|error| parts.says.failed(error))?;
    let base = parts.limits.base();
    let now = base.background.clock().now_millis();
    let models = describe_models(&usable, now, &base.face(), COORDINATORS_USE);
    Ok(Answer::Text(models))
}

/// `list_presets`: the built-in ones first, then theirs, each with what it holds.
pub(super) async fn list_presets(parts: Parts, call: Call) -> Result<Answer, Failure> {
    let project_id = call.access.project_id;
    let usable = usable_models(&parts.limits, &parts.plan_usage, Some(&project_id)).await;
    // Its lead as list_models names it, where that can be told.
    let usable = usable.unwrap_or_default();
    let read = parts.read(move |connection| {
        let off = agents_off(connection)?;
        let models = PresetModels::new(&usable, &off);
        let lines = presets_in(connection, Some(&project_id))?
            .into_iter()
            .map(|one| {
                let whose = match (one.builtin, one.tuned) {
                    (true, true) => " (built in, tuned by them)",
                    (true, false) => "",
                    (false, _) => " (theirs)",
                };
                format!("- {}{whose}: {}.", one.name, describe(&one.parts, &models))
            });
        Ok(lines.collect::<Vec<_>>().join("\n"))
    });
    read.await.map(Answer::Text)
}
