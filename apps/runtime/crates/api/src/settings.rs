//! The person's settings for every project (packages/runtime/src/api/settings.ts): each switch, each written and said on
//! the feed in one transaction, and their instructions.

use althar_record::json::Json;
use althar_record::{WriteError, fields};
use althar_rt_place::{instructions, settings, tool_roles};
use althar_rt_store::{ActError, reads::first};
use althar_wire::generated::{
    SetCoAuthorPayload, SetInstructionsPayload, SetNewProjectDefaultsPayload,
    SetPlansAndReviewsPayload, SetPostTeamReviewsPayload, SetReviewSealPayload,
    SetReviewSealStylePayload, SetRunOutsidePayload, SetSendMidTurnPayload, SetShipRoutePayload,
    SetToolInProjectPayload,
};
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};

/// A switch's command: what it takes, and how it is written.
macro_rules! switches {
    ($($(#[$said:meta])* $handler:ident($payload:ty) => |$writing:ident, $given:ident| $set:expr;)*) => {
        $(
            $(#[$said])*
            pub async fn $handler(asked: Commanded<$payload>) -> Answered<()> {
                act(asked, |$writing, asked| {
                    let $given = &asked.payload;
                    let set: Result<(), WriteError> = $set;
                    Ok(set?)
                })
                .await
            }
        )*
    };
}

switches! {
    /// `SetCoAuthor`.
    set_co_author(SetCoAuthorPayload) => |writing, given| settings::set_co_author(writing, given.on);
    /// `SetReviewSeal`.
    set_review_seal(SetReviewSealPayload) => |writing, given| settings::set_review_seal(writing, given.on);
    /// `SetReviewSealStyle`.
    set_review_seal_style(SetReviewSealStylePayload) => |writing, given| settings::set_review_seal_style(writing, given.style);
    /// `SetPlansAndReviews`.
    set_plans_and_reviews(SetPlansAndReviewsPayload) => |writing, given| settings::set_plans_and_reviews(writing, given);
    /// `SetNewProjectDefaults`.
    set_new_project_defaults(SetNewProjectDefaultsPayload) => |writing, given| settings::set_new_project_defaults(writing, given);
    /// `SetPostTeamReviews`.
    set_post_team_reviews(SetPostTeamReviewsPayload) => |writing, given| settings::set_post_team_reviews(writing, given.on);
    /// `SetSendMidTurn`.
    set_send_mid_turn(SetSendMidTurnPayload) => |writing, given| settings::set_send_mid_turn(writing, given.to);
    /// `SetShipRoute`.
    set_ship_route(SetShipRoutePayload) => |writing, given| settings::set_ship_route(writing, given.route.as_ref());
    /// `SetRunOutside`.
    set_run_outside(SetRunOutsidePayload) => |writing, given| settings::set_run_outside(writing, given.to);
}

/// `SetInstructions`.
pub async fn set_instructions(asked: Commanded<SetInstructionsPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        instructions::fits(&given.body)?;
        let of = given.project_id.as_deref();
        if let Some(project) = of {
            writing.read(|connection| {
                let sql = "SELECT 1 FROM projects WHERE id = ?1";
                first(connection, sql, [project], |_| Ok(()))?
                    .ok_or_else(|| ActError::not_found("project", project))
            })?;
        }
        let payload = fields! {
            "projectId" => of.map_or(Json::Null, Json::from),
            "body" => given.body.as_str(),
        };
        let envelope = asked.envelope("settings.instructions", payload);
        instructions::set(writing, &envelope, of, &given.body)
    })
    .await
}

/// `SetToolInProject`.
pub async fn set_tool_in_project(asked: Commanded<SetToolInProjectPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let kind = given.kind.as_str();
        tool_roles::set_in_project(writing, kind, &given.name, &given.project_id, given.on)
    })
    .await
}
