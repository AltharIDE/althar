//! `chrome/PlanGauge/PlanPeek`: what the plan gauge opens to. Its head says how the plans stand, in a few words; then
//! a row per agent, least room first: its name, what is left, a bar, and what that figure is of. A row opens in place
//! to every account and window: where there are several, each account a card of its own, one signed out on the
//! danger wash with its Sign in; a read that will try again said quietly, with how old its figures are. Every bar is
//! the row's own. Ink only, deeper as a window runs down.
//!
//! Drawn from `PlanPeek.module.css`. What differs from the web: the chevron turns by swapping to its other drawing
//! (a `rotate` is not drawn by the engine), `title`s are not observed, and `text-wrap: pretty` is not drawn.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    foundations::{BrandMark, Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        ActionButton, ActionSize, ActionTone, Flush, Heading, HeadingLevel, Pressable, Problem,
        ProblemSize,
    },
    text::inline::{Inline, Span},
    theme::{ActiveTheme, colour},
};
use althar_words::{types::PlanPeekText, words};
use gpui_kit::{
    App, ElementId, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Refineable as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _, px,
};

use super::plan::{PlanAccount, PlanAgent, PlanWindow, SAY_UNDER, first_running, usage_tone};

static STYLES: Module = Module::new("chrome/PlanGauge/PlanPeek.module.css");

/// Puts right a sign-in: the one that stops an agent, by its id, or one account's, by the agent's and the account's.
pub type OnSignIn = Rc<dyn Fn(&str, Option<&str>, &mut Window, &mut App)>;

fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    (id.clone(), part.into()).into()
}

/// How the plans stand, by the agent with least room that work can start on.
pub fn level_of(agents: &[PlanAgent], t: &PlanPeekText) -> String {
    let Some(first) = first_running(agents) else {
        if let Some(unread) = agents.iter().find(|a| a.unread.is_some()) {
            return t.level.unread(&unread.name);
        }
        // One connected can run, though its usage isn't read: nothing read yet, unless one is stopped.
        return match agents.iter().find(|a| a.stopped.is_some()) {
            None => t.level.nothing.to_owned(),
            Some(stopped) => t.level.stopped(&stopped.name),
        };
    };
    if first.left > 50. {
        t.level.plenty.to_owned()
    } else if first.left == 0. {
        t.level.out(&first.name)
    } else if first.left <= SAY_UNDER {
        t.level.nearly(&first.name)
    } else {
        t.level.down(&first.name)
    }
}

