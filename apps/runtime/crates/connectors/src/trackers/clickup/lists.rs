//! ClickUp's lists: where a task is filed, by its space and folders; each with its statuses, its people and its space's tags.

use super::answers::{Id, Named, StatusAnswer, User, Workspace};
use super::{ClickUp, named, not_found};
use crate::errors::ConnectorFailed;
use crate::http::together;
use crate::model::{Asked, Container, Issue};
use crate::shape::shape;

shape! {
    /// A list, with its statuses in their order and the space it is in.
    pub(super) struct ListAnswer {
        id: String,
        name: String,
        statuses?: Option<Vec<StatusAnswer>>,
        space?: Option<Id>,
    }

    struct NamedList { id: String, name: String, archived?: Option<bool> }
    struct Lists { lists: Vec<NamedList> }

    struct Folder {
        id?: String,
        name: String,
        hidden?: Option<bool>,
        // A subfolder comes in the same list as the folders, with the one it is in.
        parent_folder?: Option<String>,
        lists?: Option<Vec<NamedList>>,
    }
    struct Folders { folders: Vec<Folder> }

    struct Spaces { spaces: Vec<Workspace> }
    struct SpaceIds { spaces: Vec<Id> }
    struct OfTask { list: Id }
    struct Tags { tags: Vec<Named> }
    struct Members { members: Vec<User> }
}

impl ListAnswer {
    pub(super) fn statuses(&self) -> &[StatusAnswer] {
        let statuses = self.statuses.as_ref().and_then(Option::as_deref);
        statuses.unwrap_or_default()
    }

    /// The space it is in.
    pub(super) fn space(&self) -> Option<&str> {
        let space = self.space.iter().flatten().next();
        space.map(|space| space.id.as_str())
    }
}

impl ClickUp {
    /// A list, with its statuses and its space.
    pub(super) async fn list_of(&self, id: &str) -> Result<ListAnswer, ConnectorFailed> {
        self.get(&format!("/list/{}", named(id, "list")?)).await
    }

    /// The list a task is on.
    pub(super) async fn list_of_task(&self, issue: &Issue) -> Result<ListAnswer, ConnectorFailed> {
        let task = named(&issue.id, "task")?;
        let OfTask { list } = self.get(&format!("/task/{task}")).await?;
        self.list_of(&list.id).await
    }

    /// A space's tags, by name.
    pub(super) async fn tags_of(&self, space: &str) -> Result<Vec<String>, ConnectorFailed> {
        let space = named(space, "space")?;
        let Tags { tags } = self.get(&format!("/space/{space}/tag")).await?;
        Ok(tags.into_iter().map(|tag| tag.name).collect())
    }

    /// A list's people.
    pub(super) async fn members_of(&self, list: &str) -> Result<Vec<User>, ConnectorFailed> {
        let Members { members } = self.get(&format!("/list/{list}/member")).await?;
        Ok(members)
    }

    /// The workspace a list is in: the only one, or the one whose spaces have the list's.
    pub(super) async fn team_of_list(&self, list: &ListAnswer) -> Result<String, ConnectorFailed> {
        let mut teams = self.workspaces().await?;
        if teams.len() == 1 {
            return Ok(teams.remove(0).id);
        }
        for team in teams {
            let id = named(&team.id, "workspace")?;
            let SpaceIds { spaces } = self
                .get(&format!("/team/{id}/space?archived=false"))
                .await?;
            if spaces
                .iter()
                .any(|one| Some(one.id.as_str()) == list.space())
            {
                return Ok(team.id);
            }
        }
        Err(not_found("list’s workspace", &list.id))
    }

    /// Every list on the account's workspaces, by space and folder: those archived left out.
    pub(super) async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        let teams = self.workspaces().await?;
        let several = teams.len() > 1;
        let mut asking: Vec<Asked<'_, Vec<Container>>> = Vec::new();
        for team in &teams {
            asking.push(Box::pin(self.lists_in_team(team, several)));
        }
        Ok(together(2, asking).await?.concat())
    }

    /// A workspace's lists, named with it where there are several.
    async fn lists_in_team(
        &self,
        team: &Workspace,
        several: bool,
    ) -> Result<Vec<Container>, ConnectorFailed> {
        let id = named(&team.id, "workspace")?;
        let Spaces { spaces } = self
            .get(&format!("/team/{id}/space?archived=false"))
            .await?;
        let mut asking: Vec<Asked<'_, Vec<Container>>> = Vec::new();
        for space in &spaces {
            let within = several.then_some(team.name.as_str());
            asking.push(Box::pin(self.lists_in_space(space, within)));
        }
        Ok(together(4, asking).await?.concat())
    }

    async fn lists_in_space(
        &self,
        space: &Workspace,
        within: Option<&str>,
    ) -> Result<Vec<Container>, ConnectorFailed> {
        let id = named(&space.id, "space")?;
        let folders = format!("/space/{id}/folder?archived=false");
        let Folders { folders } = self.get(&folders).await?;
        let lists = format!("/space/{id}/list?archived=false");
        let Lists { lists } = self.get(&lists).await?;
        let mut place: Vec<&str> = within.into_iter().collect();
        place.push(&space.name);
        let open = |list: &&NamedList| list.archived != Some(Some(true));
        let container = |list: &NamedList, at: &[&str]| {
            let parts = at.iter().copied().chain([list.name.as_str()]);
            let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
            Container {
                id: list.id.clone(),
                key: None,
                name: parts.join(" / "),
            }
        };
        let mut found: Vec<Container> = Vec::new();
        found.extend(
            lists
                .iter()
                .filter(open)
                .map(|list| container(list, &place)),
        );
        for folder in &folders {
            let at = [place.clone(), folder.path(&folders)].concat();
            let lists = folder.lists.iter().flatten().flatten().filter(open);
            found.extend(lists.map(|list| container(list, &at)));
        }
        Ok(found)
    }
}

impl Folder {
    /// Its path from its space: its parents' names, outermost first, a hidden one's left out; a loop stops where it began.
    fn path<'a>(&'a self, folders: &'a [Folder]) -> Vec<&'a str> {
        let mut names = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        let mut at = Some(self);
        while let Some(folder) = at {
            if let Some(id) = &folder.id {
                if seen.contains(&id.as_str()) {
                    break;
                }
                seen.push(id);
            }
            if folder.hidden != Some(Some(true)) {
                names.push(folder.name.as_str());
            }
            let parent = folder.parent_folder.iter().flatten().next();
            at = parent.and_then(|parent| {
                let mut last = folders.iter().rev();
                last.find(|one| one.id.as_ref() == Some(parent))
            });
        }
        names.reverse();
        names
    }
}
