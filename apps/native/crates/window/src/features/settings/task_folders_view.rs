//! Finished tasks' folders, drawn: when they go and what of the disk they take, this computer's, or another workspace's
//! in its place in Computers (`SettingsPage.tsx`, `Folders`).

use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_kit_setup::task_folders::{
    Disk, FinishedFolder, HeldFolder, TaskFolders, TaskFoldersProps,
};
use althar_words::words;

use super::choices::alike;
use super::task_folders::TaskFoldersModel;
use crate::navigation::Place;
use crate::shared::words::{ago, name_of};
use crate::views::Goes;

/// The row; none until it is read. `workspace` is whose tasks they are, by its id, for opening one.
pub fn task_folders(
    model: &Rc<TaskFoldersModel>,
    lit: bool,
    goes: &Goes,
    workspace: &Workspace,
) -> Option<TaskFolders> {
    let wait = model.wait()?;
    let read = model.folders();
    let now = althar_words::clock::now();
    let (mut goes_now, mut held) = (Vec::new(), Vec::new());
    for folder in read.iter().flat_map(|read| &read.folders) {
        let row = FinishedFolder {
            id: folder.task_id.clone().into(),
            title: folder.title.clone().into(),
            kind: alike(&folder.kind).unwrap_or_default(),
            when: ago(&folder.settled_at, now).into(),
            bytes: folder.bytes.map(|bytes| bytes.get()),
        };
        match &folder.held {
            None => goes_now.push(row),
            Some(why) => held.push(HeldFolder {
                why: alike(&why.why).unwrap_or_default(),
                count: why.count.map(|count| count as f64),
                id: row.id,
                title: row.title,
                kind: row.kind,
                when: row.when,
                bytes: row.bytes,
            }),
        }
    }
    model.look();
    let waits = model.clone();
    let mut row = TaskFolders::new(
        "task-folders",
        TaskFoldersProps {
            wait: alike(&wait).unwrap_or_default(),
            disk: (read.as_ref())
                .and_then(|read| read.disk.as_ref())
                .map(|disk| Disk {
                    total: disk.total.get(),
                    used: disk.used.get(),
                }),
            goes: goes_now,
            held,
            measuring: read.as_ref().is_some_and(|read| read.measuring),
            freed: model.freed(),
            busy: model.busy().map(Into::into),
            error: model.error().map(Into::into),
            lit,
            listed: read.is_some(),
        },
    )
    .on_wait(move |wait, _, _| {
        if let Some(wait) = alike(&wait.as_str()) {
            waits.set_wait(wait);
        }
    });
    // A workspace's finished tasks keep their commits there.
    if workspace.id != HERE {
        let home = name_of(workspace).name;
        row = row.kept_on(move |count| words().app.settings.setting.kept_on(&home, count));
    }
    if model.removes() {
        let (cleans, removes) = (model.clone(), model.clone());
        row = row
            .on_clean_up(move |_, _| cleans.clean_up())
            .on_remove(move |id, _, _| removes.remove(id));
    }
    let (opens, goes, on) = (model.clone(), goes.clone(), workspace.id.clone());
    Some(row.on_open(move |id, _, cx| {
        if let Some(thread) = opens.thread_of(id) {
            goes.go(Place::thread(thread).in_workspace(on.clone()), cx);
        }
    }))
}
