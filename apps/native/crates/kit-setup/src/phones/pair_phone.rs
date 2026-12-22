//! `setup/PairPhone`: pairing a phone with a workspace: the QR, which is a link a phone's own camera opens (Althar
//! where it has it, its store where it hasn't), the workspace's print and three words beside it, which the phone
//! shows too and asks the person to check, and the code itself to paste. Under the QR, its five minutes run down
//! while it waits. Paired, the print takes the QR's place with its point lit, as on the phone. Before phones can
//! reach the workspace at all, it says what that takes. Wide in a sheet or a dialog, narrow in a popover. It shows
//! what it is given: the app makes the code, ticks the time and hears the phone.
//!
//! The QR and the print are the web's `<svg>`s, each drawn as one picture ([`Picture`]). The print's point and halo
//! ease in (`.point`, `.halo`: opacity and scale over `--enter`) as a phone pairs; here they are lit at once.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    foundations::{
        Icon, IconName, Moving, loops,
        picture::{Picture, css},
    },
    observe::{Looped, Observe as _, ObservePart as _},
    primitives::{Button, ButtonVariant, Code, CopyButton, LinkButton},
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, LoopPose, ParentElement as _, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{
    print::{print_dots, print_seed, words_of},
    qr::{qr_of, qr_path},
};

/// The beat's half round.
const BEAT: std::time::Duration = std::time::Duration::from_millis(1600);

static STYLES: Module = Module::new("setup/Phones/PairPhone.module.css");

/// What pairing is showing.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PairPhoneState {
    /// The workspace is making the code.
    #[default]
    Making,
    /// Phones can't reach the workspace: This Mac can let them in (switchable); a host's is set up on it.
    #[serde(rename_all = "camelCase")]
    Closed {
        switchable: bool,
        #[serde(default)]
        letting: Option<bool>,
        #[serde(default)]
        problem: Option<SharedString>,
    },
    Waiting {
        code: SharedString,
        link: SharedString,
        /// What is left of its five minutes, in milliseconds.
        left: f64,
    },
    Expired {
        code: SharedString,
        link: SharedString,
    },
    Paired {
        code: SharedString,
        device: SharedString,
    },
    /// The workspace couldn't make a code: why, in its words; `again` where trying again may help.
    Failed {
        problem: SharedString,
        #[serde(default)]
        again: Option<bool>,
    },
}

/// Wide or narrow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PairLayout {
    #[default]
    Wide,
    Narrow,
}

impl PairLayout {
    fn as_str(self) -> &'static str {
        match self {
            PairLayout::Wide => "wide",
            PairLayout::Narrow => "narrow",
        }
    }
}

/// What a story's JSON gives pairing beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PairPhoneProps {
    /// The workspace, as the window names it: This Mac, or a remote workspace's name.
    pub workspace: SharedString,
    pub state: PairPhoneState,
    pub layout: PairLayout,
    /// Where phones reach the workspace, in a line, under the code.
    pub reach: Option<SharedString>,
    /// Why stopping didn't take, in the workspace's words.
    pub shut_problem: Option<SharedString>,
}

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

const CONFIGURE: &str = "althar-host configure-network --origin https://<this-host>:6769 --listen-address 0.0.0.0 --tls-certificate <certificate.pem> --tls-key <key.pem>";

/// The time left as a clock: 4:59.
pub fn minutes_left(ms: f64) -> String {
    let seconds = (ms / 1000.).ceil().max(0.) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// `atob` of a base64url body.
fn unbase64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0u32);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

/// The code, cut short at its row's end by the kit's own text, so all of it is there to be read as the web's is.
fn cut_short(code: &SharedString) -> El {
    El::new()
        .style("display", "block")
        .style("overflow", "hidden")
        .style("text-overflow", "ellipsis")
        .style("white-space", "nowrap")
        .text(code.clone())
}

