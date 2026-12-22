//! Opens a task's folder in one of the editors on this computer, at a file and line: the one Settings says files open in
//! (the first found until one is chosen), or another from its menu, which becomes the one they open in. The system's file
//! manager (Finder, File Explorer, Files) shows the file. In a window on another computer's workspace, the editors here
//! that open a folder over SSH open the workspace's own, where the workspace says it is (`PlaceInTask`, `PlaceOfCode`),
//! through the SSH the window reaches it by (the renderer's `shared/code/OpenIn.tsx`).

use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{HERE, Read, ReadKey, Workspace, command_id};
use althar_contract::{EditorPlace, OpenInEditorPayload, PlaceInTaskPayload, calls};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};

use crate::model::Scope;
use crate::shared::window::preferences::PreferencesModel;

/// The system's file managers, by the names they are listed by: they show a file rather than open it.
const FILE_MANAGERS: [&str; 3] = ["Finder", "File Explorer", "Files"];

/// What the buttons that open say: "Open in Zed", or "Show in Finder".
pub fn text_in(name: &str) -> String {
    let open_in = &words().app.conversation.open_in;
    if FILE_MANAGERS.contains(&name) {
        open_in.show_in(name)
    } else {
        open_in.open_in(name)
    }
}

/// What the menu that holds the other editors is called.
pub fn text_more() -> &'static str {
    words().app.conversation.open_in.more
}

/// An editor found here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    pub id: String,
    pub name: String,
}

/// What the window asks of the shell for another computer's workspace: the editors here that open a folder over SSH
/// (`host.workspaces`).
// host: workspaces once ported
pub trait WorkspaceEditors {
    /// The editors here that open a workspace's folder over SSH.
    fn editors(&self) -> BoxedLocal<Vec<Editor>>;
    /// Opens a place on another computer's workspace in an editor here, at a line: whether it opened.
    fn open_in_editor(
        &self,
        editor: &str,
        folder: &str,
        file: Option<&str>,
        line: Option<i64>,
    ) -> BoxedLocal<bool>;
}

/// The one files open in (`usePreferences`' editor).
// shared/window/usePreferences once ported
pub trait EditorChoice {
    fn editor(&self) -> Option<String>;
    fn set_editor(&self, editor: &str);
}

/// The one the app's preferences keep.
pub struct EditorKept(pub PreferencesModel);

impl EditorChoice for EditorKept {
    fn editor(&self) -> Option<String> {
        self.0.now().editor
    }

    fn set_editor(&self, editor: &str) {
        self.0.set("editor", editor);
    }
}

/// Opens a place on another computer's workspace in an editor here, at a line: whether it opened.
pub async fn open_on_workspace(
    host: Option<&dyn WorkspaceEditors>,
    editor: &str,
    place: Option<&EditorPlace>,
    line: Option<i64>,
) -> bool {
    let (Some(place), Some(host)) = (place, host) else {
        return false;
    };
    let line = place.file.as_ref().and(line);
    host.open_in_editor(editor, &place.folder, place.file.as_deref(), line)
        .await
}

/// The editors read once for the window: this computer's own, or, in a window on another's workspace, those here that
/// open its files over SSH; none on a workspace too old to say where they are (`editorsOf`).
fn editors_read(
    here: bool,
    can_place: bool,
    host: Option<Rc<dyn WorkspaceEditors>>,
) -> Read<Vec<Editor>> {
    Read::new(ReadKey::new("editors"), move |calls, lane| {
        let host = host.clone();
        let listed = here.then(|| calls.call_in::<calls::ListEditors>(Default::default(), lane));
        async move {
            match (listed, host) {
                (Some(listed), _) => Ok(listed
                    .await?
                    .into_iter()
                    .map(|editor| Editor {
                        id: editor.id,
                        name: editor.name,
                    })
                    .collect()),
                (None, Some(host)) if can_place => Ok(host.editors().await),
                _ => Ok(Vec::new()),
            }
        }
        .boxed_local()
    })
    .stale_after(None)
    .kept_for(None)
}