fn capital(words: &str) -> String {
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// What an agent's figure is of: Five-hour limit · until 14:00; Side · Weekly limit · until Tue 20:00.
fn of_words(agent: &PlanAgent, t: &PlanPeekText) -> String {
    let until = agent.until.as_deref().map(|at| t.until(at));
    [agent.account.clone(), Some(capital(&agent.limit)), until]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A share as a bar's width, with a tick at the time left: a sliver while any is left, so a little reads as some.
fn bar(left: f64, elapsed: Option<f64>, class: Option<&'static str>) -> El {
    let width = if left > 0. { left.max(3.) } else { 0. };
    let mut bar = el(&STYLES, "bar")
        .tag("span")
        .attr("aria-hidden", "true")
        .child(El::new().tag("i").style("width", format!("{width}%")));
    if let Some(class) = class {
        bar = bar.class(&STYLES, class);
    }
    if let Some(elapsed) = elapsed {
        bar = bar.child(
            el(&STYLES, "now")
                .tag("b")
                .style("left", format!("{}%", (100. - elapsed).clamp(0., 100.))),
        );
    }
    bar
}

/// A line that isn't a fault to act on, and how old the figures are under it.
fn note(icon: IconName, words: &str, age: Option<&str>) -> El {
    let mut text = el(&STYLES, "noteWords").tag("span").text(words.to_owned());
    if let Some(age) = age {
        text = text.child(el(&STYLES, "noteAge").tag("span").text(age.to_owned()));
    }
    el(&STYLES, "note")
        .tag("p")
        .child(
            el(&STYLES, "noteMark")
                .tag("svg")
                .styling(Icon::new(icon).size(12.)),
        )
        .child(text)
}

fn window_row(
    cx: &Ctx,
    account: &PlanAccount,
    window: &PlanWindow,
    quiet: bool,
    t: &PlanPeekText,
) -> El {
    let lid = sub(cx.id, format!("window-{}-{}", account.id, window.id));
    if window.unread {
        let parts: Vec<&str> = [
            window.resets.as_deref().or(window.until.as_deref()),
            window.note.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect();
        return el(&STYLES, "window windowUnread")
            .tag("li")
            .id(lid.clone())
            .on(div().id(lid).role(Role::ListItem))
            .observed()
            .child(
                el(&STYLES, "windowLabel")
                    .tag("span")
                    .text(window.label.clone()),
            )
            .child(
                el(&STYLES, "windowUnknown")
                    .tag("span")
                    .text(t.parts(&parts)),
            );
    }
    let mut row = el(&STYLES, "window")
        .tag("li")
        .id(lid.clone())
        .on(div().id(lid).role(Role::ListItem))
        .observed()
        .attr("data-tone", usage_tone(window.left).name());
    if quiet {
        row = row.attr("data-quiet", "");
    }
    row.child(
        el(&STYLES, "windowLabel")
            .tag("span")
            .text(window.label.clone()),
    )
    .child(bar(window.left, window.elapsed, None))
    .child(
        el(&STYLES, "windowLeft")
            .tag("span")
            .text(if window.left == 0. {
                t.share_out.to_owned()
            } else {
                t.share(window.left)
            }),
    )
    .child(
        el(&STYLES, "windowUntil").tag("span").text(
            window
                .resets
                .clone()
                .or_else(|| window.until.clone())
                .unwrap_or_default(),
        ),
    )
}

fn windows(cx: &Ctx, account: &PlanAccount, t: &PlanPeekText) -> Option<El> {
    if account.windows.is_empty() {
        return None;
    }
    // The last good reading, which a failed read or a sign-in gone left: faded, whatever is left.
    let quiet = account.stale || account.signed_out;
    Some(
        el(&STYLES, "windows")
            .tag("ul")
            .id(sub(cx.id, format!("windows-{}", account.id)))
            .on(div()
                .id(sub(cx.id, format!("windows-{}", account.id)))
                .role(Role::List))
            .observed()
            .children(
                account
                    .windows
                    .iter()
                    .map(|w| window_row(cx, account, w, quiet, t)),
            ),
    )
}

/// How an account stands, apart from its figures: signed out where the agent can still run, and any other fault.
fn standing<'a>(agent: &PlanAgent, account: &'a PlanAccount) -> (bool, Option<&'a str>) {
    let signed_out = account.signed_out && agent.stopped.is_none();
    let note = if account.signed_out {
        None
    } else {
        account.fault.as_deref()
    };
    (signed_out, note)
}

fn note_icon(account: &PlanAccount) -> IconName {
    if account.stale {
        IconName::Reload
    } else {
        IconName::Info
    }
}

fn age(words: &str) -> El {
    el(&STYLES, "age").tag("span").text(words.to_owned())
}

/// What `Sign in` does for the agent and, where it is one account's, that account.
fn sign_in_button(
    id: ElementId,
    label: &'static str,
    agent: &str,
    account: Option<&str>,
    on: &OnSignIn,
    flush: bool,
) -> ActionButton {
    let (on, agent, account) = (
        on.clone(),
        SharedString::from(agent.to_owned()),
        account.map(|a| SharedString::from(a.to_owned())),
    );
    ActionButton::new(id, label)
        .tone(ActionTone::Strong)
        .size(ActionSize::Small)
        .when(flush, |button| button.flush(Flush::End))
        .on_click(move |_, window, cx| on(&agent, account.as_deref(), window, cx))
}

struct Ctx<'a> {
    id: &'a ElementId,
    t: &'a PlanPeekText,
    on_sign_in: &'a Option<OnSignIn>,
    ink: gpui_kit::Hsla,
}

/// An account, where it is the agent's only one: its windows, under what is wrong.
fn only(cx: &Ctx, agent: &PlanAgent, account: &PlanAccount) -> Vec<El> {
    let (signed_out, fault) = standing(agent, account);
    let mut out = Vec::new();
    if signed_out {
        let mut problem = Problem::new(
            sub(cx.id, format!("problem-{}-{}", agent.id, account.id)),
            cx.t.signed_out,
        )
        .banner(true)
        .size(ProblemSize::Small);
        if let Some(on) = cx.on_sign_in {
            problem = problem.action(sign_in_button(
                sub(cx.id, format!("sign-in-{}-{}", agent.id, account.id)),
                cx.t.account_sign_in,
                &agent.id,
                Some(&account.id),
                on,
                false,
            ));
        }
        out.push(El::new().element(problem));
    }
    if let Some(fault) = fault {
        out.push(note(note_icon(account), fault, account.age.as_deref()));
    }
    out.extend(windows(cx, account, cx.t));
    if let (None, Some(old), true) = (fault, &account.age, !account.windows.is_empty()) {
        out.push(age(old));
    }
    out
}

/// An account, where the agent has several: a card with its name and how it stands on top.
fn card(cx: &Ctx, agent: &PlanAgent, account: &PlanAccount) -> El {
    let (signed_out, fault) = standing(agent, account);
    let name = account.name.clone().unwrap_or_default();
    let card_id = sub(cx.id, format!("card-{}-{}", agent.id, account.id));
    let mut card = el(&STYLES, "card")
        .id(card_id.clone())
        .on(div().id(card_id).role(Role::Group).aria_label(name.clone()))
        .observed()
        .attr("role", "group");
    if let Some(name) = &account.name {
        card = card.attr("aria-label", name.clone());
    }
    if signed_out {
        card = card.attr("data-problem", "");
        let words = Inline::new()
            .span(
                Span::new()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.ink)
                    .mr(px(2.)),
                |line| line.text(name.clone()),
            )
            .text(format!(" {}", cx.t.signed_out));
        let mut problem = Problem::new(
            sub(cx.id, format!("card-problem-{}-{}", agent.id, account.id)),
            words,
        )
        .size(ProblemSize::Small)
        .min_h(px(22.))
        .items_center();
        if let Some(on) = cx.on_sign_in {
            problem = problem.action(sign_in_button(
                sub(cx.id, format!("card-sign-in-{}-{}", agent.id, account.id)),
                cx.t.account_sign_in,
                &agent.id,
                Some(&account.id),
                on,
                true,
            ));
        }
        card = card.child(El::new().element(problem));
    } else {
        let mut head =
            el(&STYLES, "cardHead").child(el(&STYLES, "cardName").tag("span").text(name));
        if let (None, Some(old)) = (fault, &account.age) {
            head = head.child(age(old));
        }
        card = card.child(head);
    }
    if let Some(fault) = fault {
        card = card.child(note(note_icon(account), fault, account.age.as_deref()));
    }
    card = card.children(windows(cx, account, cx.t));
    if let (true, Some(old)) = (signed_out, &account.age) {
        card = card.child(age(old));
    }
    card
}

