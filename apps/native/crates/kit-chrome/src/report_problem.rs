//! `chrome/ReportProblem`: report a problem: what happened, in the person's own words, the one thing it needs. What
//! goes with it is theirs to see and to leave out: a picture of the window as it was, with its preview; the logs, with
//! every item that goes listed under See what's sent; and an email, if they'd like a reply. Sent, or saved for their
//! mail app, it says so in the same dialog. The consumer takes the screenshot, gathers what goes, and sends it.
//!
//! Drawn from `ReportProblem.module.css`, compiled, in the kit's Dialog. The screenshot is an SVG document (a data
//! address of `image/svg+xml`), laid in its frame as `object-fit: cover; object-position: top left` lays it; a raster
//! picture is not drawn, as the kit has no decoder for one yet.

use std::{cell::Cell, rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    foundations::{keys, picture::Picture},
    primitives::{
        Button, ButtonVariant, Dialog, Disclosure, DisclosureTrigger, Field, FieldError, Fold,
        KeyValues, LinkButton, OpenWith, Opening, Problem, Skeleton, Switch, Width,
    },
};
use althar_words::words;
use base64::Engine as _;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, Image, ImageFormat, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window, div, img, prelude::FluentBuilder as _, relative,
};
use serde::Deserialize;

use crate::sheet::Then;

static STYLES: Module = Module::new("chrome/ReportProblem/ReportProblem.module.css");

/// `width={520}`.
const WIDTH: f32 = 520.;
/// `.shot { aspect-ratio: 16 / 10 }`.
const SHOT_RATIO: f32 = 16. / 10.;

/// What switch an item goes with: it goes only while that switch is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReportWith {
    Screenshot,
    Logs,
}

/// One thing that goes with the report, for See what's sent.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReportItem {
    pub id: SharedString,
    pub label: SharedString,
    pub value: SharedString,
    #[serde(default)]
    pub with: Option<ReportWith>,
}

/// What the person wrote and chose, as it goes out.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct ReportDraft {
    pub text: String,
    pub screenshot: bool,
    pub logs: bool,
    pub email: String,
}

/// Sent, or saved: said in place of the form, with Close.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReportDone {
    pub title: SharedString,
    pub line: SharedString,
}

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportProblemProps {
    /// The window as it was before the dialog opened, as a picture's address. Without one there is no screenshot.
    pub screenshot: Option<SharedString>,
    /// Everything that goes with it, for See what's sent; `None` while it is still being read.
    pub items: Option<Vec<ReportItem>>,
    /// The email the person gave last time.
    pub default_email: SharedString,
    /// A line under the title: what the report is about, or how it goes.
    pub description: Option<SharedString>,
    /// Sending it now.
    pub sending: bool,
    /// Why it didn't go.
    pub error: Option<SharedString>,
    pub done: Option<ReportDone>,
    /// See what's sent open from the start.
    pub default_showing: bool,
}

/// What a switch does to the form.
type Toggle = Rc<dyn Fn(bool, &Entity<Form>, &mut App)>;

type OnSend = Rc<dyn Fn(&ReportDraft, &mut Window, &mut App)>;

/// What the person has done in the form so far.
struct Form {
    what: String,
    shot: bool,
    logs: bool,
    email: String,
    empty: bool,
}

/// `ReportProblem::new("report", props).on_send(…).on_close(…)`.
#[derive(IntoElement)]
pub struct ReportProblem {
    id: ElementId,
    props: ReportProblemProps,
    on_send: Option<OnSend>,
    on_close: Option<Then>,
}

impl ReportProblem {
    pub fn new(id: impl Into<ElementId>, props: ReportProblemProps) -> ReportProblem {
        ReportProblem {
            id: id.into(),
            props,
            on_send: None,
            on_close: None,
        }
    }

