//! `setup/AgentInstall`: an agent that isn't on this device, where its accounts would be: what is missing and, where
//! Althar can fetch it, the way to have it.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{Module, el},
    foundations::{Brand, BrandChip, device::device},
    observe::Observe as _,
    primitives::{
        ActionButton, Button, ButtonVariant, Flush, Heading, HeadingLevel, Problem, Spinner,
        SpinnerSize,
    },
};
use althar_words::{types::Pinned, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{runtimes::PinnedDownload, setting_parts::in_settings_page};

static STYLES: Module = Module::new("setup/AgentInstall/AgentInstall.module.css");

/// Where a download stands: not started, under way, or stopped with a reason.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AgentInstallState {
    #[default]
    Idle,
    Installing,
    Failed {
        why: SharedString,
    },
}

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentInstallProps {
    pub name: SharedString,
    pub brand: Option<Brand>,
    /// About how big the download is; without it, Althar can't fetch this one.
    pub size: Option<SharedString>,
    /// The one version it fetches, from its maker rather than a latest release on GitHub.
    pub pinned: Option<PinnedDownload>,
    pub state: AgentInstallState,
    /// Looking for it again now.
    pub checking: bool,
    /// Its maker publishes no build for this device: it says so, with nothing to press.
    pub no_build: bool,
}

/// `.note { max-width: 52ch }`: the engine reads no `ch`, so the same measure in px (52 × the 0 of Inter at 12.5px).
const NOTE_MEASURE: &str = "410.05px";

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// An agent that isn't on this device: what is missing and the way to have it, said plainly (from where, about how
/// big, checked), the agent's own instructions beside it, and for one installed by hand a way to look again.
#[derive(IntoElement)]
pub struct AgentInstall {
    id: ElementId,
    props: AgentInstallProps,
    missing: Option<SharedString>,
    on_install: Option<Press>,
    on_help: Option<Press>,
    on_check: Option<Press>,
    style: StyleRefinement,
}

impl AgentInstall {
    pub fn new(id: impl Into<ElementId>, props: AgentInstallProps) -> AgentInstall {
        AgentInstall {
            id: id.into(),
            props,
            missing: None,
            on_install: None,
            on_help: None,
            on_check: None,
            style: StyleRefinement::default(),
        }
    }

    /// That it isn't there, where the workspace is another computer's: this device's name is said otherwise.
    pub fn missing(mut self, said: impl Into<SharedString>) -> AgentInstall {
        self.missing = Some(said.into());
        self
    }