fn detail(cx: &Ctx, agent: &PlanAgent) -> Vec<El> {
    let several = agent.accounts.len() > 1;
    // Nothing read of it: every account without windows, and nothing said of why but a sign-in the row puts right.
    let nothing = agent
        .accounts
        .iter()
        .all(|a| a.windows.is_empty() && (a.fault.is_none() || agent.stopped.is_some()));
    let mut out = Vec::new();
    if let (Some(fault), None) = (&agent.fault, &agent.stopped) {
        out.push(note(IconName::Reload, fault, None));
    }
    if nothing {
        out.push(note(IconName::Info, cx.t.nothing_read, None));
    } else if several {
        out.extend(agent.accounts.iter().map(|a| card(cx, agent, a)));
    } else if let Some(only_account) = agent.accounts.first() {
        out.extend(only(cx, agent, only_account));
    }
    out
}

/// An agent: its name and what is left, a bar, and what the figure is of; it opens in place.
/// `.chev`: the chevron that says a row opens; it turns a quarter when open. The engine doesn't draw a `rotate`, and the
/// kit's drawing of an icon at a turn isn't public (`icon::drawing`), so it swaps to the icon's down drawing at once
/// where the web turns it over `--fast`. Named a part, as the web's moving one is.
#[derive(IntoElement)]
struct Chevron {
    open: bool,
    style: StyleRefinement,
}