/// The editors found here, the one files open in, and opening in one, which then becomes the one (`useEditorList`,
/// `useEditorsRead`).
pub struct EditorList {
    workspace: Rc<Workspace>,
    read: Read<Vec<Editor>>,
    watch: Watch<Vec<Editor>>,
    choice: Rc<dyn EditorChoice>,
}

impl EditorList {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Option<Rc<dyn WorkspaceEditors>>,
        choice: Rc<dyn EditorChoice>,
        scope: &Scope,
    ) -> EditorList {
        let can_place = workspace
            .calls()
            .can_call(<calls::PlaceInTask as althar_contract::Call>::RULES.tag);
        let read = editors_read(workspace.id == HERE, can_place, host);
        let told = scope.clone();
        let watch = workspace.reads().watch(&read, true, move || told.changed());
        EditorList {
            workspace,
            read,
            watch,
            choice,
        }
    }

    /// Every editor found here, in the order they are offered; Finder last. None until they are read.
    pub fn editors(&self) -> Vec<Editor> {
        self.watch
            .data()
            .map(|editors| (*editors).clone())
            .unwrap_or_default()
    }

    /// The one files open in, or none until the editors are read, or where there are none.
    pub fn main(&self) -> Option<Editor> {
        let editors = self.editors();
        let chosen = self.choice.editor();
        editors
            .iter()
            .find(|editor| Some(&editor.id) == chosen.as_ref())
            .or(editors.first())
            .cloned()
    }

    /// Not read yet: no editors isn't known to be none.
    pub fn loading(&self) -> bool {
        self.watch.data().is_none() && self.watch.failed().is_none()
    }

    /// Being looked for.
    pub fn looking(&self) -> bool {
        self.watch.reading()
    }

    /// Looks again.
    pub fn again(&self) {
        self.workspace.reads().invalidate(
            &self.read.key,
            althar_client::reads::Again::All,
            althar_contract::Lane::Immediate,
        );
    }

    /// Makes `editor` the one files open in, where it isn't already.
    pub fn choose(&self, editor: &str) {
        if self.choice.editor().as_deref() != Some(editor) {
            self.choice.set_editor(editor);
        }
    }
}

/// The editors on this computer, the one files open in, and opening a task's folder in one (`useEditors`).
pub struct Editors {
    list: EditorList,
    host: Option<Rc<dyn WorkspaceEditors>>,
    task_id: String,
    scope: Scope,
}

/// A file and line to open at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct At {
    pub path: Option<String>,
    pub line: Option<i64>,
}

impl Editors {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Option<Rc<dyn WorkspaceEditors>>,
        choice: Rc<dyn EditorChoice>,
        task_id: &str,
        scope: &Scope,
    ) -> Editors {
        Editors {
            list: EditorList::new(workspace, host.clone(), choice, scope),
            host,
            task_id: task_id.to_owned(),
            scope: scope.clone(),
        }
    }

    pub fn list(&self) -> &EditorList {
        &self.list
    }

    /// Opens the task's folder in an editor, at a file and line where given, and keeps it as the one files open in.
    pub fn open(&self, editor: &str, at: &At) {
        self.list.choose(editor);
        let workspace = &self.list.workspace;
        if workspace.id != HERE {
            let place = workspace
                .calls()
                .call::<calls::PlaceInTask>(PlaceInTaskPayload {
                    task_id: self.task_id.clone(),
                    path: at.path.clone(),
                    ..Default::default()
                });
            let (host, editor, line) = (self.host.clone(), editor.to_owned(), at.line);
            self.scope.detach(async move {
                if let Ok(place) = place.await {
                    open_on_workspace(host.as_deref(), &editor, place.as_ref(), line).await;
                }
            });
            return;
        }
        let sent = workspace
            .calls()
            .call::<calls::OpenInEditor>(OpenInEditorPayload {
                task_id: self.task_id.clone(),
                editor: editor.to_owned(),
                path: at.path.clone(),
                line: at.line.map(|line| (line as f64).into()),
                command_id: command_id(),
                ..Default::default()
            });
        self.scope.detach(async move {
            let _ = sent.await;
        });
    }
}