    /// Downloads it. Without it, there is no button.
    pub fn on_install(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AgentInstall {
        self.on_install = Some(Rc::new(on));
        self
    }

    /// Opens the agent's own instructions. Without it, no such link.
    pub fn on_help(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AgentInstall {
        self.on_help = Some(Rc::new(on));
        self
    }

    /// Looks for it again. Without it, no such button.
    pub fn on_check(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AgentInstall {
        self.on_check = Some(Rc::new(on));
        self
    }
}

impl Styled for AgentInstall {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn press(on: &Press) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let on = on.clone();
    move |_, window, cx| on(window, cx)
}

impl RenderOnce for AgentInstall {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.agent_install;
        let AgentInstallProps {
            name,
            brand,
            size,
            pinned,
            state,
            checking,
            no_build,
        } = self.props;
        let id = self.id;
        // On a settings page, on a panel of its own as every section's rows are.
        let page = in_settings_page();
        let here = device().this;
        let can = size.is_some() && self.on_install.is_some();
        let title = (self.missing.clone()).unwrap_or_else(|| t.missing(&name, here).into());
        let check = || {
            self.on_check.as_ref().map(|on| {
                Button::new((id.clone(), "check"), t.check)
                    .variant(if can {
                        ButtonVariant::Quiet
                    } else {
                        ButtonVariant::Default
                    })
                    .busy(checking)
                    .on_click(press(on))
            })
        };

        let mut words_el = el(&STYLES, "words").child(el(&STYLES, "title").tag("h3").styling(
            Heading::new((id.clone(), "title"), HeadingLevel::H3, title.clone()),
        ));
        words_el = match (&state, &size) {
            _ if no_build => words_el.child(
                el(&STYLES, "note")
                    .tag("p")
                    .style("max-width", NOTE_MEASURE)
                    .text(t.no_build(&name, here)),
            ),
            (AgentInstallState::Installing, Some(size)) => words_el.child(
                el(&STYLES, "busy")
                    .tag("p")
                    .on(div().id((id.clone(), "busy")).role(Role::Status))
                    .finish(|busy| {
                        busy.aria(Aria {
                            live: Some(Live::Polite),
                            ..Aria::default()
                        })
                        .observe()
                        .into_any_element()
                    })
                    .element(Spinner::new((id.clone(), "spinner")).size(SpinnerSize::Small))
                    .text(t.downloading(&name, size)),
            ),
            _ => {
                let note = match (&size, can) {
                    (Some(size), true) => match &pinned {
                        None => t.can(&name, size),
                        Some(pinned) => t.can_pinned(
                            &name,
                            size,
                            &Pinned {
                                from: &pinned.from,
                                version: &pinned.version,
                            },
                        ),
                    },
                    _ if self.on_help.is_none() => t.not_here(&name),
                    _ => t.cannot(&name),
                };
                let checked = check();
                let alone = !can && checked.is_none();
                let mut ways = el(&STYLES, "ways");
                if can {
                    if let Some(on) = &self.on_install {
                        let failed = matches!(state, AgentInstallState::Failed { .. });
                        ways = ways.element(
                            Button::new(
                                (id.clone(), "download"),
                                if failed {
                                    t.try_again.to_string()
                                } else {
                                    t.download(&name)
                                },
                            )
                            .variant(ButtonVariant::Default)
                            .on_click(press(on)),
                        );
                    }
                } else if let Some(checked) = checked {
                    ways = ways.element(checked);
                }
                if let Some(on) = &self.on_help {
                    ways = ways.element(
                        ActionButton::new((id.clone(), "help"), t.yourself)
                            .icon(althar_kit::foundations::IconName::External)
                            .when(alone, |button| button.flush(Flush::Start))
                            .on_click(press(on)),
                    );
                }
                if can && let Some(checked) = check() {
                    ways = ways.element(checked);
                }
                words_el
                    .when_some(
                        match &state {
                            AgentInstallState::Failed { why } => Some(why.clone()),
                            _ => None,
                        },
                        |words_el, why| {
                            words_el.element(Problem::new((id.clone(), "problem"), why))
                        },
                    )
                    .child(
                        el(&STYLES, "note")
                            .tag("p")
                            .style("max-width", NOTE_MEASURE)
                            .text(note),
                    )
                    .child(ways)
            }
        };

        el(&STYLES, "install")
            .tag("section")
            .when(page, |install| install.class(&STYLES, "panel"))
            .on(div().id(id.clone()).role(Role::Region).aria_label(title))
            .observed()
            .refine(&self.style)
            // `.chip` only fades it: said on a box around the chip, which keeps its own layout (given the class
            // itself, a chip with no brand loses the centring of its mark).
            .child(
                el(&STYLES, "chip")
                    .style("flex", "none")
                    .element(BrandChip::new(brand).size(44.)),
            )
            .child(words_el)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::{AgentInstall, AgentInstallProps};
    use crate::harness::{app, frame, nodes, open};

    fn props(json: serde_json::Value) -> AgentInstallProps {
        serde_json::from_value(json).expect("the props read")
    }

    fn painted(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    fn count(cx: &mut gpui_kit::VisualTestContext, role: Role) -> usize {
        nodes(cx).iter().filter(|n| n.node.role() == role).count()
    }

    #[test]
    fn sends_one_with_its_own_installer_and_instructions_to_install_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            AgentInstall::new(
                "install",
                props(serde_json::json!({ "name": "Gemini CLI" })),
            )
            .on_help(|_, _| {})
            .into_any_element()
        });
        assert!(
            painted(cx)
                .join(" ")
                .contains("Install Gemini CLI with its own installer, then come back here.")
        );
    }

    #[test]
    fn never_sends_one_only_althar_downloads_to_an_installer_where_this_window_cannot_download_it()
    {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            AgentInstall::new(
                "install",
                props(serde_json::json!({
                    "name": "Google Antigravity", "size": "125 MB",
                    "pinned": { "from": "Google", "version": "1.3.0" },
                })),
            )
            .on_check(|_, _| {})
            .into_any_element()
        });
        let said = painted(cx).join(" ");
        assert!(said.contains("Althar can’t download Google Antigravity from this window."));
        assert!(!said.contains("installer"));
    }

    #[test]
    fn says_its_maker_has_no_build_for_this_device_with_nothing_to_press() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            AgentInstall::new(
                "install",
                props(serde_json::json!({ "name": "Google Antigravity", "noBuild": true })),
            )
            .on_check(|_, _| {})
            .on_install(|_, _| {})
            .on_help(|_, _| {})
            .into_any_element()
        });
        let said = painted(cx).join(" ");
        assert!(said.contains("Google Antigravity isn’t on this"));
        assert!(said.contains("There’s no build of Google Antigravity for this"));
        assert!(!said.contains("installer"));
        assert_eq!(count(cx, Role::Button), 0);
    }
}
