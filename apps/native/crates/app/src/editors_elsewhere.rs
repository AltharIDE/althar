//! This computer's editors, opening a folder on a workspace elsewhere (Electron's `althar:workspaces-editors` and
//! `althar:workspaces-open-in-editor`): over the SSH the window reaches it by, or in its WSL distro; none where it reaches
//! the workspace another way. A place is one the workspace said, checked again here as a path on it, and each link is the
//! editor's own. The editors found here are this computer's runtime's to say.

use std::rc::Rc;

use althar_client::elsewhere::model::Reach;
use althar_client::{HERE, Workspaces};
use althar_contract::calls;
use althar_shell::system::open::open_external;
use althar_shell::workspaces::editors::{
    Editor, editors_in_wsl, editors_over_ssh, is_workspace_place, links_in_wsl, links_over_ssh,
};
use althar_window::shared::code::open_in;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::AsyncApp;

pub struct AppEditorsElsewhere {
    pub reach: Reach,
    pub workspaces: Rc<Workspaces>,
    pub cx: AsyncApp,
}

/// The editors found on this computer that open a folder where the workspace is.
async fn found(reach: &Reach, workspaces: &Workspaces) -> Vec<Editor> {
    let Some(here) = workspaces.workspace(HERE) else {
        return Vec::new();
    };
    let listed = here.calls().call::<calls::ListEditors>(Default::default());
    let all: Vec<Editor> = (listed.await.unwrap_or_default().into_iter())
        .map(|one| Editor {
            id: one.id,
            name: one.name,
        })
        .collect();
    match reach {
        Reach::Ssh { .. } => editors_over_ssh(&all),
        Reach::Wsl { .. } => editors_in_wsl(&all),
        Reach::Https { .. } => Vec::new(),
    }
}

impl open_in::WorkspaceEditors for AppEditorsElsewhere {
    fn editors(&self) -> BoxedLocal<Vec<open_in::Editor>> {
        let (reach, workspaces) = (self.reach.clone(), self.workspaces.clone());
        async move {
            (found(&reach, &workspaces).await.into_iter())
                .map(|one| open_in::Editor {
                    id: one.id,
                    name: one.name,
                })
                .collect()
        }
        .boxed_local()
    }

    fn open_in_editor(
        &self,
        editor: &str,
        folder: &str,
        file: Option<&str>,
        line: Option<i64>,
    ) -> BoxedLocal<bool> {
        let (reach, workspaces, cx) =
            (self.reach.clone(), self.workspaces.clone(), self.cx.clone());
        let (editor, folder) = (editor.to_owned(), folder.to_owned());
        let file = file.map(str::to_owned);
        async move {
            if !is_workspace_place(Some(&folder), Some(file.as_deref()))
                || !(found(&reach, &workspaces).await.iter()).any(|one| one.id == editor)
            {
                return false;
            }
            let line = line
                .and_then(|line| u32::try_from(line).ok())
                .filter(|line| *line > 0);
            let links = match &reach {
                Reach::Ssh { ssh } => links_over_ssh(&editor, ssh, &folder, file.as_deref(), line),
                Reach::Wsl { wsl } => links_in_wsl(&editor, wsl, &folder, file.as_deref(), line),
                Reach::Https { .. } => Vec::new(),
            };
            // The system's opener is waited on off the window's thread: the folder first, then the file.
            (cx.background_executor())
                .spawn(async move {
                    !links.is_empty() && links.iter().all(|link| open_external(link).is_ok())
                })
                .await
        }
        .boxed_local()
    }
}
