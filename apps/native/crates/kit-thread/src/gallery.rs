//! `thread/Gallery`: the screenshots a lead means the person to see, with its result: every one of them, two across,
//! large, wider than the words, each with its whole caption under it, in the groups their names make. One alone is
//! wider still. Views it showed before and took again aren't shown twice: a line counts them, and opens them on a
//! click.
//!
//! Each picture is the Lightbox's `ImageView` and opens through the thread's shell (`openImage`); the shell's
//! `savePicture` puts a Download over each, which no story's host gives yet, so none is drawn.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    primitives::{LinkButton, Pressable},
};
use althar_kit_reads::{
    lightbox::{Fit, ImageView},
    save_picture::SavePicture,
    shell::{ImageRef, ImageStatus, thread_shell},
};
use althar_words::{types::GalleryText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/Gallery/Gallery.module.css");

/// A picture the lead means the person to see, with what it shows.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GalleryShot {
    pub id: SharedString,
    pub caption: SharedString,
    /// Provenance or a request for a new capture, separate from the caption and view identity.
    pub note: Option<SharedString>,
    #[serde(flatten)]
    pub image: ImageRef,
}

/// What a story's JSON gives a gallery.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GalleryProps {
    /// The pictures, in order; each opens full size with the others a key away.
    pub shots: Vec<GalleryShot>,
    /// Pictures of views shown earlier in the thread, taken again: named in a line under the set.
    pub retaken: Vec<GalleryShot>,
}

/// A caption's name, as `A1 · rest` or `T1 rest`: its letter, its number and what follows.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Named<'a> {
    letter: char,
    n: &'a str,
    rest: &'a str,
}

/// `/^([A-Z])(\d*)\s*[·:]\s*(\S.*)$|^([A-Z])(\d+)\s+(\S.*)$/s`.
fn named(caption: &str) -> Option<Named<'_>> {
    let mut chars = caption.chars();
    let letter = chars.next().filter(char::is_ascii_uppercase)?;
    let after = &caption[1..];
    let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (n, tail) = after.split_at(digits);
    let spaced = tail.trim_start();
    // `\s*[·:]\s*(\S.*)`
    if let Some(sep) = spaced.chars().next().filter(|c| *c == '·' || *c == ':') {
        let rest = spaced[sep.len_utf8()..].trim_start();
        if !rest.is_empty() {
            return Some(Named { letter, n, rest });
        }
    }
    // `(\d+)\s+(\S.*)`
    if !n.is_empty() && spaced.len() < tail.len() && !spaced.is_empty() {
        return Some(Named {
            letter,
            n,
            rest: spaced,
        });
    }
    None
}

/// A picture's name, from its caption, where it has one: A1, Z.
pub fn shot_name(caption: &str) -> Option<String> {
    named(caption).map(|found| format!("{}{}", found.letter, found.n))
}

/// A group of pictures: their letter (none for pictures with no names), what the first says it is, and each picture
/// with the caption it shows.
#[derive(Clone, Debug, PartialEq)]
struct Group {
    key: Option<char>,
    title: Option<String>,
    shots: Vec<(usize, String)>,
}

/// The groups the pictures' names make (A1, A2, A3 together, then B1…). A group whose first picture is its 1 and says
/// what it is before a colon (`A1 · One quiet line: …`) goes under that, `A · One quiet line`.
fn groups_of(shots: &[GalleryShot]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (i, shot) in shots.iter().enumerate() {
        let found = named(&shot.caption);
        let key = found.as_ref().map(|found| found.letter);
        // pictures of one name keep together, and so do pictures with none
        if let Some(last) = groups.last_mut().filter(|last| last.key == key) {
            last.shots.push((i, shot.caption.to_string()));
            continue;
        }
        let colon = found.as_ref().and_then(|found| found.rest.find(':'));
        let title = match (&found, colon) {
            (Some(found), Some(colon))
                if found.n == "1" && colon > 0 && found.rest[..colon].chars().count() < 50 =>
            {
                Some(found.rest[..colon].trim().to_owned())
            }
            _ => None,
        };
        let caption = match (&found, &title, colon) {
            (Some(found), Some(_), Some(colon)) => {
                format!("{}1 · {}", found.letter, found.rest[colon + 1..].trim())
            }
            _ => shot.caption.to_string(),
        };
        groups.push(Group {
            key,
            title,
            shots: vec![(i, caption)],
        });
    }
    groups
}

