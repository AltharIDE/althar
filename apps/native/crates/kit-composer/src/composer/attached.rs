//! What is attached to what is being written: an image drawn small, and anything else as a chip.

use althar_kit::{
    css::{El, el},
    foundations::{Icon, IconName},
    motion::list_motion::{Enter, Options as MotionOptions, list_motion},
    observe::{Observe as _, ObservePart as _},
    primitives::{IconButton, IconButtonSize, Spinner, SpinnerSize},
};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::comments::CommentChip;

use super::{ComposerHandlers, STYLES, text};

/// An image to send with what is written.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ComposerImage {
    pub id: SharedString,
    pub name: SharedString,
    pub src: Option<SharedString>,
    pub reading: bool,
}

/// A file or folder to send with what is written.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ComposerFile {
    pub id: SharedString,
    pub name: SharedString,
    pub meta: Option<SharedString>,
    pub folder: bool,
    pub reading: bool,
}

/// A picture as the composer draws it: an address the app serves, or a story's.
pub(super) fn drawn(src: &str) -> Option<gpui_kit::Img> {
    althar_kit::foundations::picture::addressed(src).or_else(|| svg_data(src).map(gpui_kit::img))
}

/// An image a `data:` URL holds in SVG, as the stories give one: its bytes, drawn as GPUI draws an SVG. Another kind of
/// source (a file, a remote URL) is the consumer's to read and give as one of these until the app hands images over.
fn svg_data(src: &str) -> Option<std::sync::Arc<gpui_kit::Image>> {
    let rest = src.strip_prefix("data:image/svg+xml")?;
    let (head, body) = rest.split_once(',')?;
    let bytes = if head.ends_with(";base64") {
        return None;
    } else {
        percent_decoded(body)
    };
    Some(std::sync::Arc::new(gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Svg,
        bytes,
    )))
}

/// `%XX` escapes undone, as a URL's text is read.
fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[at],
            bytes.get(at + 1).copied().and_then(hex),
            bytes.get(at + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// An image attached, as it shows: itself, or a mark in its place where its source isn't one drawn here. `named`, a
/// screen reader reads it; the copy of one that goes is only seen.
fn picture(image: &ComposerImage, item: &ElementId, named: bool) -> El {
    let host = |own: &'static str| {
        div().id((item.clone(), own)).when(named, |host| {
            host.role(Role::Image).aria_label(image.name.clone())
        })
    };
    let shown = match image.src.as_deref().and_then(drawn) {
        Some(picture) => el(&STYLES, "imageThumb")
            .tag("img")
            .attr("src", image.src.clone().unwrap_or_default())
            .attr("alt", image.name.clone())
            .on(host("thumb"))
            .element(
                // Out of flow, so its own size takes no part in the box's: the box is `.imageThumb`'s.
                picture
                    .absolute()
                    .size_full()
                    .object_fit(gpui_kit::ObjectFit::Cover),
            ),
        None => el(&STYLES, "imagePlaceholder")
            .tag("span")
            .on(host("placeholder"))
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Image).size(14.)),
            ),
    };
    if named { shown.observed() } else { shown }
}

/// An image taken off, as it stood, for the list to fade.
fn image_still(
    image: ComposerImage,
    id: ElementId,
    remove: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    move |_, _| {
        let still: ElementId = (id.clone(), "still").into();
        el(&STYLES, "image")
            .tag("li")
            .id(still.clone())
            .on(div().id(still.clone()))
            .finish(|host| host.part("image").into_any_element())
            .child(picture(&image, &still, false))
            .when_some(remove.clone(), |li, label| {
                li.child(
                    el(&STYLES, "imageRemove").element(
                        IconButton::new((still.clone(), "remove"), IconName::Close, label)
                            .size(IconButtonSize::Small),
                    ),
                )
            })
            .into_any_element()
    }
}

