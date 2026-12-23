//! `setup/RepositoryClone`: a repository cloned into a project that has some already: one of the person's own on the
//! code hosts connected, found as it is typed, or one a pasted URL names; then Clone, on one row with what couldn't
//! be read. It lies flat in the section, between hairlines, with no box of its own. Where it lands shows on the row
//! chosen, the usual place unless another is chosen from beside Clone. One on this computer already is added from
//! where it is, not cloned again. A host not connected yet connects in place, in the room the list had, as a new
//! project's does.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::IconName,
    primitives::{
        Align, Button, ButtonProps, ButtonSize, ButtonVariant, Heading, HeadingLevel, Menu,
        MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator, SplitButton, SplitButtonProps,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use serde::Deserialize;

use crate::project_setup::{HostedRepository, SetupHost, SetupRepositories};

static STYLES: Module = Module::new("setup/RepositoryClone/RepositoryClone.module.css");

/// What a story's JSON gives it beside its handlers and a host's walk.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryCloneProps {
    pub hosts: Vec<SetupHost>,
    /// `None` while they are read.
    pub repositories: Option<Vec<HostedRepository>>,
    /// The hosts whose repositories couldn't be read, by id.
    pub failed: Vec<SharedString>,
    pub query: SharedString,
    /// A repository a pasted URL names: shown alone, in place of those found.
    pub pasted: Option<HostedRepository>,
    pub chosen: Option<SharedString>,
    /// The folder it is cloned into, as the person knows the place; `None` where there's nowhere usual yet.
    #[serde(rename = "where")]
    pub place: Option<SharedString>,
    /// The list's height, kept whatever it shows.
    pub height: Option<f32>,
}

type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A repository cloned into a project that has some already.
#[derive(IntoElement)]
pub struct RepositoryClone {
    id: ElementId,
    props: RepositoryCloneProps,
    connecting: Option<AnyElement>,
    level: HeadingLevel,
    on_retry: Option<Then>,
    on_query: Option<Named>,
    on_choose: Option<Named>,
    on_connect: Option<Named>,
    on_where: Option<Then>,
    on_clone: Option<Then>,
    on_cancel: Option<Then>,
}

impl RepositoryClone {
    pub fn new(id: impl Into<ElementId>, props: RepositoryCloneProps) -> RepositoryClone {
        RepositoryClone {
            id: id.into(),
            props,
            connecting: None,
            level: HeadingLevel::H4,
            on_retry: None,
            on_query: None,
            on_choose: None,
            on_connect: None,
            on_where: None,
            on_clone: None,
            on_cancel: None,
        }
    }