/// A picture far taller than wide, a whole page: it shows its top, and opens whole.
fn tall(image: &ImageRef) -> bool {
    matches!((image.width, image.height), (Some(w), Some(h)) if h / w > 0.9)
}

/// The screenshots a lead means the person to see.
#[derive(IntoElement)]
pub struct Gallery {
    id: ElementId,
    props: GalleryProps,
    text: GalleryText,
}

impl Gallery {
    pub fn new(id: impl Into<ElementId>, props: GalleryProps) -> Gallery {
        Gallery {
            id: id.into(),
            props,
            text: words().kit.thread.gallery,
        }
    }
}

impl RenderOnce for Gallery {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// The gallery as an element of the thread's flow.
impl IntoEl for Gallery {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let Gallery { id, props, text: t } = self;
        let child = |what: String| ElementId::NamedChild(Arc::new(id.clone()), what.into());
        let shell = thread_shell();
        let GalleryProps { shots, retaken } = props;
        if shots.is_empty() && retaken.is_empty() {
            return El::new().tag("span").style("display", "none");
        }
        let one = shots.len() == 1;
        let images: Rc<Vec<ImageRef>> = Rc::new(shots.iter().map(|s| s.image.clone()).collect());
        let mut gallery = el(&STYLES, "gallery");
        if !shots.is_empty() {
            let mut wide = el(&STYLES, if one { "wideOne" } else { "wide" });
            for group in groups_of(&shots) {
                let mut section = el(&STYLES, "group").tag("section");
                if let Some(title) = &group.title {
                    let key = group.key.map(String::from).unwrap_or_default();
                    let heading = format!("{key} · {title}");
                    let host = format!("group-{}", shots[group.shots[0].0].id);
                    section = section
                        .id(child(host.clone()))
                        .on(div()
                            .id(child(host))
                            .role(Role::Region)
                            .aria_label(title.clone()))
                        .observed()
                        .child(
                            el(&STYLES, "groupTitle")
                                .tag("h4")
                                .on(div()
                                    .id(child(format!("title-{key}")))
                                    .role(Role::Heading)
                                    .aria_level(4)
                                    .aria_label(heading.clone()))
                                .observed()
                                .text(heading),
                        );
                }
                let mut grid = el(&STYLES, if one { "shotsOne" } else { "shots" });
                for (at, caption) in group.shots {
                    let shot = &shots[at];
                    let mut figure = el(&STYLES, "shot").tag("figure");
                    let picture = picture(child(format!("view-{}", shot.id)), &shot.image);
                    let failed = shot.image.status == Some(ImageStatus::Failed);
                    figure = match (&shell.open_image, failed) {
                        (Some(open), false) => {
                            let (open, image, images) =
                                (open.clone(), shot.image.clone(), images.clone());
                            let press = child(format!("view-{}", shot.id));
                            let (host, pointer) = Pressable {
                                on_click: Some(Rc::new(move |_, window, cx| {
                                    open(image.clone(), Some((*images).clone()), window, cx)
                                })),
                                ..Pressable::new(
                                    press.clone(),
                                    t.view(&shot.caption).into(),
                                    althar_kit::forced::take(althar_kit::forced::Kind::new(
                                        "button",
                                    )),
                                )
                            }
                            .build(window, cx);
                            figure.child(
                                el(&STYLES, "image")
                                    .tag("button")
                                    .id(press)
                                    .pointer(pointer)
                                    .on(host)
                                    .observed()
                                    .child(picture),
                            )
                        }
                        _ => figure.child(el(&STYLES, "image").tag("span").child(picture)),
                    };
                    let save =
                        SavePicture::new(child(format!("save-{}", shot.id)), shot.image.clone());
                    if let Some(save) = save.into_el(window, cx) {
                        figure = figure.child(save);
                    }
                    let mut said = el(&STYLES, "caption").tag("figcaption").text(caption);
                    if let Some(note) = &shot.note {
                        said = said.child(el(&STYLES, "note").tag("span").text(note.clone()));
                    }
                    grid = grid.child(figure.child(said));
                }
                wide = wide.child(section.child(grid));
            }
            gallery = gallery.child(wide);
        }
        if !retaken.is_empty() {
            let n = retaken.len() as f64;
            let said = match shots.is_empty() {
                true => t.retook(n),
                false => t.also_retook(n),
            };
            let openable = retaken
                .iter()
                .find(|shot| shot.image.status != Some(ImageStatus::Failed));
            let line = el(&STYLES, "retaken").tag("p");
            gallery = gallery.child(match (openable, &shell.open_image) {
                (Some(openable), Some(open)) => {
                    let (open, image) = (open.clone(), openable.image.clone());
                    let set: Vec<ImageRef> = retaken.iter().map(|s| s.image.clone()).collect();
                    let button = LinkButton::new(child("retake".into()), said)
                        .class(&STYLES, "retake")
                        .on_click(move |_, window, cx| {
                            open(image.clone(), Some(set.clone()), window, cx)
                        });
                    line.inline(button)
                }
                _ => line.text(said),
            });
        }
        gallery
    }
}