    pub fn on_send(
        mut self,
        on: impl Fn(&ReportDraft, &mut Window, &mut App) + 'static,
    ) -> ReportProblem {
        self.on_send = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ReportProblem {
        self.on_close = Some(Rc::new(on));
        self
    }
}

/// The key that sends from the box: ⌘↵, Ctrl+Enter elsewhere (`modKey(keys.return)`).
pub fn send_kbd() -> String {
    keys::mod_key(keys::keys().r#return)
}

/// `%XX` decoded, as `decodeURIComponent` does.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |at: usize| {
            bytes
                .get(at..at + 2)
                .and_then(|pair| std::str::from_utf8(pair).ok())
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        };
        match (bytes[at], hex(at + 1)) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn attribute(root: &str, name: &str) -> Option<f32> {
    let key = format!(" {name}=\"");
    let from = root.find(&key)? + key.len();
    root[from..][..root[from..].find('"')?].parse().ok()
}

/// The SVG document a data address holds, cropped as `object-fit: cover` crops it to a frame 16:10, from its top left.
pub fn cover_document(address: &str) -> Option<String> {
    let body = address.strip_prefix("data:image/svg+xml")?;
    let svg = percent_decoded(&body[body.find(',')? + 1..]);
    let open = svg.find("<svg")?;
    let root_end = open + svg[open..].find('>')?;
    let root = &svg[open..root_end];
    let (width, height) = (attribute(root, "width")?, attribute(root, "height")?);
    let (view_width, view_height) = if width / height > SHOT_RATIO {
        (height * SHOT_RATIO, height)
    } else {
        (width, width / SHOT_RATIO)
    };
    let mut crop = String::new();
    let mut rest = root.to_string();
    for name in ["viewBox", "width", "height"] {
        let key = format!(" {name}=\"");
        if let Some(from) = rest.find(&key) {
            let to = from + key.len() + rest[from + key.len()..].find('"')? + 1;
            rest.replace_range(from..to, "");
        }
    }
    crop.push_str(&rest);
    crop.push_str(&format!(
        " width=\"{view_width}\" height=\"{view_height}\" viewBox=\"0 0 {view_width} {view_height}\""
    ));
    Some(format!("{crop}{}", &svg[root_end..]))
}

/// The PNG a data address holds, as the app takes a window's picture, and its width over its height.
fn png_of(address: &str) -> Option<(Arc<Image>, f32)> {
    let body = address.strip_prefix("data:image/png;base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(body)
        .ok()?;
    // Its first chunk, after the signature, says its size.
    let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (width, height) = (side(16)?, side(20)?);
    (bytes.starts_with(b"\x89PNG\r\n\x1a\n") && width > 0 && height > 0).then(|| {
        let ratio = width as f32 / height as f32;
        (Arc::new(Image::from_bytes(ImageFormat::Png, bytes)), ratio)
    })
}

/// How wide and high a picture of `ratio` is laid in the frame, in the frame's own sides, so that it covers it.
fn covers(ratio: f32) -> (f32, f32) {
    let wider = ratio / SHOT_RATIO;
    (wider.max(1.), (1. / wider).max(1.))
}

impl RenderOnce for ReportProblem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.report_problem;
        let id = self.id.clone();
        let props = self.props;
        let close = {
            let on = self.on_close.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(window, cx);
                }
            }
        };

        if let Some(done) = props.done {
            // The same dialog, in place: a form at the same height, so it says so where the person was looking.
            let mut dialog = Dialog::new((id.clone(), "done"), done.title, close.clone())
                .description(done.line)
                .width(WIDTH)
                .tall(true)
                .on_submit(close.clone())
                .actions([Button::new((id.clone(), "close"), t.close)
                    .submit(true)
                    .into_any_element()]);
            dialog = dialog.on_submit(close);
            return dialog.into_any_element();
        }

        let has_shot = props.screenshot.is_some();
        // Read once: a window's picture is long.
        let png = window.use_keyed_state((id.clone(), "png"), cx, |_, _| {
            props.screenshot.as_deref().and_then(png_of)
        });
        let png = png.read(cx).clone();
        let form = window.use_keyed_state((id.clone(), "form"), cx, {
            let email = props.default_email.to_string();
            move |_, _| Form {
                what: String::new(),
                shot: has_shot,
                logs: true,
                email,
                empty: false,
            }
        });
        let now = form.read(cx);
        let (shot, logs, empty) = (now.shot, now.logs, now.empty);
        let asked =
            window.use_keyed_state((id.clone(), "focus"), cx, |_, _| Rc::new(Cell::new(false)));
        let asked = asked.read(cx).clone();

        let send = {
            let (form, asked, on_send) = (form.clone(), asked.clone(), self.on_send.clone());
            let (sending, screenshot) = (props.sending, has_shot);
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if sending {
                    return;
                }
                let now = form.read(cx);
                if now.what.trim().is_empty() {
                    form.update(cx, |form, _| form.empty = true);
                    asked.set(true);
                    window.refresh();
                    return;
                }
                let draft = ReportDraft {
                    text: now.what.trim().to_string(),
                    screenshot: now.shot && screenshot,
                    logs: now.logs,
                    email: now.email.trim().to_string(),
                };
                if let Some(on) = &on_send {
                    on(&draft, window, cx);
                }
            })
        };

        let what = el(&STYLES, "what")
            .child(el(&STYLES, "label").tag("label").text(t.what))
            .element({
                let form = form.clone();
                let send = send.clone();
                let mut area = Field::area((id.clone(), "what"))
                    .rows(4)
                    .aria_label(t.what)
                    .placeholder(t.what_placeholder)
                    .invalid(empty)
                    .focus_when(asked)
                    .on_secondary_enter({
                        let send = send.clone();
                        move |window, cx| send(window, cx)
                    })
                    .on_change(move |text, window, cx| {
                        form.update(cx, |form, _| {
                            form.what = text.to_string();
                            form.empty = false;
                        });
                        window.refresh();
                    });
                if empty {
                    area = area.description(t.empty);
                }
                // `event.key === 'Enter' && (event.metaKey || event.ctrlKey)`, the form's own: either, on every
                // platform, where the field's secondary Enter is the platform's one.
                div()
                    .capture_key_down(move |event, window, cx| {
                        let keys = &event.keystroke;
                        if keys.key == "enter"
                            && (keys.modifiers.platform || keys.modifiers.control)
                        {
                            cx.stop_propagation();
                            send(window, cx);
                        }
                    })
                    .child(area)
            })
            .when(empty, |what| {
                what.element(FieldError::new((id.clone(), "empty"), t.empty))
            });

        let option = |name: &'static str,
                      label: &'static str,
                      note: Option<&'static str>,
                      on: bool,
                      aside: Option<El>,
                      inside: Option<AnyElement>,
                      toggle: Toggle| {
            let form = form.clone();
            let mut switch = Switch::new(
                (id.clone(), SharedString::from(format!("{name}-switch"))),
                on,
            )
            .label(label)
            .on_change(move |next, window, cx| {
                toggle(next, &form, cx);
                window.refresh();
            });
            if let Some(note) = note {
                switch = switch.described_by(note);
            }
            let words = el(&STYLES, "words")
                .child(el(&STYLES, "label").tag("span").text(label))
                .when_some(note, |words, note| {
                    words.child(el(&STYLES, "note").tag("span").text(note))
                })
                .when_some(inside, |words, inside| words.element(inside));
            let aside_class = aside.is_some();
            el(&STYLES, "option")
                .when(aside_class, |option| option.class(&STYLES, "withAside"))
                .element(switch)
                .child(words)
                .when_some(aside, |option, aside| option.child(aside))
        };

        let screenshot_option = props.screenshot.as_ref().map(|address| {
            let picture = shot
                .then(|| match &png {
                    Some((png, ratio)) => {
                        let (wide, high) = covers(*ratio);
                        // From its top left: what is over the frame's sides is cut.
                        let laid = img(png.clone())
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(relative(wide))
                            .h(relative(high))
                            .object_fit(ObjectFit::Fill);
                        Some(laid.into_any_element())
                    }
                    None => cover_document(address)
                        .map(|document| Picture::new(document).into_any_element()),
                })
                .flatten()
                .map(|picture| {
                    El::new()
                        .tag("img")
                        .style("position", "relative")
                        .on(div()
                            .id((id.clone(), "picture"))
                            .role(Role::Image)
                            .aria_label(t.screenshot_alt))
                        .observed()
                        .element(picture)
                });
            let frame = el(&STYLES, "shot")
                .when(!shot, |frame| frame.class(&STYLES, "shotOff"))
                .when_some(picture, |frame, picture| frame.child(picture));
            option(
                "screenshot",
                t.screenshot,
                None,
                shot,
                Some(frame),
                None,
                Rc::new(|next, form, cx| form.update(cx, |form, _| form.shot = next)),
            )
        });

        let shown: Option<Vec<ReportItem>> = props.items.as_ref().map(|items| {
            items
                .iter()
                .filter(|item| match item.with {
                    Some(ReportWith::Screenshot) => shot && has_shot,
                    Some(ReportWith::Logs) => logs,
                    None => true,
                })
                .cloned()
                .collect()
        });
        let sent = {
            let link = {
                let link_id = (id.clone(), "see");
                OpenWith(Box::new(move |opening: Opening| {
                    let open = opening.expanded == Some(true);
                    let words = if open { t.hide_sent } else { t.see_sent };
                    let mut link = LinkButton::new(link_id, words).track_focus(&opening.focus);
                    if let Some(expanded) = opening.expanded {
                        link = link.expanded(expanded);
                    }
                    // The link stands in a line of the disclosure's block, as an inline button does: the line is 2px taller than
                    // the button, which sits on its baseline.
                    (
                        el(&STYLES, "see")
                            .style("margin-top", "2px")
                            .styling(link)
                            .into_any_element(),
                        true,
                    )
                }))
            };
            let list =
                match &shown {
                    None => {
                        let skeleton = |name: &'static str, width: f32| {
                            Skeleton::new((id.clone(), name)).width(Width::Share(width))
                        };
                        el(&STYLES, "sent")
                            .attr("aria-busy", "true")
                            .child(el(&STYLES, "reading").tag("span").text(t.reading))
                            .element(skeleton("one", 0.70))
                            .element(skeleton("two", 0.85))
                            .element(skeleton("three", 0.55))
                    }
                    Some(items) => el(&STYLES, "sent").element(
                        KeyValues::new(items.iter().map(|item| {
                            (item.label.clone(), item.value.clone().into_any_element())
                        }))
                        .key_width(112.),
                    ),
                };
            el(&STYLES, "disclosure").styling(
                Disclosure::new((id.clone(), "disclosure"))
                    .default_open(props.default_showing)
                    .child(DisclosureTrigger::new(link))
                    .child(Fold::new().bleed(false).child(list)),
            )
        };
        let logs_option = option(
            "logs",
            t.logs,
            Some(t.logs_note),
            logs,
            None,
            Some(sent.into_any_element()),
            Rc::new(|next, form, cx| form.update(cx, |form, _| form.logs = next)),
        );

        let email = el(&STYLES, "email")
            .child(el(&STYLES, "label").tag("label").text(t.email))
            .element({
                let form = form.clone();
                Field::new((id.clone(), "email"))
                    .aria_label(t.email)
                    .default_value(props.default_email.to_string())
                    .on_change(move |text, _, cx| {
                        form.update(cx, |form, _| form.email = text.to_string());
                    })
            });

        let body = el(&STYLES, "form")
            .child(what)
            .when_some(screenshot_option, |form, option| form.child(option))
            .child(logs_option)
            .child(email)
            .when_some(props.error, |form, error| {
                form.element(Problem::new((id.clone(), "error"), error))
            });

        let mut dialog = Dialog::new((id.clone(), "dialog"), t.title, close.clone())
            .width(WIDTH)
            .tall(true)
            .on_submit({
                let send = send.clone();
                move |window, cx| send(window, cx)
            })
            .actions([
                Button::new((id.clone(), "cancel"), t.cancel)
                    .variant(ButtonVariant::Quiet)
                    .on_click({
                        let close = close.clone();
                        move |_, window, cx| close(window, cx)
                    })
                    .into_any_element(),
                Button::new((id.clone(), "send"), t.send)
                    .submit(true)
                    .busy(props.sending)
                    .kbd(send_kbd())
                    .into_any_element(),
            ])
            .child(body);
        if let Some(description) = props.description {
            dialog = dialog.description(description);
        }
        dialog.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use althar_tokens as tokens;
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::offline::harness;

    const SHOT: &str = "data:image/svg+xml;charset=utf-8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20width%3D%221280%22%20height%3D%22840%22%20viewBox%3D%220%200%201280%20840%22%3E%3Crect%20width%3D%221280%22%20height%3D%22840%22%20fill%3D%22%23f4f2ec%22%2F%3E%3C%2Fsvg%3E";

    fn item(id: &str, label: &str, value: &str, with: Option<ReportWith>) -> ReportItem {
        ReportItem {
            id: id.to_string().into(),
            label: label.to_string().into(),
            value: value.to_string().into(),
            with,
        }
    }

    fn props() -> ReportProblemProps {
        ReportProblemProps {
            screenshot: Some(SHOT.into()),
            items: Some(vec![
                item("install", "Install id", "3f0c", None),
                item(
                    "screenshot",
                    "Screenshot",
                    "This window, as it was",
                    Some(ReportWith::Screenshot),
                ),
                item(
                    "log",
                    "runtime.log",
                    "Its last 41 KB",
                    Some(ReportWith::Logs),
                ),
            ]),
            default_showing: true,
            ..ReportProblemProps::default()
        }
    }

    fn sent() -> Rc<RefCell<Vec<ReportDraft>>> {
        Rc::new(RefCell::new(Vec::new()))
    }

    fn report(
        props: ReportProblemProps,
        sent: &Rc<RefCell<Vec<ReportDraft>>>,
    ) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyElement + 'static {
        let sent = sent.clone();
        move |_, _| {
            let sent = sent.clone();
            ReportProblem::new("report", props.clone())
                .on_send(move |draft, _, _| sent.borrow_mut().push(draft.clone()))
                .into_any_element()
        }
    }

    /// `Writing`: sent with what was written (trimmed), the switches as they were, and the email.
    #[test]
    fn sends_what_was_written() {
        let (mut app, sent) = (harness::app(), sent());
        let cx = harness::open(&mut app, report(props(), &sent));
        harness::after(tokens::ENTER, cx);
        let what = harness::node(cx, Role::MultilineTextInput, "What happened?");
        harness::click(harness::middle(&what), cx);
        harness::typed("  The task stopped after the review  ", cx);
        let email = harness::node(cx, Role::TextInput, "Email, if you’d like a reply");
        harness::click(harness::middle(&email), cx);
        harness::typed("dana@example.com", cx);
        let send = harness::node(cx, Role::Button, &format!("Send {}", send_kbd()));
        harness::click(harness::middle(&send), cx);
        assert_eq!(
            sent.borrow().as_slice(),
            [ReportDraft {
                text: "The task stopped after the review".into(),
                screenshot: true,
                logs: true,
                email: "dana@example.com".into(),
            }]
        );
    }

    /// `Empty`: nothing written, it says so beside the box, and nothing is sent.
    #[test]
    fn nothing_written_is_not_sent() {
        let (mut app, sent) = (harness::app(), sent());
        let cx = harness::open(&mut app, report(props(), &sent));
        harness::after(tokens::ENTER, cx);
        let send = harness::node(cx, Role::Button, &format!("Send {}", send_kbd()));
        harness::click(harness::middle(&send), cx);
        harness::after(tokens::ENTER, cx);
        let said = harness::texts(cx).join(" ");
        assert!(said.contains("Say what happened first"), "{said}");
        assert!(
            harness::nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::Alert)
        );
        // Focus went to the box: typing lands there.
        harness::typed("It stopped.", cx);
        let what = harness::node(cx, Role::MultilineTextInput, "What happened?");
        assert_eq!(what.node.value(), Some("It stopped."));
        assert!(sent.borrow().is_empty());
    }

    /// `LeavingOut`: left out, the screenshot's preview and its item go, and it isn't sent; the same for the logs.
    #[test]
    fn leaving_out_takes_the_item_and_the_preview() {
        let (mut app, sent) = (harness::app(), sent());
        let cx = harness::open(&mut app, report(props(), &sent));
        harness::after(tokens::ENTER, cx);
        harness::node(cx, Role::Image, "Screenshot of this window");
        assert!(
            harness::texts(cx)
                .iter()
                .any(|line| line.contains("This window"))
        );
        let shot = harness::node(cx, Role::Switch, "Include a screenshot of this window");
        harness::click(harness::middle(&shot), cx);
        harness::after(tokens::ENTER, cx);
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Image)
        );
        assert!(
            !harness::texts(cx)
                .iter()
                .any(|line| line.contains("This window"))
        );
        let logs = harness::node(cx, Role::Switch, "Include logs");
        harness::click(harness::middle(&logs), cx);
        harness::after(tokens::ENTER, cx);
        assert!(
            !harness::texts(cx)
                .iter()
                .any(|line| line.contains("runtime.log"))
        );
        assert!(
            harness::texts(cx)
                .iter()
                .any(|line| line.contains("Install id"))
        );
        let what = harness::node(cx, Role::MultilineTextInput, "What happened?");
        harness::click(harness::middle(&what), cx);
        harness::typed("Nothing opened", cx);
        let send = harness::node(cx, Role::Button, &format!("Send {}", send_kbd()));
        harness::click(harness::middle(&send), cx);
        assert_eq!(
            sent.borrow().as_slice(),
            [ReportDraft {
                text: "Nothing opened".into(),
                screenshot: false,
                logs: false,
                email: String::new(),
            }]
        );
    }

    /// `Closing`: sent or saved, it says so in place of the form, and Close closes.
    #[test]
    fn done_says_so_and_closes() {
        let mut app = harness::app();
        let closed = Rc::new(Cell::new(0));
        let seen = closed.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let seen = seen.clone();
            ReportProblem::new(
                "report",
                ReportProblemProps {
                    done: Some(ReportDone {
                        title: "Report sent".into(),
                        line: "It reached the people who make Althar.".into(),
                    }),
                    ..ReportProblemProps::default()
                },
            )
            .on_close(move |_, _| seen.set(seen.get() + 1))
            .into_any_element()
        });
        harness::after(tokens::ENTER, cx);
        harness::node(cx, Role::Dialog, "Report sent");
        let close = harness::node(cx, Role::Button, "Close");
        harness::click(harness::middle(&close), cx);
        assert_eq!(closed.get(), 1);
    }

    /// The screenshot is shown cropped as `object-fit: cover` crops it, from its top left.
    #[test]
    fn the_screenshot_is_cropped_to_its_frame() {
        let document = cover_document(SHOT).expect("an svg");
        assert!(document.contains(r#"viewBox="0 0 1280 800""#), "{document}");
        assert!(cover_document("data:image/png;base64,AAAA").is_none());
        // A picture of pixels, laid over the frame: a wide one by its height, a tall one by its width.
        assert_eq!(covers(SHOT_RATIO), (1., 1.));
        assert_eq!(covers(SHOT_RATIO * 2.), (2., 1.));
        assert_eq!(covers(SHOT_RATIO / 2.), (1., 2.));
    }

    /// The app takes the window as a PNG: the person sees what goes, before it goes.
    #[test]
    fn shows_the_picture_the_app_takes() {
        const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADklEQVR4nGP4z8AAQv8BD/kD/YURmXYAAAAASUVORK5CYII=";
        let (_, ratio) = png_of(PNG).expect("a png");
        assert_eq!(ratio, 2.);
        assert!(png_of("data:image/png;base64,AAAA").is_none());
        let (mut app, sent) = (harness::app(), sent());
        let shown = ReportProblemProps {
            screenshot: Some(PNG.into()),
            ..props()
        };
        let cx = harness::open(&mut app, report(shown, &sent));
        harness::after(tokens::ENTER, cx);
        harness::node(cx, Role::Image, "Screenshot of this window");
    }
}
