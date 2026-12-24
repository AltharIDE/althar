//! A project's repositories drawn (the renderer's `Repositories.tsx` and `CloneInto.tsx`): the kit's map of them, each
//! folder on this computer a module fanning into the code host its work goes to, pressed to open the repository's own
//! page; and, under it, what chooses one to clone.

use std::rc::Rc;

use althar_contract::ConnectionList;
use althar_kit::primitives::{HeadingLevel, Problem};
use althar_kit_screens::ProjectRepositories;
use althar_kit_setup::repository_clone::{RepositoryClone, RepositoryCloneProps};
use althar_kit_setup::repository_map::{ReadingFolder, RepositoryMapProps};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};

use super::clone_into::CloneInto;
use super::entries::{entry_of, host_id, hosts_of, opening_of_host};
use super::model::RepositoriesModel;
use crate::features::connections::dialog_view::Opening;
use crate::features::new_project::side_view::{host_shown, row, walk_in_place};
use crate::model::State;
use crate::shared::window::pending_view::part_pending;
use crate::shared::words::{service_id, service_named};

/// Connects a host the work goes to, over the page.
pub type OnConnect = Rc<dyn Fn(Opening, &mut Window, &mut App)>;
/// Opens a repository's own page, in place of the section's.
pub type OnOpen = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The panel that chooses one to clone.
fn clone_into(
    place: &str,
    panel: &Rc<CloneInto>,
    model: &RepositoriesModel,
    list: Option<&ConnectionList>,
) -> AnyElement {
    let have = model.repositories().unwrap_or_default();
    let shown = panel.shown(list, &have);
    let on = |does: fn(&Rc<CloneInto>)| {
        let panel = panel.clone();
        move |_: &mut Window, _: &mut App| does(&panel)
    };
    let (typing, choosing, connecting) = (panel.clone(), panel.clone(), panel.clone());
    let (cloning, kept) = (panel.clone(), list.cloned());
    let mut clone = RepositoryClone::new(
        "clone-into",
        RepositoryCloneProps {
            hosts: shown.hosts.hosts.iter().map(host_shown).collect(),
            repositories: shown
                .repositories
                .as_ref()
                .map(|all| all.iter().map(row).collect()),
            failed: shown
                .hosts
                .failed
                .iter()
                .map(|service| service_id(*service).into())
                .collect(),
            query: shown.query.into(),
            pasted: shown.pasted.as_ref().map(row),
            chosen: shown.chosen.map(Into::into),
            place: shown.place.map(Into::into),
            height: None,
        },
    )
    .on_retry(on(|panel| panel.lists().retry()))
    .on_query(move |query, _, _| typing.on_query(query))
    .on_choose(move |id, _, _| choosing.choose(id))
    .on_connect(move |host, _, _| {
        if let Some(service) = service_named(host) {
            connecting.connect(service);
        }
    })
    .on_where(on(|panel| panel.choose_place()))
    .on_clone(move |_, _| cloning.clone_chosen(kept.as_ref()))
    .on_cancel(on(|panel| panel.put_away()));
    if let Some(walk) = panel.connecting() {
        let ending = panel.clone();
        clone = clone.connecting(walk_in_place(&walk, place, move || ending.end_connect()));
    }
    clone.into_any_element()
}

/// The repositories, the panel that clones one open where `cloning` has it.
#[allow(clippy::too_many_arguments)]
pub fn repositories(
    place: &str,
    model: &RepositoriesModel,
    list: Option<&ConnectionList>,
    cloning: &State<Option<Rc<CloneInto>>>,
    on_clone: impl Fn(&mut Window, &mut App) + 'static,
    on_connect: OnConnect,
    on_open: OnOpen,
    focused: Option<SharedString>,
) -> AnyElement {
    let Some(all) = model.repositories() else {
        return match model.error() {
            Some(error) => Problem::new("repositories-error", error).into_any_element(),
            None => part_pending("repositories-reading", words().app.shared.pending.page)
                .into_any_element(),
        };
    };
    let t = &words().app.connections.repositories;
    let (adding, dropping) = (model.clone(), model.clone());
    let hosts: Vec<_> = all.iter().filter_map(|one| one.host.clone()).collect();
    let known = list.cloned();
    let panel = cloning.cloned().filter(|panel| !panel.done());
    ProjectRepositories::new(
        "repositories",
        RepositoryMapProps {
            repositories: all.iter().map(entry_of).collect(),
            hosts: hosts_of(&all),
            reading: model
                .reading()
                .into_iter()
                .map(|one| ReadingFolder {
                    id: one.id.into(),
                    name: one.name.into(),
                    place: one.place.into(),
                })
                .collect(),
            focused,
        },
    )
    .note(t.note(place, model.worktrees().as_deref()))
    .place(place.to_owned())
    .adding(model.adding())
    .error(model.error())
    .heading_level(HeadingLevel::H3)
    .cloning(panel.map(|panel| {
        let (place, model, list) = (place.to_owned(), model.clone(), list.cloned());
        move |_: &mut Window, _: &mut App| clone_into(&place, &panel, &model, list.as_ref())
    }))
    .on_add(move |_, _| adding.add())
    .on_drop(move |paths, _, _| dropping.add_dropped(paths))
    .on_clone(on_clone)
    .on_open(move |id, window, cx| on_open(id, window, cx))
    .on_connect(move |id, window, cx| {
        let host = hosts.iter().find(|host| host_id(host) == id.as_ref());
        on_connect(opening_of_host(known.as_ref(), host), window, cx);
    })
    .into_any_element()
}
