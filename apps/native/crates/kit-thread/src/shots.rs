//! `thread/Shots`: pictures the agent made: screenshots of what it built, before and after. Side by side at a readable
//! size, each from its smaller copy; each opens full size when the host has a lightbox, with the others a key away. A
//! long set shows its first few and the rest on request. With none, nothing shows.
//!
//! `aria-controls` on Show all isn't carried either.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    primitives::{Caret, Pressable},
};
use althar_kit_reads::{
    lightbox::ImageView,
    save_picture::SavePicture,
    shell::{ImageRef, ImageStatus, thread_shell},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/Shots/Shots.module.css");

/// A picture of the set, with what names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shot {
    pub id: SharedString,
    pub image: ImageRef,
}

/// How many show before the rest wait behind Show all.
pub const SHOWN: usize = 4;

/// Pictures the agent made.
#[derive(IntoElement)]
pub struct Shots {
    id: ElementId,
    items: Vec<Shot>,
    shown: usize,
}

impl Shots {
    pub fn new(id: impl Into<ElementId>, items: Vec<Shot>) -> Shots {
        Shots {
            id: id.into(),
            items,
            shown: SHOWN,
        }
    }

    /// How many show before the rest wait behind Show all. Four by default.
    pub fn shown(mut self, shown: usize) -> Shots {
        self.shown = shown;
        self
    }
}

impl RenderOnce for Shots {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// How many of `count` pictures show, where all of them are asked for or not.
pub fn visible(count: usize, shown: usize, all: bool) -> usize {
    match count > shown && !all {
        true => shown,
        false => count,
    }
}

impl IntoEl for Shots {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.shots;
        let id = self.id.clone();
        if self.items.is_empty() {
            // Nothing is drawn.
            return El::new().style("display", "none");
        }
        let all = window.use_keyed_state((id.clone(), "shots"), cx, |_, _| false);
        let all_shown = *all.read(cx);
        let shell = thread_shell();
        let count = self.items.len();
        let long = count > self.shown;
        let show = visible(count, self.shown, all_shown);
        let set: Vec<ImageRef> = self.items.iter().map(|shot| shot.image.clone()).collect();
        let mut list = el(&STYLES, if count == 1 { "shots one" } else { "shots" })
            .tag("ul")
            .on(div()
                .id((id.clone(), "list"))
                .role(Role::List)
                .aria_label(t.label))
            .observed();
        for shot in self.items.into_iter().take(show) {
            let name: SharedString = shot
                .image
                .label
                .clone()
                .unwrap_or_else(|| shot.image.name.clone());
            let of: ElementId = (id.clone(), shot.id.clone()).into();
            let inner = |outer: El| {
                let mut caption = el(&STYLES, "caption")
                    .tag("span")
                    .child(el(&STYLES, "title").tag("span").text(name.clone()));
                if let Some(meta) = shot.image.meta.clone().filter(|meta| !meta.is_empty()) {
                    caption = caption.child(el(&STYLES, "meta").tag("span").text(meta));
                }
                outer
                    .child(
                        el(&STYLES, "image").tag("span").child(
                            ImageView::new(shot.image.clone())
                                .of(of.clone())
                                .thumb(true)
                                .el(),
                        ),
                    )
                    .child(caption)
            };
            let opens = shell
                .open_image
                .clone()
                .filter(|_| shot.image.status != Some(ImageStatus::Failed));
            let item: ElementId = (id.clone(), shot.id.clone()).into();
            let card = match opens {
                Some(open) => {
                    let label: SharedString = t.view(&name).into();
                    let forced = forced::take(Kind::new("button").attr("aria-label", &label));
                    let mut pressable = Pressable::new(item.clone(), label, forced);
                    let (image, set) = (shot.image.clone(), set.clone());
                    pressable.on_click = Some(Rc::new(move |_, window, cx| {
                        open(image.clone(), Some(set.clone()), window, cx)
                    }));
                    let (root, pointer) = pressable.build(window, cx);
                    inner(
                        el(&STYLES, "shot")
                            .tag("button")
                            .id(item)
                            .pointer(pointer)
                            .on(root)
                            .observed(),
                    )
                }
                None => inner(
                    el(&STYLES, "shot still")
                        .tag("figure")
                        .on(div().id(item).role(Role::Figure))
                        .observed(),
                ),
            };
            let save = SavePicture::new(
                (id.clone(), SharedString::from(format!("save-{}", shot.id))),
                shot.image.clone(),
            )
            .into_el(window, cx);
            let item = El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), SharedString::from(format!("li-{}", shot.id))))
                    .role(Role::ListItem))
                .observed()
                .child(card);
            list = list.child(match save {
                Some(save) => item.child(save),
                None => item,
            });
        }
        let mut wrap = el(&STYLES, "wrap").child(list);
        if long {
            let more: ElementId = (id.clone(), "more").into();
            let label: SharedString = if all_shown {
                t.show_fewer.into()
            } else {
                t.show_all(count as f64).into()
            };
            wrap = wrap.element(lazy(move |window, cx| {
                let forced = forced::take(Kind::new("button"));
                let mut pressable = Pressable::new(more.clone(), label.clone(), forced);
                pressable.expanded = Some(all_shown);
                pressable.on_click = Some(Rc::new(move |_, window, cx| {
                    all.update(cx, |all, _| *all = !*all);
                    window.refresh();
                }));
                let (root, pointer) = pressable.build(window, cx);
                el(&STYLES, "more")
                    .tag("button")
                    .id(more)
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .text(label)
                    .element(Caret::new().open(all_shown))
            }));
        }
        wrap
    }
}

#[cfg(test)]
mod tests {
    use super::{SHOWN, visible};

    #[test]
    fn a_long_set_shows_its_first_four_and_the_rest_on_request() {
        assert_eq!(visible(9, SHOWN, false), 4);
        assert_eq!(visible(9, SHOWN, true), 9);
    }

    #[test]
    fn a_short_set_shows_whole() {
        assert_eq!(visible(4, SHOWN, false), 4);
        assert_eq!(visible(2, SHOWN, false), 2);
        assert_eq!(visible(0, SHOWN, false), 0);
    }
}
