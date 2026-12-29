//! The person's settings for every project (packages/runtime/src/api/settings.ts): each switch, each written and said on
//! the feed in one transaction, and their instructions.

use althar_record::json::Json;
use althar_record::{WriteError, fields};
use althar_rt_place::{instructions, settings, tool_roles};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::folders::wait_kept;
use althar_rt_workflow::places;
use althar_wire::generated::{
    AgentsAtOnce, AgentsAtOnceMachine, AppSettings, GetSettingChangesPayload,
    PickToolWayPayloadKind, SetCoAuthorPayload, SetInstructionsPayload,
    SetNewProjectDefaultsPayload, SetPlansAndReviewsPayload, SetPostTeamReviewsPayload,
    SetReviewSealPayload, SetReviewSealStylePayload, SetRunOutsidePayload, SetSendMidTurnPayload,
    SetShipRoutePayload, SetToolInProjectPayload, SetToolRolesPayload, SettingChanged,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};
use crate::errors::read_failed;
use crate::{Asked, lane};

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

/// `SetToolRoles`: a server's. A skill added from GitHub is turned on or off in its store as its roles change, which is its
/// files: the skills' own.
pub async fn set_tool_roles(asked: Commanded<SetToolRolesPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        if given.kind != PickToolWayPayloadKind::Server {
            return Err(ActError::owed("a skill's files, as its roles change"));
        }
        let roles = given.roles.iter().map(|role| role.as_str().to_owned());
        let repository = given.repository.as_ref().and_then(Option::as_deref);
        let project_id = given.project_id.as_deref();
        tool_roles::set_server_roles(
            writing,
            &given.name,
            roles.collect(),
            project_id,
            repository,
        )
    })
    .await
}

/// `GetSettings`.
pub async fn get_settings((services, caller, _): Asked<NoPayload>) -> Answered<AppSettings> {
    let read = services.queries.read(lane(&caller), |connection, reading| {
        let switches = settings::switches(connection)?;
        let at_once = places::at_once(connection, reading.config.machine)?;
        Ok::<_, ReadError>(AppSettings {
            plans_and_reviews: settings::plans_and_reviews(connection)?.into(),
            new_projects: settings::new_project_defaults(connection)?.into(),
            co_author: switches.co_author,
            review_seal: switches.review_seal,
            post_team_reviews: switches.post_team_reviews,
            run_outside: Some(switches.run_outside),
            send_mid_turn: Some(switches.send_mid_turn),
            ship_route: switches.ship_route,
            automations_paused: switches.automations_paused,
            folder_wait: wait_kept(connection)?,
            agents_at_once: AgentsAtOnce {
                count: at_once.count,
                own: at_once.own,
                machine: AgentsAtOnceMachine {
                    count: at_once.machine.count,
                    cores: at_once.machine.cores,
                    memory: at_once.machine.memory,
                    extra: Default::default(),
                },
                extra: Default::default(),
            },
            extra: Default::default(),
        })
    });
    read.await.map_err(read_failed("GetSettings"))
}

/// `GetSettingChanges`: what agents changed that still stands so. No agent changes a setting here yet, so there is none
/// unless one did under the TypeScript, whose change is read against the setting it was to: the settings tools' own.
pub async fn get_setting_changes(
    (services, caller, given): Asked<GetSettingChangesPayload>,
) -> Answered<Vec<SettingChanged>> {
    let read = services.queries.read(lane(&caller), move |connection, _| {
        let sql = "SELECT 1 FROM setting_changes WHERE state = 'done' AND project_id IS ?1 LIMIT 1";
        match first(connection, sql, [&given.project_id], |_| Ok(()))? {
            Some(()) => Err(ReadError::Owed("the settings an agent changed")),
            None => Ok(Vec::new()),
        }
    });
    read.await.map_err(read_failed("GetSettingChanges"))
}