impl Styled for Chevron {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Chevron {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut chevron = div().flex_none().size(px(9.));
        chevron.style().refine(&self.style);
        let icon = Icon::new(if self.open {
            IconName::ChevronD
        } else {
            IconName::Chevron
        })
        .size(9.);
        // Only the turned one is a moving part, as the web's `.chev` that turns is the one its motion lists.
        if self.open {
            chevron.child(icon).part("chev").into_any_element()
        } else {
            chevron.child(icon).into_any_element()
        }
    }
}

fn agent_row(
    id: ElementId,
    agent: &PlanAgent,
    t: PlanPeekText,
    on_sign_in: Option<OnSignIn>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    {
        let theme = cx.theme().tokens;
        let open_state = window.use_keyed_state((id.clone(), "open"), cx, |_, _| false);
        let open = *open_state.read(cx);
        // A sign-in that stops it is the button beside it, which says so: nothing in place of the figure then.
        let sign_in = agent.sign_in && on_sign_in.is_some();
        let instead = agent
            .stopped
            .clone()
            .or_else(|| agent.unread.clone())
            .or_else(|| agent.connected.clone());

        let figure = match &instead {
            None if agent.left == 0. => t.out.to_owned(),
            None => t.left(agent.left),
            Some(words) => words.clone(),
        };
        let of = if instead.is_none() && !open {
            of_words(agent, &t)
        } else {
            String::new()
        };
        let name = format!(
            "{} {} {}",
            agent.name,
            if sign_in { "" } else { &figure },
            of
        )
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
        let button_id = sub(&id, "button");
        let toggle = open_state.clone();
        let (root, pointer) = Pressable {
            expanded: Some(open),
            on_click: Some(Rc::new(move |_, window, cx| {
                toggle.update(cx, |open, _| *open = !*open);
                window.refresh();
            })),
            ..Pressable::new(button_id.clone(), name.into(), Default::default())
        }
        .build(window, cx);

        let mut agent_name =
            el(&STYLES, "agentName")
                .tag("span")
                .child(el(&STYLES, "chev").tag("svg").styling(Chevron {
                    open,
                    style: StyleRefinement::default(),
                }));
        if let Some(brand) = agent.brand {
            agent_name = agent_name.child(
                El::new()
                    .tag("svg")
                    .styling(BrandMark::new(brand).size(13.)),
            );
        }
        agent_name = agent_name.child(
            el(&STYLES, "agentText")
                .tag("span")
                .text(agent.name.clone()),
        );

        let mut button = el(&STYLES, "agent")
            .tag("button")
            .id(button_id)
            .pointer(pointer)
            .attr("aria-expanded", if open { "true" } else { "false" })
            .on(root)
            .finish(|button| button.aria(Aria::default()).observe().into_any_element())
            .child(agent_name);
        if instead.is_none() {
            button = button
                .attr("data-tone", usage_tone(agent.left).name())
                .child(
                    el(&STYLES, "agentLeft")
                        .tag("span")
                        // GPUI reports no baseline for nowrap text (shared gap), so the figure sits where the baseline puts it: the name's middle plus 0.56px (the chevron, centred, is the name's first item and has no baseline).
                        .style("align-self", "center")
                        .style("margin-top", "0.84px")
                        .style("margin-bottom", "-0.28px")
                        .text(figure.clone()),
                )
                .child(bar(agent.left, agent.elapsed, Some("agentBar")));
            // Opened, the accounts and windows say what the figure is of.
            if !open {
                button = button.child(el(&STYLES, "agentOf").tag("span").text(of_words(agent, &t)));
            }
        } else if !sign_in {
            button = button.child(
                el(&STYLES, "agentLeft")
                    .tag("span")
                    // GPUI reports no baseline for nowrap text (shared gap), so the figure sits where the baseline puts it: the name's middle plus 0.56px (the chevron, centred, is the name's first item and has no baseline).
                    .style("align-self", "center")
                    .style("margin-top", "0.84px")
                    .style("margin-bottom", "-0.28px")
                    .text(figure.clone()),
            );
        }

        let mut row = if sign_in {
            el(&STYLES, "withAction")
        } else {
            El::new()
        }
        .tag("li")
        .id(sub(&id, "item"))
        .on(div().id(sub(&id, "item")).role(Role::ListItem))
        .observed()
        .child(button);
        if let (true, Some(on)) = (sign_in, &on_sign_in) {
            row = row.element(
                sign_in_button(sub(&id, "action"), t.sign_in, &agent.id, None, on, true).mr(px(6.)),
            );
        }
        let mut body = el(&STYLES, "detail").id(sub(&id, "detail"));
        if !open {
            body = body.attr("hidden", "");
        } else {
            let ctx = Ctx {
                id: &id,
                t: &t,
                on_sign_in: &on_sign_in,
                ink: colour(theme.t_1),
            };
            body = body.children(detail(&ctx, agent));
        }
        row.child(body)
    }
}