/// A file's chip as it stood, to fade where it was once it is taken off: nothing in it answers.
fn file_still(
    file: ComposerFile,
    id: ElementId,
    remove: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    move |_, _| {
        el(&STYLES, "file")
            .tag("li")
            .id((id.clone(), "still"))
            .on(div().id((id.clone(), "still")))
            // As it goes it is the part the web's motion names by its class.
            .finish(|host| host.part("file").into_any_element())
            .child(
                el(&STYLES, "fileIcon").tag("span").child(
                    El::new().tag("svg").styling(
                        Icon::new(if file.folder {
                            IconName::Folder
                        } else {
                            IconName::File
                        })
                        .size(13.),
                    ),
                ),
            )
            .child(
                el(&STYLES, "fileMain")
                    .tag("span")
                    .child(el(&STYLES, "fileName").tag("span").text(file.name.clone()))
                    .when_some(file.meta.clone(), |main, meta| {
                        main.child(el(&STYLES, "fileMeta").tag("span").text(meta))
                    }),
            )
            .when_some(remove.clone(), |li, label| {
                li.child(
                    el(&STYLES, "fileRemove").element(
                        IconButton::new((id.clone(), "still-remove"), IconName::Close, label)
                            .size(IconButtonSize::Small),
                    ),
                )
            })
            .into_any_element()
    }
}

/// What is attached, in the order it is drawn in.
pub(super) struct Attached<'a> {
    pub comments: Vec<CommentChip>,
    pub images: &'a [ComposerImage],
    pub files: &'a [ComposerFile],
}