/// The workspace's id and key pin, from inside the code: what its print is drawn from, as the phone draws it.
pub fn seed_of_code(code: &str) -> Option<String> {
    let body = &code[code.find('.').map_or(0, |at| at + 1)..];
    let bytes = unbase64url(body)?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let home = json.get("homeId")?.as_str()?;
    let pin = json.get("tlsKeyPin")?.as_str()?;
    Some(print_seed(home, pin))
}

/// The QR, dark on light in either appearance, as a phone's camera reads it best; where the code is past what a QR
/// holds, the words that say so.
pub fn qr(id: &ElementId, text: &str, size: f32) -> El {
    let said = &words().kit.setup.pair_phone;
    let Some(matrix) = qr_of(text) else {
        return el(&STYLES, "tooLong").tag("span").text(said.too_long);
    };
    let n = matrix.size + 4;
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {n} {n}" shape-rendering="crispEdges"><path d="{}" fill="#141417"/></svg>"##,
        qr_path(&matrix, 2)
    );
    el(&STYLES, "qr")
        .tag("svg")
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"))
        .on(div()
            .id(ElementId::from((id.clone(), "qr")))
            .role(Role::Image)
            .aria_label(said.qr))
        .observed()
        .element(Picture::new(doc))
}

/// A workspace's print, as the phone draws it: lit at its point once a phone is paired.
pub fn workspace_print(seed: &str, size: f32, lit: bool, cx: &App) -> El {
    let theme = cx.theme().tokens;
    let (ink, live) = (css(colour(theme.t_1)), css(colour(theme.live)));
    let mut doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 60 60"><g fill="{ink}">"#
    );
    for dot in print_dots(seed, if size >= 120. { 1.4 } else { 1.66 }) {
        doc.push_str(&format!(
            r#"<circle cx="{}" cy="{}" r="{}"/>"#,
            dot.x, dot.y, dot.r
        ));
    }
    doc.push_str("</g>");
    if lit {
        doc.push_str(&format!(
            r#"<circle cx="30" cy="30" r="2.5" fill="{live}"/><circle cx="30" cy="30" r="4.2" fill="{live}" fill-opacity="0.28"/>"#
        ));
    }
    doc.push_str("</svg>");
    el(&STYLES, "print")
        .tag("svg")
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"))
        .element(Picture::new(doc))
}

/// `.beat`: the slow beat of waiting, `animation: beat 1.6s var(--ease) infinite alternate`, from whole to a quarter:
/// drawn by hand on the loops' clock so the motion capture samples it for as long as it is shown (the web names it by
/// its tag, `i`), as `Skeleton` draws its breath.
fn beat(id: &ElementId, window: &mut Window, cx: &mut App) -> El {
    let faded = |at: f32| {
        let directed = if at < 0.5 { at * 2. } else { 2. - at * 2. };
        1. + (0.25 - 1.) * tokens::EASE.sample(directed)
    };
    let key = ElementId::from((id.clone(), "beat"));
    // The scene fades it, but while the gallery captures.
    let pose = move |at| LoopPose {
        opacity: faded(at),
        ..LoopPose::default()
    };
    let by_scene = Moving::of(key.clone(), BEAT * 2, pose, window, cx);
    let looped = if cx.reduce_motion() || by_scene.is_some() {
        None
    } else {
        Some(loops::phase(key.clone(), BEAT * 2, window, cx))
    };
    let opacity = looped.map_or(1., faded);
    el(&STYLES, "beat")
        .tag("i")
        .style("animation", "none")
        .style("opacity", format!("{opacity}"))
        .on(div().id(key))
        .finish(move |host| match looped {
            None => {
                let host = host.part("beat").into_any_element();
                match by_scene {
                    Some(moving) => moving.draw(host).into_any_element(),
                    None => host,
                }
            }
            Some(_) => host
                .looping_part("beat", Looped::default())
                .into_any_element(),
        })
}

/// A line of words, then the empty live region the web's `CopyButton` leaves after its button, which a `gap` stands
/// off.
fn said_copied() -> El {
    El::new().tag("span")
}

