//! Which calls this runtime serves, each with its handler, in one list: the router is made of it, and what it leaves
//! out is refused as not served yet, its payload read and checked first as any call's is. `apps/runtime/owed.json`
//! keeps those left out, held to this list by a test, and may only shrink.

use std::sync::Arc;

use althar_protocol::Caller;
use althar_wire::generated::areas;
use althar_wire::generated::calls::{self, CALLS};
use althar_wire::rpc::{CallKind, rules};
use althar_wire::server::{Routed, Router, answer, stream};
use futures_util::stream::{once, pending};
use serde_json::Value;

use crate::errors::not_yet_served;
use crate::{Services, devices, home, projects, threads, workspace};

/// The API, as far as it is served.
pub struct Api(pub Arc<Services>);

/// The calls served: each with whether it answers once or streams, and its handler, given what the services are, who
/// asks and what the call takes.
macro_rules! served {
    ($($kind:ident $call:ident => $handler:path;)*) => {
        /// The names of the calls served.
        pub const SERVED: &[&str] = &[$(stringify!($call)),*];

        fn handled(services: &Arc<Services>, caller: &Arc<Caller>, tag: &str, payload: Value) -> Option<Routed> {
            let (services, caller) = (services.clone(), caller.clone());
            match tag {
                $(stringify!($call) => Some(
                    $kind::<calls::$call, _>(payload, move |payload| $handler((services, caller, payload)))
                ),)*
                _ => None,
            }
        }
    };
}

served! {
    answer GetConnectionInfo => devices::connection_info;
    answer Status => workspace::status;
    answer ListProjects => home::list_projects;
    answer GetHome => home::get_home;
    answer GetBoard => home::get_board;
    answer GetOlderSettled => home::get_older_settled;
    answer GetThreadItem => threads::get_thread_item;
    answer GetThreadItems => threads::get_thread_items;
    answer ReadOutput => threads::read_output;
    answer GetCollections => threads::get_collections;
    answer ListTasks => projects::list_tasks;
    answer GetPins => projects::get_pins;
    answer GetProjectPulse => projects::get_project_pulse;
    answer GetProjectNotes => projects::get_project_notes;
    answer GetProjectTracker => projects::get_project_tracker;
    answer GetInstructions => projects::get_instructions;
    answer GetAutomations => projects::get_automations;
    answer GetAutomation => projects::get_automation;
    answer ListCanvases => projects::list_canvases;
    answer GetCanvas => projects::get_canvas;
    answer ReadCanvasText => projects::read_canvas_text;
    answer SearchTasks => projects::search_tasks;
    answer ListClientDevices => projects::list_client_devices;
    stream Watch => workspace::watch;
    stream WatchFrom => workspace::watch_from;
    stream WatchLive => workspace::watch_live;
}

impl Router<Caller> for Api {
    fn route(&self, caller: &Arc<Caller>, tag: &str, payload: Value) -> Option<Routed> {
        if SERVED.contains(&tag) {
            return handled(&self.0, caller, tag, payload);
        }
        let rules = rules(tag)?;
        if let Some(Err(why)) = areas::check(tag, payload) {
            return Some(Routed::Refused(why));
        }
        let refused = not_yet_served(rules.tag);
        Some(match rules.kind {
            CallKind::Stream => Routed::Stream(Box::pin(once(async move { Err(refused) }))),
            _ => Routed::Answer(Box::pin(async move { Err(refused) })),
        })
    }
}

/// The calls the contract has that this runtime doesn't serve yet, in the contract's order.
pub fn owed() -> Vec<&'static str> {
    CALLS
        .iter()
        .map(|rules| rules.tag)
        .filter(|tag| !SERVED.contains(tag))
        .collect()
}

/// A stream that says nothing, and goes on until its client stops it.
pub(crate) fn silent<T>() -> impl futures_util::Stream<Item = T> {
    pending()
}