    /// A host being connected, in place: its walk, in the room the list had.
    pub fn connecting(mut self, connecting: impl IntoElement) -> RepositoryClone {
        self.connecting = Some(connecting.into_any_element());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> RepositoryClone {
        self.level = level;
        self
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RepositoryClone {
        self.on_retry = Some(Rc::new(on));
        self
    }

    pub fn on_query(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryClone {
        self.on_query = Some(Rc::new(on));
        self
    }

    pub fn on_choose(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryClone {
        self.on_choose = Some(Rc::new(on));
        self
    }

    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryClone {
        self.on_connect = Some(Rc::new(on));
        self
    }

    /// Asks the person where it goes.
    pub fn on_where(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RepositoryClone {
        self.on_where = Some(Rc::new(on));
        self
    }

    pub fn on_clone(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RepositoryClone {
        self.on_clone = Some(Rc::new(on));
        self
    }

    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RepositoryClone {
        self.on_cancel = Some(Rc::new(on));
        self
    }
}

/// An id under `id`.
fn sub(id: &ElementId, part: &'static str) -> ElementId {
    ElementId::from((id.clone(), part))
}

/// `name` in `place`, with what that computer puts between folders: `~\code\api` on Windows.
pub fn under(place: &str, name: &str) -> String {
    let between = if place.contains('\\') { '\\' } else { '/' };
    format!("{place}{between}{name}")
}

/// Where the one chosen lands: in the place shown, under its name; nowhere said where it is here already, or there
/// is nowhere usual.
pub fn landing(picked: Option<&HostedRepository>, place: Option<&str>) -> Option<String> {
    match (picked, place) {
        (Some(picked), Some(place)) if picked.here.is_none() => Some(under(place, &picked.name)),
        _ => None,
    }
}

impl RenderOnce for RepositoryClone {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.repository_clone;
        let id = self.id;
        let props = self.props;
        let picked = props.chosen.as_ref().and_then(|chosen| {
            match &props.pasted {
                Some(pasted) if pasted.id == *chosen => Some(pasted),
                _ => props
                    .repositories
                    .iter()
                    .flatten()
                    .find(|one| one.id == *chosen),
            }
            .cloned()
        });
        let here = picked.as_ref().and_then(|picked| picked.here.clone());
        let lands = landing(picked.as_ref(), props.place.as_deref());

        let mut cancel = Button::new(sub(&id, "cancel"), t.cancel)
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Quiet);
        if let Some(on) = self.on_cancel {
            cancel = cancel.on_click(move |_, window, cx| on(window, cx));
        }
        let on_clone = self.on_clone;
        let act = if here.is_some() {
            let mut add = Button::new(sub(&id, "add"), t.add)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Signal)
                .icon(IconName::Plus);
            if let Some(on) = on_clone {
                add = add.on_click(move |_, window, cx| on(window, cx));
            }
            add.into_any_element()
        } else {
            let mut clone =
                SplitButton::new(sub(&id, "clone"), t.clone, t.r#where).props(SplitButtonProps {
                    button: ButtonProps {
                        size: ButtonSize::Small,
                        variant: ButtonVariant::Signal,
                        icon: Some(IconName::Download),
                        disabled: picked.is_none(),
                        ..ButtonProps::default()
                    },
                    more_label: t.r#where.into(),
                });
            if let Some(on) = on_clone {
                clone = clone.on_click(move |_, window, cx| on(window, cx));
            }
            let (menu_id, place, on_where) =
                (sub(&id, "where"), props.place.clone(), self.on_where);
            clone
                .menu(move |trigger| {
                    let mut menu = Menu::new(menu_id, trigger, t.r#where).align(Align::End);
                    if let Some(place) = place {
                        menu = menu
                            .child(
                                MenuRadioGroup::new(t.goes_in, place.clone())
                                    .child(MenuRadioItem::new(place.clone(), place)),
                            )
                            .child(MenuSeparator::new());
                    }
                    let mut elsewhere = MenuItem::new(t.elsewhere).icon(IconName::Folder);
                    if let Some(on) = on_where {
                        elsewhere = elsewhere.on_select(move |_, window, cx| on(window, cx));
                    }
                    menu.child(elsewhere).into_any_element()
                })
                .into_any_element()
        };

        let mut repositories = SetupRepositories::new(
            sub(&id, "repositories"),
            props.hosts,
            props.repositories,
            props.height.unwrap_or(220.),
        )
        .failed(props.failed)
        .query(props.query)
        .pasted(props.pasted)
        .chosen(props.chosen.into_iter().collect())
        .connecting(self.connecting)
        .landing(lands.map(SharedString::from))
        .actions(vec![cancel.into_any_element(), act]);
        if let Some(on) = self.on_retry {
            repositories = repositories.on_retry(move |window, cx| on(window, cx));
        }
        if let Some(on) = self.on_query {
            repositories = repositories.on_query(move |query, window, cx| on(query, window, cx));
        }
        if let Some(on) = self.on_choose {
            repositories = repositories.on_choose(move |id, window, cx| on(id, window, cx));
        }
        if let Some(on) = self.on_connect {
            repositories = repositories.on_connect(move |host, window, cx| on(host, window, cx));
        }

        el(&STYLES, "clone")
            .tag("section")
            .on(div().id(id.clone()).role(Role::Region).aria_label(t.title))
            .observed()
            // `<VisuallyHidden><Heading>`: the section's heading, clipped away to a pixel.
            .element(
                div()
                    .absolute()
                    .m(px(-1.))
                    .w(px(1.))
                    .h(px(1.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(Heading::new(sub(&id, "title"), self.level, t.title)),
            )
            .element(repositories)
    }
}

#[cfg(test)]
mod tests {
    use super::under;

    #[test]
    fn a_clone_lands_under_its_place_as_that_computer_writes_it() {
        assert_eq!(under("~/code", "api"), "~/code/api");
        assert_eq!(under(r"~\code", "api"), r"~\code\api");
    }
}
