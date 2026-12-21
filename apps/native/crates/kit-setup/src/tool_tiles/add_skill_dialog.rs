//! `setup/AddSkillDialog`: Add from GitHub, the one way Althar adds a skill: find the repository's skill folders
//! (`SkillInstall`), read the one chosen as it would be added (`SkillReview`), then add it, or step back to the
//! folders. Both steps are the kit's own; this is only the dialog they sit in.

use std::rc::Rc;

use althar_kit::primitives::{Dialog, Problem};
use althar_words::words;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
};

use crate::skills::{SkillInstall, SkillReview, SkillReviewModel, SkillsFound};

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Given = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Install = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Finding a skill on GitHub, reading it, and adding it, in a dialog.
#[derive(IntoElement)]
pub struct AddSkillDialog {
    id: ElementId,
    found: Option<SkillsFound>,
    busy: bool,
    error: Option<SharedString>,
    card: Option<SkillReviewModel>,
    on_find: Option<Given>,
    on_review: Option<Given>,
    on_install: Option<Install>,
    on_back: Option<Then>,
    on_close: Then,
}

impl AddSkillDialog {
    /// `on_close`: Escape, a press outside, or the dialog's own way out.
    pub fn new(
        id: impl Into<ElementId>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AddSkillDialog {
        AddSkillDialog {
            id: id.into(),
            found: None,
            busy: false,
            error: None,
            card: None,
            on_find: None,
            on_review: None,
            on_install: None,
            on_back: None,
            on_close: Rc::new(on_close),
        }
    }

    /// The skill folders found in the repository looked in.
    pub fn found(mut self, found: Option<SkillsFound>) -> AddSkillDialog {
        self.found = found;
        self
    }

    pub fn busy(mut self, busy: bool) -> AddSkillDialog {
        self.busy = busy;
        self
    }

    /// What went wrong finding, reading or adding it, in words.
    pub fn error(mut self, error: Option<SharedString>) -> AddSkillDialog {
        self.error = error;
        self
    }

    /// The folder being read, once one is chosen: the dialog shows its review.
    pub fn card(mut self, card: Option<SkillReviewModel>) -> AddSkillDialog {
        self.card = card;
        self
    }

    pub fn on_find(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AddSkillDialog {
        self.on_find = Some(Rc::new(on));
        self
    }

    pub fn on_review(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> AddSkillDialog {
        self.on_review = Some(Rc::new(on));
        self
    }

    pub fn on_install(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> AddSkillDialog {
        self.on_install = Some(Rc::new(on));
        self
    }

    /// From the review back to the folders found.
    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddSkillDialog {
        self.on_back = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for AddSkillDialog {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let close = self.on_close;
        let mut dialog = Dialog::new(
            (id.clone(), "dialog"),
            words().kit.setup.add_skill_dialog.title,
            move |window, cx| close(window, cx),
        )
        .width(640.)
        .tall(true)
        .holding(self.busy);
        match self.card {
            None => {
                let mut install = SkillInstall::new((id.clone(), "install"))
                    .found(self.found)
                    .busy(self.busy)
                    .error(self.error);
                if let Some(on) = self.on_find {
                    install = install.on_find(move |source, window, cx| on(source, window, cx));
                }
                if let Some(on) = self.on_review {
                    install = install.on_review(move |path, window, cx| on(path, window, cx));
                }
                dialog.child(install)
            }
            Some(card) => {
                if let Some(on_back) = self.on_back.clone() {
                    dialog = dialog.on_back(move |window, cx| on_back(window, cx));
                }
                if let Some(error) = self.error {
                    dialog = dialog.child(Problem::new((id.clone(), "error"), error));
                }
                let mut review = SkillReview::new((id.clone(), "review"), card).busy(self.busy);
                if let Some(on) = self.on_install {
                    review = review.on_install(move |replace, window, cx| on(replace, window, cx));
                }
                if let Some(on) = self.on_back {
                    review = review.on_cancel(move |window, cx| on(window, cx));
                }
                dialog.child(review)
            }
        }
    }
}