/// A picture in its frame: its shape before it loads, or a page's top.
fn picture(id: ElementId, image: &ImageRef) -> El {
    let whole = tall(image);
    let mut frame = el(&STYLES, "frame").tag("span");
    if whole {
        frame = frame.class(&STYLES, "tall");
    } else if let (Some(w), Some(h)) = (image.width, image.height) {
        frame = frame.style("aspect-ratio", format!("{w} / {h}"));
    }
    frame.child(
        ImageView::new(image.clone())
            .of(id)
            .thumb(true)
            .fit(if whole { Fit::Cover } else { Fit::Contain })
            .el(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(id: &str, caption: &str) -> GalleryShot {
        GalleryShot {
            id: id.to_owned().into(),
            caption: caption.to_owned().into(),
            ..GalleryShot::default()
        }
    }

    #[test]
    fn a_caption_names_its_picture() {
        assert_eq!(
            shot_name("A1 · One quiet line: lands").as_deref(),
            Some("A1")
        );
        assert_eq!(shot_name("T1 Today: the list").as_deref(), Some("T1"));
        assert_eq!(shot_name("Z · The comparison page").as_deref(), Some("Z"));
        assert_eq!(shot_name("Before: the refund button"), None);
        assert_eq!(shot_name("After, on a narrow window"), None);
    }

    #[test]
    fn named_pictures_group_under_what_the_first_says() {
        let groups = groups_of(&[
            shot("a1", "A1 · One quiet line: the reason lands"),
            shot("a2", "A2 · With two refunds refused"),
            shot("b1", "B1 · Inline: the reason in the row"),
            shot("p", "Before: plain"),
            shot("q", "After: plain"),
        ]);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].title.as_deref(), Some("One quiet line"));
        assert_eq!(groups[0].shots[0].1, "A1 · the reason lands");
        assert_eq!(groups[0].shots[1].1, "A2 · With two refunds refused");
        assert_eq!(groups[1].title.as_deref(), Some("Inline"));
        assert_eq!(groups[2].key, None);
        assert_eq!(groups[2].shots.len(), 2);
    }

    #[test]
    fn a_page_far_taller_than_wide_is_tall() {
        let page = ImageRef {
            width: Some(1440.),
            height: Some(4200.),
            ..ImageRef::default()
        };
        assert!(tall(&page));
        assert!(!tall(&ImageRef::default()));
    }
}
