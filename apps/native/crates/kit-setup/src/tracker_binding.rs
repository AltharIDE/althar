//! `setup/TrackerBinding`: where a project's issues go: one of the trackers connected, and where on it (a Linear
//! team), or, unset, wherever its issues already are. Two rows of a setting list: the tracker, and, once one is
//! chosen, where on it.

use std::rc::Rc;

use althar_kit::{
    css::El,
    foundations::{Brand, BrandMark},
    primitives::{Select, SelectOption},
};
use althar_words::words;
use gpui_kit::{App, ElementId, SharedString, Window};
use serde::Deserialize;

use crate::preferences::{SettingRow, SettingRows};

const LEARNED: &str = "\u{0}learned";
const ANY: &str = "\u{0}any";

/// A tracker connected: the connection's id, and which service and which of it (Linear · FNT).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TrackerChoice {
    pub id: SharedString,
    pub label: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
}

/// Where on a tracker issues can be filed: its id, and its name with its key (FNT (Fintech)).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ContainerChoice {
    pub id: SharedString,
    pub label: SharedString,
}

type Pick = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type PickContainer = Rc<dyn Fn(Option<ContainerChoice>, &mut Window, &mut App)>;

/// The tracker a project's issues go to, and where on it, as two rows of a setting list.
pub struct TrackerBinding {
    id: ElementId,
    trackers: Vec<TrackerChoice>,
    value: Option<SharedString>,
    container: Option<ContainerChoice>,
    containers: Option<Vec<ContainerChoice>>,
    gone: bool,
    disabled: bool,
    on_change: Option<Pick>,
    on_container: Option<PickContainer>,
}

impl TrackerBinding {
    pub fn new(
        id: impl Into<ElementId>,
        trackers: Vec<TrackerChoice>,
        value: Option<SharedString>,
        container: Option<ContainerChoice>,
        containers: Option<Vec<ContainerChoice>>,
    ) -> TrackerBinding {
        TrackerBinding {
            id: id.into(),
            trackers,
            value,
            container,
            containers,
            gone: false,
            disabled: false,
            on_change: None,
            on_container: None,
        }
    }

    /// Whether the one chosen was disconnected since, and not connected again.
    pub fn gone(mut self, gone: bool) -> TrackerBinding {
        self.gone = gone;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> TrackerBinding {
        self.disabled = disabled;
        self
    }

    /// A tracker chosen; `None` for where its issues are learned.
    pub fn on_change(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> TrackerBinding {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_container(
        mut self,
        on: impl Fn(Option<ContainerChoice>, &mut Window, &mut App) + 'static,
    ) -> TrackerBinding {
        self.on_container = Some(Rc::new(on));
        self
    }
}

impl SettingRows for TrackerBinding {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        let t = &words().kit.setup.tracker_binding;
        let TrackerBinding {
            id,
            trackers,
            value,
            container,
            containers,
            gone,
            disabled,
            on_change,
            on_container,
        } = *self;
        let chosen = trackers
            .iter()
            .find(|tracker| Some(&tracker.id) == value.as_ref())
            .cloned();
        // The one chosen stays a choice while its tracker's teams are read, or once it no longer has it.
        let reading = containers.is_none();
        let mut shown = containers.unwrap_or_default();
        if let Some(container) = &container
            && !shown.iter().any(|one| one.id == container.id)
        {
            shown.push(container.clone());
        }
        let option = |value: SharedString, label: SharedString| SelectOption {
            value,
            label,
            disabled: false,
        };
        let mut rows = Vec::new();
        {
            let mut options = vec![option(LEARNED.into(), t.learned.into())];
            options.extend(
                trackers
                    .iter()
                    .map(|tracker| option(tracker.id.clone(), tracker.label.clone())),
            );
            let selected = chosen
                .as_ref()
                .map_or(SharedString::from(LEARNED), |c| c.id.clone());
            let select_id = (id.clone(), "tracker");
            let mut row = SettingRow::new((id.clone(), "tracker-row"), t.title, move |_, _, _| {
                let mut select = Select::new(select_id, options, Some(selected))
                    .label(t.title)
                    .disabled(disabled);
                if let Some(on_change) = on_change {
                    select = select.on_change(move |picked, window, cx| {
                        let picked = (picked.as_ref() != LEARNED).then_some(picked);
                        on_change(picked, window, cx)
                    });
                }
                gpui_kit::IntoElement::into_any_element(select)
            })
            .note(if gone { t.gone } else { t.note });
            if let Some(brand) = chosen.as_ref().and_then(|c| c.brand) {
                row = row.mark(BrandMark::new(brand).size(18.));
            }
            rows.push(row.into_el(page, window, cx));
        }
        if chosen.is_some() && !gone {
            let mut options = vec![option(ANY.into(), t.any_container.into())];
            options.extend(
                shown
                    .iter()
                    .map(|one| option(one.id.clone(), one.label.clone())),
            );
            let selected = container
                .as_ref()
                .map_or(SharedString::from(ANY), |c| c.id.clone());
            let select_id = (id.clone(), "container");
            let row = SettingRow::new(
                (id.clone(), "container-row"),
                t.container,
                move |_, _, _| {
                    let mut select = Select::new(select_id, options, Some(selected))
                        .label(t.container)
                        .disabled(disabled || reading);
                    if let Some(on_container) = on_container {
                        select = select.on_change(move |picked, window, cx| {
                            let one = shown.iter().find(|one| one.id == picked).cloned();
                            on_container(one, window, cx)
                        });
                    }
                    gpui_kit::IntoElement::into_any_element(select)
                },
            )
            .note(if reading { t.reading } else { t.container_note })
            .indent(true);
            rows.push(row.into_el(page, window, cx));
        }
        rows
    }
}