/// What is attached, in a row over the field: grown in as it comes, and faded once taken off, the rest sliding to
/// where that leaves them. One taken off gives `form_focus` the focus its button had. `over_them` tells what stands
/// over them apart, which moves them too as it changes.
pub(super) fn attachments(
    id: &ElementId,
    attached: Attached,
    on: &ComposerHandlers,
    form_focus: Option<&FocusHandle>,
    over_them: u64,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let t = text();
    let count = attached.comments.len() + attached.images.len() + attached.files.len();
    let lists = list_motion(
        (id.clone(), "attached-motion"),
        vec![(
            SharedString::from("attached"),
            (attached.comments.iter())
                .map(CommentChip::key)
                .chain(attached.images.iter().map(|image| image.id.clone()))
                .chain(attached.files.iter().map(|file| file.id.clone()))
                .collect(),
        )],
        MotionOptions {
            enter: Enter::Grow,
            revision: over_them,
            ..MotionOptions::default()
        },
        window,
        cx,
    );
    (count > 0).then(|| {
        let list = el(&STYLES, "images")
            .tag("ul")
            .on(div()
                .id((id.clone(), "attached"))
                .role(Role::List)
                .aria_label(SharedString::from(t.attachments(count as f64))))
            .finish({
                let lists = lists.clone();
                move |host| lists.root(host.observe()).into_any_element()
            })
            .children(attached.comments.into_iter().map(|comment| {
                let (lists, key, still) = (lists.clone(), comment.key(), comment.still());
                let form_focus = form_focus.cloned();
                // Its button's focus goes to the composer, as the other attachments' does.
                let comment = comment.then_removed(move |window, cx| {
                    if let Some(form) = &form_focus {
                        form.focus(window, cx);
                    }
                });
                El::new()
                    .tag("li")
                    .on(div()
                        .id((id.clone(), format!("comment-{key}")))
                        .role(Role::ListItem))
                    .finish(move |host| {
                        lists
                            .item(key, div().child(host.observe()))
                            .copy(still)
                            .into_any_element()
                    })
                    .element(comment)
            }));
        let list = list.children(attached.images.iter().map(|image| {
            let item: ElementId = (id.clone(), format!("image-{}", image.id)).into();
            let shown = if image.reading {
                El::new().element(
                    Spinner::new((item.clone(), "reading"))
                        .size(SpinnerSize::Small)
                        .label(t.reading_image(&image.name)),
                )
            } else {
                picture(image, &item, true)
            };
            el(&STYLES, "image")
                .tag("li")
                .on(div().id(item.clone()).role(Role::ListItem))
                .finish({
                    let (lists, key) = (lists.clone(), image.id.clone());
                    let still = image_still(
                        image.clone(),
                        item.clone(),
                        on.on_remove_image
                            .is_some()
                            .then(|| t.remove_image(&image.name).into()),
                    );
                    // Moved as a whole, which its own box is not a part of.
                    move |host| {
                        lists
                            .item(key, div().child(host.observe()))
                            .copy(still)
                            .into_any_element()
                    }
                })
                .child(shown)
                .when_some(on.on_remove_image.clone(), |li, remove| {
                    let image_id = image.id.clone();
                    li.element(
                        IconButton::new(
                            (item.clone(), "remove"),
                            IconName::Close,
                            t.remove_image(&image.name),
                        )
                        .dressed(|button| button.class(&STYLES, "imageRemove"))
                        .size(IconButtonSize::Small)
                        .on_click({
                            let form_focus = form_focus.cloned();
                            move |_, window, cx| {
                                remove(image_id.clone(), window, cx);
                                if let Some(form) = &form_focus {
                                    form.focus(window, cx);
                                }
                            }
                        }),
                    )
                })
        }));
        list.children(attached.files.iter().map(|file| {
            let item: ElementId = (id.clone(), format!("file-{}", file.id)).into();
            el(&STYLES, "file")
                .tag("li")
                .on(div().id(item.clone()).role(Role::ListItem))
                .finish({
                    let (lists, key) = (lists.clone(), file.id.clone());
                    let still = file_still(
                        file.clone(),
                        item.clone(),
                        on.on_remove_file
                            .is_some()
                            .then(|| t.remove_image(&file.name).into()),
                    );
                    move |host| {
                        lists
                            .item(key, div().child(host.observe()))
                            .copy(still)
                            .into_any_element()
                    }
                })
                .child(el(&STYLES, "fileIcon").tag("span").map(|icon| {
                    if file.reading {
                        icon.element(
                            Spinner::new((item.clone(), "reading"))
                                .size(SpinnerSize::Small)
                                .label(t.reading_image(&file.name)),
                        )
                    } else {
                        icon.child(
                            El::new().tag("svg").styling(
                                Icon::new(if file.folder {
                                    IconName::Folder
                                } else {
                                    IconName::File
                                })
                                .size(13.),
                            ),
                        )
                    }
                }))
                .child(
                    el(&STYLES, "fileMain")
                        .tag("span")
                        .child(el(&STYLES, "fileName").tag("span").text(file.name.clone()))
                        .when_some(file.meta.clone(), |main, meta| {
                            main.child(el(&STYLES, "fileMeta").tag("span").text(meta))
                        }),
                )
                .when_some(on.on_remove_file.clone(), |li, remove| {
                    let file_id = file.id.clone();
                    li.child(
                        el(&STYLES, "fileRemove").element(
                            IconButton::new(
                                (item.clone(), "remove"),
                                IconName::Close,
                                t.remove_image(&file.name),
                            )
                            .size(IconButtonSize::Small)
                            .on_click({
                                let form_focus = form_focus.cloned();
                                move |_, window, cx| {
                                    remove(file_id.clone(), window, cx);
                                    if let Some(form) = &form_focus {
                                        form.focus(window, cx);
                                    }
                                }
                            }),
                        ),
                    )
                })
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_url_is_read_back_to_its_bytes() {
        assert_eq!(percent_decoded("%3Csvg%20x%3D%221%22%3E"), b"<svg x=\"1\">");
        assert_eq!(percent_decoded("100%"), b"100%");
        assert!(svg_data("data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E").is_some());
        assert!(svg_data("data:image/png;base64,AAAA").is_none());
    }
}