/// What the plan gauge opens to.
#[derive(IntoElement)]
pub struct PlanPeek {
    id: ElementId,
    agents: Vec<PlanAgent>,
    level: HeadingLevel,
    on_sign_in: Option<OnSignIn>,
    style: StyleRefinement,
}

impl PlanPeek {
    pub fn new(id: impl Into<ElementId>, agents: Vec<PlanAgent>) -> PlanPeek {
        PlanPeek {
            id: id.into(),
            agents,
            level: HeadingLevel::H2,
            on_sign_in: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> PlanPeek {
        self.level = level;
        self
    }

    /// Puts right a sign-in, by the agent's id and, where it is one account's, the account's.
    pub fn on_sign_in(
        mut self,
        on: impl Fn(&str, Option<&str>, &mut Window, &mut App) + 'static,
    ) -> PlanPeek {
        self.on_sign_in = Some(Rc::new(on));
        self
    }

    pub(super) fn on_sign_in_rc(mut self, on: Option<OnSignIn>) -> PlanPeek {
        self.on_sign_in = on;
        self
    }
}

impl Styled for PlanPeek {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PlanPeek {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let t = words().kit.chrome.plan_peek;
        let heading = Heading::new((self.id.clone(), "heading"), self.level, t.heading)
            .my(px(0.))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colour(theme.t_1));
        let mut peek = el(&STYLES, "peek")
            .id(self.id.clone())
            .on(div().id(self.id.clone()))
            .refine(&self.style)
            .element(heading);
        if !self.agents.is_empty() {
            let rows: Vec<El> = self
                .agents
                .iter()
                .map(|agent| {
                    let id = sub(&self.id, format!("agent-{}", agent.id));
                    agent_row(id, agent, t, self.on_sign_in.clone(), window, cx)
                })
                .collect();
            peek = peek.child(
                el(&STYLES, "agents")
                    .tag("ul")
                    .id(sub(&self.id, "agents"))
                    .on(div().id(sub(&self.id, "agents")).role(Role::List))
                    .observed()
                    .children(rows),
            );
        }
        peek
    }
}