/// Pairing a phone.
#[derive(IntoElement)]
pub struct PairPhone {
    id: ElementId,
    props: PairPhoneProps,
    on_let_in: Option<Press>,
    on_shut_out: Option<Press>,
    on_new_code: Option<Press>,
    on_done: Option<Press>,
    on_pair_another: Option<Press>,
    style: StyleRefinement,
}

impl PairPhone {
    pub fn new(id: impl Into<ElementId>, props: PairPhoneProps) -> PairPhone {
        PairPhone {
            id: id.into(),
            props,
            on_let_in: None,
            on_shut_out: None,
            on_new_code: None,
            on_done: None,
            on_pair_another: None,
            style: StyleRefinement::default(),
        }
    }

    /// Lets phones in, where the window can (This Mac).
    pub fn on_let_in(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PairPhone {
        self.on_let_in = Some(Rc::new(on));
        self
    }

    /// Stops letting phones in, where the window can (This Mac); paired phones stay paired for when they're let in
    /// again.
    pub fn on_shut_out(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PairPhone {
        self.on_shut_out = Some(Rc::new(on));
        self
    }

    pub fn on_new_code(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PairPhone {
        self.on_new_code = Some(Rc::new(on));
        self
    }

    pub fn on_done(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PairPhone {
        self.on_done = Some(Rc::new(on));
        self
    }

    pub fn on_pair_another(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PairPhone {
        self.on_pair_another = Some(Rc::new(on));
        self
    }
}

impl Styled for PairPhone {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A handler as a button's click.
fn press(
    on: &Option<Press>,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static + use<> {
    let on = on.clone();
    move |_, window, cx| {
        if let Some(on) = &on {
            on(window, cx);
        }
    }
}

impl RenderOnce for PairPhone {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.pair_phone;
        let id = self.id.clone();
        let sub = |part: &str| ElementId::from((id.clone(), SharedString::from(part.to_string())));
        let PairPhoneProps {
            workspace,
            state,
            layout,
            reach,
            shut_problem,
        } = self.props.clone();
        let layout_name = layout.as_str();
        let frame = |body: El| el(&STYLES, "frame").refine(&self.style).child(body);
        let pairing = || el(&STYLES, "pairing").attr("data-layout", layout_name);
        let code = match &state {
            PairPhoneState::Waiting { code, .. }
            | PairPhoneState::Expired { code, .. }
            | PairPhoneState::Paired { code, .. } => Some(code.clone()),
            _ => None,
        };
        let seed = code.as_deref().and_then(seed_of_code);

        match &state {
            PairPhoneState::Closed {
                switchable,
                letting,
                problem,
            } => {
                let side = if *switchable {
                    el(&STYLES, "side")
                        .child(
                            el(&STYLES, "lead")
                                .tag("span")
                                .text(said.let_in(&workspace)),
                        )
                        .child(el(&STYLES, "note").tag("span").text(said.let_in_note))
                        .when_some(problem.clone(), |side, problem| {
                            side.child(el(&STYLES, "problem").tag("span").text(problem))
                        })
                        .child(
                            el(&STYLES, "actions")
                                .tag("span")
                                .element(
                                    Button::new(sub("let-in"), said.let_in_press)
                                        .variant(ButtonVariant::Ink)
                                        .busy(*letting == Some(true))
                                        .on_click(press(&self.on_let_in)),
                                )
                                .when(self.on_shut_out.is_some(), |actions| {
                                    actions.element(
                                        LinkButton::new(sub("shut-out"), said.shut_out)
                                            .on_click(press(&self.on_shut_out)),
                                    )
                                }),
                        )
                        .when_some(shut_problem.clone(), |side, problem| {
                            side.child(el(&STYLES, "problem").tag("span").text(problem))
                        })
                } else {
                    el(&STYLES, "side")
                        .child(
                            el(&STYLES, "lead")
                                .tag("span")
                                .text(said.closed(&workspace)),
                        )
                        .child(el(&STYLES, "note").tag("span").text(said.closed_note))
                        .child(
                            el(&STYLES, "command")
                                .tag("span")
                                .child(
                                    el(&STYLES, "commandLine")
                                        .styling(Code::new().child(SharedString::from(CONFIGURE))),
                                )
                                .element(CopyButton::new(sub("copy"), CONFIGURE).ghost(true))
                                .child(said_copied()),
                        )
                };
                frame(
                    pairing()
                        .child(
                            el(&STYLES, "tile").attr("data-empty", "").child(
                                el(&STYLES, "unreached")
                                    .tag("span")
                                    .element(Icon::new(IconName::Phone).size(22.)),
                            ),
                        )
                        .child(side),
                )
            }
            PairPhoneState::Failed { problem, again } => frame(
                pairing()
                    .child(el(&STYLES, "tile").attr("data-empty", ""))
                    .child(
                        el(&STYLES, "side")
                            .child(el(&STYLES, "lead").tag("span").text(said.failed))
                            .child(el(&STYLES, "problem").tag("span").text(problem.clone()))
                            .when(*again != Some(false), |side| {
                                side.child(
                                    el(&STYLES, "actions").tag("span").element(
                                        Button::new(sub("try-again"), said.try_again)
                                            .on_click(press(&self.on_new_code)),
                                    ),
                                )
                            }),
                    ),
            ),
            PairPhoneState::Paired { device, .. } => frame(
                pairing()
                    .child(el(&STYLES, "tile").attr("data-paired", "").when_some(
                        seed.as_deref(),
                        |tile, seed| {
                            let size = if layout == PairLayout::Wide {
                                148.
                            } else {
                                132.
                            };
                            tile.child(workspace_print(seed, size, true, cx))
                        },
                    ))
                    .child(
                        el(&STYLES, "side")
                            .child(
                                el(&STYLES, "lead")
                                    .tag("output")
                                    .on(div().id(sub("paired")).role(Role::Status))
                                    // `<output>` is a polite live region.
                                    .finish(|host| {
                                        host.aria(Aria {
                                            live: Some(Live::Polite),
                                            ..Aria::default()
                                        })
                                        .observe()
                                        .into_any_element()
                                    })
                                    .text(said.paired(device)),
                            )
                            .child(el(&STYLES, "note").tag("span").text(said.opens(&workspace)))
                            .child(
                                el(&STYLES, "actions")
                                    .tag("span")
                                    .element(
                                        Button::new(sub("done"), said.done)
                                            .on_click(press(&self.on_done)),
                                    )
                                    .element(
                                        LinkButton::new(sub("another"), said.another)
                                            .on_click(press(&self.on_pair_another)),
                                    ),
                            ),
                    ),
            ),
            PairPhoneState::Making
            | PairPhoneState::Waiting { .. }
            | PairPhoneState::Expired { .. } => {
                let expired = matches!(state, PairPhoneState::Expired { .. });
                let making = matches!(state, PairPhoneState::Making);
                let size = if layout == PairLayout::Wide {
                    232.
                } else {
                    236.
                };
                let link = match &state {
                    PairPhoneState::Waiting { link, .. } | PairPhoneState::Expired { link, .. } => {
                        Some(link.clone())
                    }
                    _ => None,
                };
                let tile = el(&STYLES, "tile")
                    .when(expired, |tile| tile.attr("data-expired", ""))
                    .when(making, |tile| tile.attr("data-making", ""))
                    .when_some(link, |tile, link| tile.child(qr(&id, &link, size)))
                    .when(expired, |tile| {
                        tile.child(
                            el(&STYLES, "again").tag("span").element(
                                Button::new(sub("new-code"), said.new_code)
                                    .on_click(press(&self.on_new_code)),
                            ),
                        )
                    });
                let under = el(&STYLES, "under")
                    .tag("span")
                    .when(expired, |under| {
                        under.child(el(&STYLES, "waiting").tag("span").text(said.ran_out))
                    })
                    .when(!expired, |under| {
                        under
                            .child(
                                el(&STYLES, "waiting")
                                    .tag("span")
                                    .child(beat(&id, window, cx))
                                    .text(said.waiting),
                            )
                            .when_some(
                                match &state {
                                    PairPhoneState::Waiting { left, .. } => {
                                        Some(minutes_left(*left))
                                    }
                                    _ => None,
                                },
                                |under, left| {
                                    under.child(el(&STYLES, "left").tag("span").text(left))
                                },
                            )
                    });
                let side = el(&STYLES, "side")
                    .child(
                        el(&STYLES, "leadPair")
                            .tag("span")
                            .child(el(&STYLES, "lead").tag("span").text(said.scan))
                            .child(el(&STYLES, "note").tag("span").text(said.scan_note)),
                    )
                    .when_some(seed.as_deref(), |side, seed| {
                        side.child(
                            el(&STYLES, "check")
                                .tag("span")
                                .child(workspace_print(seed, 52., false, cx))
                                .child(
                                    el(&STYLES, "checkWords")
                                        .tag("span")
                                        .child(El::new().tag("span").text(said.print))
                                        .child(
                                            el(&STYLES, "words").tag("span").text(words_of(seed)),
                                        ),
                                ),
                        )
                    })
                    .when_some(code.clone(), |side, code| {
                        let mut command = el(&STYLES, "command").tag("span");
                        if expired {
                            command = command.attr("data-off", "");
                        }
                        side.child(el(&STYLES, "or").tag("span").text(said.paste))
                            .child(
                                command
                                    .child(
                                        el(&STYLES, "commandLine")
                                            .styling(Code::new().child(cut_short(&code))),
                                    )
                                    .element(
                                        CopyButton::new(sub("copy"), code)
                                            .ghost(true)
                                            .disabled(expired),
                                    )
                                    .child(said_copied()),
                            )
                    })
                    .when(reach.is_some() || self.on_shut_out.is_some(), |side| {
                        let mut line = el(&STYLES, "reach").tag("span");
                        if let Some(reach) = &reach {
                            line = line.text(reach.clone());
                        }
                        if self.on_shut_out.is_some() {
                            line = line.text(" ").inline(
                                LinkButton::new(sub("shut-out"), said.shut_out)
                                    .on_click(press(&self.on_shut_out)),
                            );
                        }
                        side.child(line)
                    })
                    .when_some(shut_problem.clone(), |side, problem| {
                        side.child(el(&STYLES, "problem").tag("span").text(problem))
                    });
                frame(
                    pairing()
                        .child(el(&STYLES, "qrColumn").child(tile).child(under))
                        .child(side),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `althar-pairing1.` and a body carrying the workspace's id and key pin, as a workspace makes one.
    fn code(json: &str) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let bytes = json.as_bytes();
        let mut body = String::new();
        for chunk in bytes.chunks(3) {
            let n =
                chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
            for at in 0..=chunk.len() {
                body.push(ALPHABET[(n >> (18 - 6 * at) & 63) as usize] as char);
            }
        }
        format!("althar-pairing1.{body}")
    }

    #[test]
    fn minutes_left_counts_down_as_a_clock() {
        assert_eq!(minutes_left(299_000.), "4:59");
        assert_eq!(minutes_left(299_001.), "5:00");
        assert_eq!(minutes_left(60_000.), "1:00");
        assert_eq!(minutes_left(9_000.), "0:09");
        assert_eq!(minutes_left(0.), "0:00");
        assert_eq!(minutes_left(-5_000.), "0:00");
    }

    #[test]
    fn the_print_is_drawn_from_the_id_and_key_inside_the_code() {
        let code = code(r#"{"homeId":"home_1","tlsKeyPin":"abc","token":"x"}"#);
        assert_eq!(seed_of_code(&code), Some("home_1:abc".to_string()));
    }

    #[test]
    fn a_code_without_them_has_no_print() {
        assert_eq!(seed_of_code(&code(r#"{"homeId":"home_1"}"#)), None);
        assert_eq!(seed_of_code(&code(r#"{"homeId":1,"tlsKeyPin":"a"}"#)), None);
        assert_eq!(seed_of_code("althar-pairing1.***"), None);
        assert_eq!(seed_of_code("nothing"), None);
    }
}
