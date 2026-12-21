//! `setup/Computers/Computers`' `WorkspaceSheet`: the workspace opened out, its readings beside what it is, then its
//! own settings.

use althar_kit::{
    css::{El, el},
    primitives::LoadReadings,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, RenderOnce, Window, prelude::FluentBuilder as _,
};

use super::{
    overview::{ComputerWorkers, ComputerWorkspace, TILES, Then, detail, fact, sub},
    worker_reach_strip::STYLES,
};

/// The workspace opened out: its readings beside what it is, then its own settings.
#[derive(IntoElement)]
pub struct WorkspaceSheet {
    id: ElementId,
    workspace: ComputerWorkspace,
    workers: Option<ComputerWorkers>,
    settings: Option<AnyElement>,
    slots: Option<usize>,
    on_back: Then,
}

impl WorkspaceSheet {
    pub fn new(
        id: impl Into<ElementId>,
        workspace: ComputerWorkspace,
        workers: Option<ComputerWorkers>,
        settings: Option<AnyElement>,
        slots: Option<usize>,
        on_back: Then,
    ) -> WorkspaceSheet {
        WorkspaceSheet {
            id: id.into(),
            workspace,
            workers,
            settings,
            slots,
            on_back,
        }
    }
}

impl RenderOnce for WorkspaceSheet {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.computers;
        let id = self.id;
        let workspace = self.workspace;
        let list = self.workers.map(|workers| workers.list).unwrap_or_default();
        let readings = match &workspace.load {
            None => el(&STYLES, "line").tag("span").text(t.reading),
            Some(load) => el(&STYLES, "").element(
                LoadReadings::new(sub(&id, "readings"), load.clone())
                    .agents(workspace.agents.clone())
                    .slots(self.slots),
            ),
        };
        let connected = list
            .iter()
            .filter(|one| one.state != althar_kit::primitives::WorkerState::Offline)
            .count();
        let facts = el(&STYLES, "facts")
            .when_some(
                workspace
                    .load
                    .as_ref()
                    .map(|load| load.memory_total.clone()),
                |facts, total| facts.child(fact(t.facts.memory, El::new().text(total))),
            )
            .child(fact(
                t.facts.workers,
                El::new().text(if list.is_empty() {
                    t.no_workers.to_string()
                } else {
                    t.connected(connected as f64, list.len() as f64)
                }),
            ));
        let glance = el(&TILES, "sheet")
            .class(&STYLES, "sheetGlance")
            .child(el(&STYLES, "sheetReadings").child(readings))
            .child(facts);
        let body = el(&STYLES, "body")
            .child(glance)
            .when_some(self.settings, |body, settings| {
                body.child(el(&STYLES, "settings").element(settings))
            });
        el(&TILES, "opened").child(detail(
            &id,
            &workspace.name,
            t.computers,
            t.workspace,
            Some(self.on_back),
            vec![body.into_any_element()],
        ))
    }
}
