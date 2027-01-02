//! `board/BoardCard/Chips`' `FileChips`: the files a task handed back, a row each, as a board card holds them under
//! its title. Words and marks only: they sit inside the card's one button, and nothing in them is pressed.

use gpui_kit::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, Refineable,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::{edge, own_ids},
    fonts::Family,
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{Delta, Path},
    text::Typed as _,
    theme::colour,
};

/// A file a task handed back: where it is, and the lines it added where that is known.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HandedFile {
    pub path: SharedString,
    #[serde(default)]
    pub add: Option<u32>,
}

/// The files a task handed back, a row each: the file's name kept whole, its folder giving way first where the row is
/// narrow.
#[derive(IntoElement)]
pub struct FileChips {
    id: ElementId,
    files: Vec<HandedFile>,
    style: StyleRefinement,
}

impl FileChips {
    pub fn new(id: impl Into<ElementId>, files: Vec<HandedFile>) -> FileChips {
        FileChips {
            id: id.into(),
            files,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for FileChips {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FileChips {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let mut list = div()
            .id(self.id.clone())
            .role(Role::List)
            .flex()
            .flex_col()
            .gap(px(4.));
        list.style().refine(&self.style);
        let ids = own_ids(&self.id, "file", self.files.iter().map(|file| &file.path));
        let chips = self.files.into_iter().zip(ids).map(|(file, id)| {
            div()
                .id(id.clone())
                .role(Role::ListItem)
                .flex()
                .items_center()
                .gap(px(7.))
                .min_w(px(0.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .bg(colour(theme.well))
                .shadow(vec![edge(1., colour(theme.line))])
                .text_size(px(12.))
                .text_color(colour(theme.t_1))
                .child(div().flex_none().child(Icon::new(IconName::File).size(12.)))
                .child(
                    // `font: 500 11.5px/1.3 var(--mono)`: the folder gives way first, the name only once the folder is
                    // gone.
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .family(Family::Mono)
                        .text_size(px(11.5))
                        .line_height(relative(1.3))
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            Path::new((id.clone(), "path"), file.path)
                                .dir_color(colour(theme.t_3))
                                .name_color(colour(theme.t_1)),
                        ),
                )
                .when_some(file.add, |chip, add| {
                    chip.child(div().flex_none().ml_auto().child(Delta::new().added(add)))
                })
                .observe()
        });
        list.children(chips.collect::<Vec<_>>()).observe()
    }
}
