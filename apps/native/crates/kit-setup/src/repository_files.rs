//! `setup/RepositoryFiles`: skill and OpenSpec files in a project's repositories, in its settings: three separate
//! permissions, each off until the person turns it on. Althar never writes such files into a repository itself; an
//! agent may, and commit them with a task's work. Off, a push of a task's commits that hold them is held back, so
//! they stay on the device. Allowing a kind of file in the repository never allows pushing it, which is a switch of
//! its own. Each switch is a new revision of the project's rules.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    primitives::{FieldError, Switch},
};
use althar_words::{
    types::{RepositoryFilesText, RepositoryFilesTextTitle},
    words,
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/RepositoryFiles/RepositoryFiles.module.css");

/// Which of the three permissions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RepositoryFile {
    WriteSkills,
    WriteOpenSpec,
    PushProtected,
}

impl RepositoryFile {
    /// The three, in the order they are listed.
    pub const ORDER: [RepositoryFile; 3] = [
        RepositoryFile::WriteSkills,
        RepositoryFile::WriteOpenSpec,
        RepositoryFile::PushProtected,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            RepositoryFile::WriteSkills => "writeSkills",
            RepositoryFile::WriteOpenSpec => "writeOpenSpec",
            RepositoryFile::PushProtected => "pushProtected",
        }
    }
}

/// Something said of each permission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryFilesValue {
    pub write_skills: bool,
    pub write_open_spec: bool,
    pub push_protected: bool,
}

impl RepositoryFilesValue {
    pub fn of(self, file: RepositoryFile) -> bool {
        match file {
            RepositoryFile::WriteSkills => self.write_skills,
            RepositoryFile::WriteOpenSpec => self.write_open_spec,
            RepositoryFile::PushProtected => self.push_protected,
        }
    }

    /// With `file` turned to `on`.
    pub fn with(mut self, file: RepositoryFile, on: bool) -> RepositoryFilesValue {
        match file {
            RepositoryFile::WriteSkills => self.write_skills = on,
            RepositoryFile::WriteOpenSpec => self.write_open_spec = on,
            RepositoryFile::PushProtected => self.push_protected = on,
        }
        self
    }
}

/// Words said of each permission, where a consumer says its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EachFile {
    pub write_skills: SharedString,
    pub write_open_spec: SharedString,
    pub push_protected: SharedString,
}

impl EachFile {
    fn of(&self, file: RepositoryFile) -> SharedString {
        match file {
            RepositoryFile::WriteSkills => self.write_skills.clone(),
            RepositoryFile::WriteOpenSpec => self.write_open_spec.clone(),
            RepositoryFile::PushProtected => self.push_protected.clone(),
        }
    }
}

/// The words a consumer says in place of the kit's (`text`), as with the device named: "this Mac".
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryFilesSaid {
    pub line: Option<SharedString>,
    pub title: Option<EachFile>,
    pub allows: Option<EachFile>,
    pub off: Option<EachFile>,
    pub on: Option<EachFile>,
}

/// The words, with the device named as the consumer names it: "this Mac"; or for a device with no name of its own.
pub fn repository_files_words(device: Option<&str>) -> RepositoryFilesText {
    words().kit.setup.repository_files(device)
}

/// What a story's JSON gives it beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryFilesProps {
    pub value: RepositoryFilesValue,
    /// Why the last one switched didn't hold.
    pub error: Option<SharedString>,
    pub text: RepositoryFilesSaid,
}

type Change = Rc<dyn Fn(RepositoryFile, bool, &mut Window, &mut App)>;

/// The three permissions, each a switch with what it allows under its name.
#[derive(IntoElement)]
pub struct RepositoryFiles {
    id: ElementId,
    props: RepositoryFilesProps,
    on_change: Option<Change>,
    style: StyleRefinement,
}

impl RepositoryFiles {
    pub fn new(id: impl Into<ElementId>, value: RepositoryFilesValue) -> RepositoryFiles {
        RepositoryFiles {
            id: id.into(),
            props: RepositoryFilesProps {
                value,
                ..RepositoryFilesProps::default()
            },
            on_change: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: RepositoryFilesProps) -> RepositoryFiles {
        self.props = props;
        self
    }

    pub fn error(mut self, error: impl Into<SharedString>) -> RepositoryFiles {
        self.props.error = Some(error.into());
        self
    }

    pub fn text(mut self, text: RepositoryFilesSaid) -> RepositoryFiles {
        self.props.text = text;
        self
    }

    /// Turns one on or off.
    pub fn on_change(
        mut self,
        on: impl Fn(RepositoryFile, bool, &mut Window, &mut App) + 'static,
    ) -> RepositoryFiles {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl Styled for RepositoryFiles {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The kit's words for each permission, as a consumer's.
fn each(kit: &RepositoryFilesTextTitle) -> EachFile {
    EachFile {
        write_skills: kit.write_skills.clone().into(),
        write_open_spec: kit.write_open_spec.clone().into(),
        push_protected: kit.push_protected.clone().into(),
    }
}

impl RenderOnce for RepositoryFiles {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let kit = repository_files_words(None);
        let said = self.props.text;
        let line = said.line.unwrap_or_else(|| kit.line.clone().into());
        let title = said.title.unwrap_or_else(|| each(&kit.title));
        let allows = said.allows.unwrap_or_else(|| each(&kit.allows));
        let off = said.off.unwrap_or_else(|| each(&kit.off));
        let on = said.on.unwrap_or_else(|| each(&kit.on));
        let value = self.props.value;
        let id = self.id;
        let rows = RepositoryFile::ORDER.into_iter().map(|file| {
            let allowed = value.of(file);
            let name = title.of(file);
            let what = allows.of(file);
            let change = self.on_change.clone();
            let mut switch = Switch::new((id.clone(), file.as_str()), allowed)
                .label(name.clone())
                .described_by(what.clone());
            if let Some(change) = change {
                switch = switch.on_change(move |on, window, cx| change(file, on, window, cx));
            }
            el(&STYLES, "row")
                .tag("li")
                .on(div()
                    .id((id.clone(), format!("{}-row", file.as_str())))
                    .role(Role::ListItem))
                .observed()
                .child(
                    el(&STYLES, "words")
                        .child(el(&STYLES, "title").tag("span").text(name))
                        .child(el(&STYLES, "allows").tag("span").text(what)),
                )
                .child(
                    el(&STYLES, if allowed { "state stateOn" } else { "state" })
                        .tag("span")
                        .text(if allowed { on.of(file) } else { off.of(file) }),
                )
                .element(switch)
        });
        el(&STYLES, "files")
            .on(div().id(id.clone()))
            .refine(&self.style)
            .child(el(&STYLES, "line").tag("p").text(line))
            .child(
                el(&STYLES, "list")
                    .tag("ul")
                    .on(div().id((id.clone(), "list")).role(Role::List))
                    .observed()
                    .children(rows),
            )
            .when_some(self.props.error, |files, error| {
                files.element(FieldError::new((id.clone(), "error"), error))
            })
    }
}
