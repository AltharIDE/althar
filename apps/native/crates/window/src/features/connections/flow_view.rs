//! The walk in to a service, drawn with the kit's card (the renderer's `features/connections/ConnectFlow.tsx`): the ways
//! in first, then each step of the way chosen, then what the connection can do. Every word is the walk's (`card`); what the
//! service said comes in its own words. It is hosted where it was opened: the welcome's steps, Settings, a project's work.

use std::rc::Rc;

use althar_contract::{AccessNeed, AccessReason, FoundServerReason, Product};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::IconName;
use althar_kit::foundations::vocabulary::CanState;
use althar_kit::primitives::{Button, CopyButton, CopyText, LinkButton, Skeleton, SkeletonShape};
use althar_kit_setup::{
    Bit, ConnectActions, ConnectAlign, ConnectCan, ConnectCard, ConnectCardAlign, ConnectChecks,
    ConnectClip, ConnectCode, ConnectFacts, ConnectFactsRow, ConnectField, ConnectFieldType,
    ConnectFound, ConnectFoundTone, ConnectPager, ConnectPermission, ConnectPerms,
    ConnectPermsText, ConnectSteps, ConnectText, ConnectTone, ConnectWaiting, ConnectWayOption,
    ConnectWays, Said,
};
use althar_words::Part;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use jiff::Timestamp;

use super::card::{
    Can, FixPress, answers_as, check_lines, first_no, fix_of, for_line, last, long_date,
    minutes_left, product_id, projects_in, repositories_in, step_title, text, token_shown,
    tool_name, way_words,
};
use super::walk::{Connect, Shown};
use super::ways::{StepKind, Way, WayKind, host_of, owner_of, places_at, places_of};
use crate::shared::words::{service_brand, service_name};
use crate::views::brands::service_mark;

static STYLES: Module = Module::new("renderer/features/connections/Connections.module.css");

type Act = Rc<dyn Fn(&Connect)>;

/// What the parts of a card are made with: its id, its model and how it stands.
struct Making<'a> {
    id: ElementId,
    model: &'a Rc<Connect>,
    shown: &'a Shown,
    /// The computer the window's workspace is on, where what connects it is kept.
    home: &'a str,
    compact: bool,
}

impl Making<'_> {
    fn sub(&self, name: impl Into<SharedString>) -> ElementId {
        (self.id.clone(), name.into()).into()
    }

    fn press(&self, act: Act) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        let model = self.model.clone();
        move |_, _, _| act(&model)
    }

    fn link(&self, name: &'static str, label: impl Into<SharedString>, act: Act) -> AnyElement {
        LinkButton::new(self.sub(name), label)
            .on_click(self.press(act))
            .into_any_element()
    }

    fn button(&self, name: &'static str, label: impl Into<SharedString>, act: Act) -> AnyElement {
        Button::new(self.sub(name), label)
            .on_click(self.press(act))
            .into_any_element()
    }

    /// A press that opens a page in the person's browser, or does something beside it.
    fn leaves(&self, name: &'static str, label: impl Into<SharedString>, act: Act) -> AnyElement {
        Button::new(self.sub(name), label)
            .trailing_icon(IconName::External)
            .on_click(self.press(act))
            .into_any_element()
    }

    fn opens(&self, name: &'static str, label: impl Into<SharedString>, url: &str) -> AnyElement {
        let url = url.to_owned();
        self.leaves(name, label, Rc::new(move |model| model.open(&url)))
    }

    fn actions(&self, name: &'static str) -> ConnectActions {
        ConnectActions::new(self.sub(name))
    }

    fn row(&self, name: &'static str, presses: Vec<AnyElement>) -> AnyElement {
        self.actions(name).children(presses).into_any_element()
    }

    fn primary(&self, name: &'static str, presses: Vec<AnyElement>) -> AnyElement {
        self.actions(name)
            .primary(true)
            .children(presses)
            .into_any_element()
    }

    fn waiting(&self, words: impl Into<Said>) -> AnyElement {
        ConnectWaiting::new(self.sub("waiting"), words).into_any_element()
    }

    fn says(&self, name: &'static str, words: impl Into<Said>) -> AnyElement {
        ConnectText::new(self.sub(name), words).into_any_element()
    }

    fn note(&self, name: &'static str, words: impl Into<Said>) -> AnyElement {
        ConnectText::new(self.sub(name), words)
            .tone(ConnectTone::Note)
            .into_any_element()
    }

    fn no(&self, words: impl Into<Said>) -> AnyElement {
        ConnectFound::new(self.sub("no"), words)
            .tone(ConnectFoundTone::No)
            .into_any_element()
    }

    /// Back to the ways, where there is more than one.
    fn another(&self) -> Option<AnyElement> {
        (self.shown.ways.len() > 1).then(|| {
            self.link(
                "another",
                text().another_way,
                Rc::new(|model| model.another_way()),
            )
        })
    }

    fn own_server(&self) -> AnyElement {
        self.actions("own-server")
            .align(ConnectAlign::Start)
            .child(self.link(
                "own-server-link",
                text().own_server,
                Rc::new(|model| model.choose_server()),
            ))
            .into_any_element()
    }

    /// The clipboard is watched only for a service whose tokens have a mark of their own.
    fn waits_for_token(&self, watched: bool) -> AnyElement {
        let t = text();
        let paste: Act = Rc::new(|model| model.paste_myself());
        if watched {
            self.row(
                "token",
                vec![
                    self.waiting(t.waiting_clipboard),
                    self.link("paste", t.paste_myself, paste),
                ],
            )
        } else {
            self.row("token", vec![self.link("paste", t.paste_it, paste)])
        }
    }

    fn steps(&self, items: Vec<Said>) -> AnyElement {
        ConnectSteps::new(self.sub("steps"), items).into_any_element()
    }

    fn plain_steps(&self, items: &'static [&'static str]) -> AnyElement {
        self.steps(items.iter().map(|item| Said::from(*item)).collect())
    }

    /// A step that picks repositories: its words, and past two, the list under them.
    fn picking(&self, paths: &[String], line: &str) -> Said {
        if paths.len() <= 2 {
            return line.to_owned().into();
        }
        Said::element(
            El::new()
                .child(El::new().tag("span").text(line.to_owned()))
                .children(names(paths)),
        )
    }
}

/// Repositories to pick on the service's page, past two: one to a line.
fn names(paths: &[String]) -> Option<El> {
    (paths.len() > 2).then(|| {
        el(&STYLES, "names").tag("ul").children(
            paths
                .iter()
                .map(|path| El::new().tag("li").text(path.clone())),
        )
    })
}

/// A sentence's steps, each whole: words, or what the caller drew for one.
fn steps_of(parts: Vec<Part<Said>>) -> Vec<Said> {
    parts
        .into_iter()
        .map(|part| match part {
            Part::Words(words) => words.into_owned().into(),
            Part::Item(said) => said,
        })
        .collect()
}

fn refs(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).collect()
}

/// The walk in to a service, as a sign-in card. `home` names the computer the window's workspace is on; `compact` is
/// narrow, as beside a project's work: the code smaller; and `align` is centred, as a sign-in on its own, or from the left
/// edge of the card or page it is set in.
pub fn connect_flow(
    id: impl Into<ElementId>,
    model: &Rc<Connect>,
    home: &str,
    compact: bool,
    align: ConnectCardAlign,
) -> ConnectCard {
    model.settle();
    let shown = model.shown();
    let id = id.into();
    let making = Making {
        id: id.clone(),
        model,
        shown: &shown,
        home,
        compact,
    };
    let t = text();
    let service = service_name(shown.service);
    let card = |title: String| {
        ConnectCard::new(id.clone(), title)
            .brand(service_mark(service_brand(shown.service)))
            .align(align)
    };
    if shown.reading {
        let title = if shown.again.is_none() {
            t.connect(service)
        } else {
            t.again(service)
        };
        return card(title).children([el(&STYLES, "reading")
            .tag("output")
            .on(div()
                .id(making.sub("reading"))
                .role(Role::Status)
                .aria_label(t.reading))
            .observed()
            .element(sheet(making.sub("reading-1")))
            .element(sheet(making.sub("reading-2")))
            .into_any_element()]);
    }
    let Some((way, step)) = shown.way.clone() else {
        let choosing = model.clone();
        let ways = ConnectWays::new(
            making.sub("ways"),
            t.ways(service),
            shown
                .ways
                .iter()
                .map(|way| way_option(way, &shown, home))
                .collect(),
        )
        .on_choose(move |id, _, _| choosing.choose(id));
        let mut parts = vec![ways.into_any_element()];
        parts.extend(shown.server_way.as_ref().map(|_| making.own_server()));
        return card(t.connect(service))
            .line(for_line(shown.service, places_of(shown.guide.as_deref())))
            .foot(t.kept(home))
            .children(parts);
    };
    let (first, many) = (shown.at == 0, shown.ways.len() > 1);
    let done = step == StepKind::Check
        && shown.check.is_some()
        && shown.refused.is_none()
        && first_no(&shown).is_none();
    let mut drawn = card(step_title(&shown, step, &way)).done(done);
    // Where the walk is, while it is under way; the check's answer is where it ends, with nothing left to count.
    if step != StepKind::Check {
        drawn = drawn.pager(ConnectPager {
            steps: way.steps.len(),
            at: shown.at,
        });
    }
    if first && shown.again.is_some() {
        drawn = drawn.line(t.stopped);
    } else if first && !many {
        drawn = drawn.line(way_words(&way, &shown, home).1);
    }
    let mut parts = making.step(step, &way);
    // One way in, which went straight to its first step: a company's own server stays a press away.
    if !many
        && first
        && shown.again.is_none()
        && shown.server_way.is_some()
        && !matches!(way.kind, WayKind::Server(_))
    {
        parts.push(making.own_server());
    }
    drawn.children(parts)
}

/// A walk in, in place of the list it was opened from, with the way back to it, `back` in words.
pub fn connecting_here(
    id: impl Into<ElementId>,
    model: &Rc<Connect>,
    home: &str,
    back: &'static str,
    on_back: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    let id = id.into();
    el(&STYLES, "here")
        .element(
            LinkButton::new((id.clone(), "back"), back)
                .on_click(move |_, window, cx| on_back(window, cx)),
        )
        // In a box of its own, which `.here > :last-child` stretches across: the flow itself takes no style from here.
        .child(El::new().element(connect_flow(
            (id, "flow"),
            model,
            home,
            false,
            ConnectCardAlign::Start,
        )))
}

fn sheet(id: ElementId) -> Skeleton {
    Skeleton::new(id).shape(SkeletonShape::Sheet).height(54.)
}

fn way_option(way: &Way, shown: &Shown, home: &str) -> ConnectWayOption {
    let (title, line) = way_words(way, shown, home);
    let icon = match way.kind {
        WayKind::Browser => None,
        WayKind::Cli(_) => Some(IconName::Terminal),
        WayKind::Token | WayKind::Key => Some(IconName::Lock),
        WayKind::Server(_) | WayKind::Site => Some(IconName::Globe),
    };
    ConnectWayOption {
        id: way.id.clone().into(),
        title: title.into(),
        line: line.into(),
        brand: icon
            .is_none()
            .then(|| service_mark(service_brand(shown.service))),
        icon,
    }
}

impl Making<'_> {
    /// What a step asks.
    fn step(&self, step: StepKind, way: &Way) -> Vec<AnyElement> {
        let instance = self.shown.instance.as_ref();
        let product = instance.map_or(way.product, |instance| instance.product);
        match step {
            StepKind::Code => self.code(),
            StepKind::Approve => self.approve(product),
            StepKind::Install => self.install(product),
            StepKind::Cli => self.cli(way, product),
            StepKind::Server | StepKind::Site => self.server(way, step == StepKind::Site),
            StepKind::Key => self.key(),
            StepKind::Allow => self.allow(),
            StepKind::Make => self.make(product),
            StepKind::Paste => self.paste(product),
            StepKind::Check => self.check(way, product),
        }
    }

    fn web_url(&self) -> String {
        let (instance, way) = (&self.shown.instance, &self.shown.way);
        instance
            .as_ref()
            .map(|instance| instance.web_url.clone())
            .or_else(|| way.as_ref().and_then(|(way, _)| way.web_url.clone()))
            .unwrap_or_default()
    }

    fn places(&self, product: Product) -> Vec<althar_contract::ConnectPlace> {
        places_at(
            places_of(self.shown.guide.as_deref()),
            product,
            &self.web_url(),
        )
    }

    /// The page a token is made on, a press away.
    fn page(&self, label: String) -> Option<AnyElement> {
        let page = self.shown.instance.as_ref()?.token_page.as_ref()?;
        Some(self.primary("page", vec![self.opens("page-open", label, page)]))
    }

    fn watched(&self) -> bool {
        self.shown
            .option
            .as_ref()
            .is_some_and(|option| !option.token_prefixes.is_empty())
    }

    /// How a sign-in in the browser ended, and the ways on from it.
    fn ended(&self, said: &str, install: Option<&String>) -> Vec<AnyElement> {
        let t = text();
        let mut parts = vec![self.no(said.to_owned())];
        parts.extend(install.map(|install| {
            self.primary(
                "install",
                vec![self.opens("install-open", t.install_it, install)],
            )
        }));
        let mut on =
            vec![self.button("retry", t.try_again, Rc::new(|model| model.retry_sign_in()))];
        on.extend(self.another());
        parts.push(self.row("on", on));
        parts
    }

    fn code(&self) -> Vec<AnyElement> {
        let t = text();
        let service = service_name(self.shown.service);
        let sign_in = self.shown.sign_in.as_ref();
        if let Some(sign_in) = sign_in
            && let Some(ended) = &sign_in.ended
        {
            return self.ended(ended, sign_in.install.as_ref());
        }
        let Some((sign_in, code)) =
            sign_in.and_then(|sign_in| Some((sign_in, sign_in.code.clone()?)))
        else {
            return vec![self.row("wait", vec![self.waiting(t.waiting_for(service))])];
        };
        let page = sign_in
            .url
            .split_once("://")
            .map_or(sign_in.url.as_str(), |(_, page)| page);
        let page = page.split('?').next().unwrap_or(page);
        let left = minutes_left(sign_in.expires_at.as_deref(), Timestamp::now());
        let url = sign_in.url.clone();
        let mut on = vec![self.link(
            "open-again",
            t.open_again,
            Rc::new(move |model| model.open(&url)),
        )];
        on.extend(self.another());
        vec![
            self.says("open", t.code_open(page)),
            ConnectCode::new(self.sub("code"), code)
                .compact(self.compact)
                .into_any_element(),
            self.row("wait", vec![self.waiting(t.waiting_approve(left))]),
            self.row("on", on),
        ]
    }

    fn approve(&self, product: Product) -> Vec<AnyElement> {
        let t = text();
        let host = host_of(&self.web_url());
        let sign_in = self.shown.sign_in.as_ref();
        if let Some(ended) = sign_in.and_then(|sign_in| sign_in.ended.as_ref()) {
            return self.ended(ended, None);
        }
        let mut on: Vec<AnyElement> = sign_in
            .map(|sign_in| {
                CopyButton::new(self.sub("copy"), sign_in.url.clone())
                    .text(CopyText {
                        copy: Some(t.copy_link.into()),
                        ..CopyText::default()
                    })
                    .into_any_element()
            })
            .into_iter()
            .collect();
        on.extend(self.another());
        vec![
            self.says("open", t.approve_open(product_id(product), &host)),
            self.row("wait", vec![self.waiting(t.waiting_for(&host))]),
            self.row("on", on),
        ]
    }

    /// GitHub's app, let in to the projects' owner.
    fn install(&self, product: Product) -> Vec<AnyElement> {
        let t = text();
        let service = service_name(self.shown.service);
        let here = self.places(product);
        let reason = self
            .shown
            .check
            .iter()
            .flat_map(|check| &check.lines)
            .find(|line| line.need == AccessNeed::Reach)
            .and_then(|line| match &line.reason {
                Some(AccessReason::NotInstalled(reason)) => Some(reason),
                _ => None,
            });
        let who = reason
            .map(|reason| reason.owner.clone())
            .or_else(|| owner_of(&here))
            .unwrap_or_else(|| service.to_owned());
        let login = self
            .shown
            .connection
            .as_ref()
            .map(|made| made.login.clone())
            .unwrap_or_default();
        let mut parts = Vec::new();
        if !login.is_empty() {
            let said = t.not_installed(login, &refs(&projects_in(&here)), who.clone());
            let bits = said
                .into_iter()
                .map(|part| match part {
                    Part::Words(words) => Bit::Words(words.into_owned().into()),
                    Part::Item(name) => Bit::Span(Box::new(El::new().tag("b").text(name))),
                })
                .collect();
            parts.push(self.says("not-installed", Said::Line(bits)));
        }
        if let Some(url) = reason.and_then(|reason| reason.url.as_ref()) {
            parts.push(self.primary(
                "install",
                vec![self.opens("install-open", t.install(&who), url)],
            ));
        }
        let paths = repositories_in(&here);
        parts.push(self.steps(steps_of(
            t.install_steps(&refs(&paths), |line| self.picking(&paths, line)),
        )));
        parts.push(self.row("wait", vec![self.waiting(t.waiting_for(service))]));
        parts.push(self.note("owners", t.owners_approve(&who)));
        parts
    }

    fn cli(&self, way: &Way, product: Product) -> Vec<AnyElement> {
        let WayKind::Cli(cli) = &way.kind else {
            return Vec::new();
        };
        let t = text();
        let fact = |label: &'static str, value: String, mono: bool| ConnectFactsRow {
            label: label.into(),
            value: value.into(),
            mono,
        };
        let mut rows = vec![fact(
            t.account,
            t.account_on(&cli.account, &host_of(&cli.web_url)),
            false,
        )];
        if let Some(scopes) = cli.scopes.as_ref().filter(|scopes| !scopes.is_empty()) {
            rows.push(fact(t.scopes, scopes.join(", "), true));
        }
        let owner = owner_of(&self.places(product));
        rows.push(fact(
            t.reaches,
            t.reaches_all(&cli.account, owner.as_deref(), product == Product::Github),
            false,
        ));
        let mut parts = vec![ConnectFacts::new(self.sub("facts"), rows).into_any_element()];
        parts.extend(
            self.shown
                .cli_error
                .as_ref()
                .map(|error| self.no(error.clone())),
        );
        let mut on = vec![
            Button::new(self.sub("use"), t.use_it)
                .busy(self.shown.cli_busy)
                .on_click(self.press(Rc::new(|model| model.take_cli())))
                .into_any_element(),
        ];
        on.extend(self.another());
        parts.push(self.primary("on", on));
        parts
    }

    fn server(&self, way: &Way, site: bool) -> Vec<AnyElement> {
        let t = text();
        let service = service_name(self.shown.service);
        let typed = self.shown.typed.clone();
        let found = self.shown.found.as_ref();
        let host = host_of(found.map_or(typed.as_str(), |found| &found.web_url));
        let (setting, sending) = (self.model.clone(), self.model.clone());
        let mut parts = vec![
            ConnectField::new(
                self.sub("address"),
                if site { t.site_address } else { t.address },
                typed.clone(),
            )
            .kind(ConnectFieldType::Url)
            .placeholder(if site {
                t.site_placeholder
            } else {
                t.address_placeholder
            })
            .focus(typed.is_empty())
            .on_change(move |typed, _, _| setting.set_address(typed))
            .on_submit(move |_, _| sending.confirm_address())
            .into_any_element(),
        ];
        if self.shown.finding {
            parts.push(
                self.actions("asking")
                    .align(ConnectAlign::Start)
                    .child(self.waiting(t.asking(&host)))
                    .into_any_element(),
            );
        } else if let Some(found) = found {
            parts.push(match found.product {
                Some(product) => {
                    let mut said = t.answers(answers_as(product), &host);
                    if let WayKind::Server(Some(place)) = &way.kind
                        && let Some(remote) = &place.remote
                        && host_of(&place.web_url) == host
                    {
                        said.push_str(&t.from_remote(&place.project, remote));
                    }
                    ConnectFound::new(self.sub("found"), said).into_any_element()
                }
                None => self.no(match found.reason {
                    Some(FoundServerReason::Invalid) => t.not_an_address.to_owned(),
                    Some(FoundServerReason::Unreachable) => t.nothing_at(&host),
                    _ if site => t.not_site(&host),
                    _ => t.not_service(&host, service),
                }),
            });
        }
        let mut on = vec![self.button(
            "confirm",
            if site { t.r#continue } else { t.make_token },
            Rc::new(|model| model.confirm_address()),
        )];
        let hosted = self
            .shown
            .ways
            .iter()
            .find(|way| matches!(way.kind, WayKind::Token | WayKind::Browser))
            .filter(|_| !site);
        if let Some((hosted, url)) = hosted.and_then(|way| Some((way, way.web_url.as_ref()?))) {
            let id = hosted.id.clone();
            on.push(self.link(
                "instead",
                t.instead(&host_of(url)),
                Rc::new(move |model| model.choose(&id)),
            ));
        }
        parts.push(self.primary("on", on));
        parts
    }

    fn key(&self) -> Vec<AnyElement> {
        let t = text();
        let (setting, sending) = (self.model.clone(), self.model.clone());
        let mut field = ConnectField::new(self.sub("key"), t.key_field, self.shown.key.clone())
            .submit(t.r#continue)
            .mono(true)
            .placeholder(t.key_placeholder)
            .on_change(move |key, _, _| setting.set_key(key))
            .on_submit(move |_, _| sending.confirm_key());
        if let Some(error) = &self.shown.key_error {
            field = field.error(error.clone());
        }
        let mut parts: Vec<AnyElement> =
            self.page(t.open_power_ups.to_owned()).into_iter().collect();
        parts.push(self.plain_steps(t.trello_key_steps));
        parts.push(field.into_any_element());
        parts
    }

    fn allow(&self) -> Vec<AnyElement> {
        let t = text();
        let key = self.shown.key.trim();
        let template = self
            .shown
            .option
            .as_ref()
            .and_then(|option| option.token_help_for_key.as_ref());
        let mut parts = Vec::new();
        if let Some(template) = template {
            // A key is letters and digits (its checks see to it), so it goes in the address as it is.
            let encoded: String = key
                .bytes()
                .map(|byte| {
                    if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                        char::from(byte).to_string()
                    } else {
                        format!("%{byte:02X}")
                    }
                })
                .collect();
            let url = template.replace("{key}", &encoded);
            parts.push(self.primary("allow", vec![self.opens("allow-open", t.open_allow, &url)]));
        }
        parts.push(self.note("made-for", t.made_for_key(&last(key, 4))));
        parts.push(self.plain_steps(t.allow_steps));
        parts.push(self.waits_for_token(self.watched()));
        parts
    }

    /// Making a token, on the service's page.
    fn make(&self, product: Product) -> Vec<AnyElement> {
        let t = text();
        let host = host_of(&self.web_url());
        let watched = self.watched();
        let mut parts: Vec<AnyElement> = Vec::new();
        let page = |label: String| self.page(label);
        match product {
            Product::Github => {
                let here = self.places(product);
                let hosted = host == "github.com";
                parts.extend(page(t.open(if hosted { "GitHub" } else { &host })));
                parts.push(self.note(
                    "filled",
                    if hosted {
                        t.github_filled(owner_of(&here).as_deref())
                    } else {
                        t.classic_filled.to_owned()
                    },
                ));
                if hosted {
                    let rows = t
                        .github_permissions
                        .iter()
                        .map(|one| ConnectPermission {
                            name: one.name.into(),
                            level: Some(one.level.into()),
                            why: Some(one.why.into()),
                        })
                        .collect();
                    parts.push(
                        ConnectPerms::new(self.sub("perms"), rows)
                            .fold(true)
                            .into_any_element(),
                    );
                    let paths = repositories_in(&here);
                    let named = refs(&paths);
                    parts.push(self.steps(steps_of(
                        t.github_steps((!here.is_empty()).then_some(named.as_slice()), |line| {
                            self.picking(&paths, line)
                        }),
                    )));
                } else {
                    parts.push(self.plain_steps(t.classic_steps));
                }
                parts.push(self.waits_for_token(watched));
            }
            Product::Gitlab => {
                parts.extend(page(t.open(&host)));
                parts.push(self.note("filled", t.gitlab_filled));
                parts.push(self.plain_steps(t.gitlab_steps));
                parts.push(self.waits_for_token(watched));
            }
            Product::BitbucketCloud => {
                parts.extend(page(t.open_atlassian.to_owned()));
                parts.push(self.plain_steps(t.bitbucket_steps));
                let why = &t.bitbucket_why;
                let rows = [
                    ("read:user:bitbucket", Some(why.who)),
                    ("read:workspace:bitbucket", Some(why.write)),
                    ("read:repository:bitbucket", None),
                    ("write:repository:bitbucket", Some(why.push)),
                    ("read:pullrequest:bitbucket", None),
                    ("write:pullrequest:bitbucket", Some(why.pull_requests)),
                    ("read:pipeline:bitbucket", Some(why.pipelines)),
                ]
                .into_iter()
                .map(|(name, why)| ConnectPermission {
                    name: name.into(),
                    level: None,
                    why: why.map(Into::into),
                })
                .collect();
                parts.push(
                    ConnectPerms::new(self.sub("perms"), rows)
                        .text(ConnectPermsText {
                            title: Some(t.scopes_to_tick.into()),
                        })
                        .into_any_element(),
                );
                parts.push(self.waits_for_token(watched));
            }
            Product::BitbucketDc => {
                parts.extend(page(t.open_access_tokens(&host)));
                parts.push(self.plain_steps(t.bitbucket_server_steps));
                parts.push(self.waits_for_token(false));
            }
            Product::JiraCloud => {
                parts.extend(page(t.open_atlassian.to_owned()));
                parts.push(self.plain_steps(t.jira_steps));
                parts.push(self.waits_for_token(watched));
            }
            Product::JiraDc => {
                parts.extend(page(t.open(&host)));
                parts.push(self.plain_steps(t.jira_server_steps));
                parts.push(self.waits_for_token(false));
            }
            Product::Linear => {
                parts.extend(page(t.open_linear.to_owned()));
                parts.push(self.plain_steps(t.linear_steps));
                parts.push(self.waits_for_token(watched));
            }
            Product::Clickup => {
                parts.extend(page(t.open_click_up.to_owned()));
                parts.push(self.plain_steps(t.clickup_steps));
                parts.push(self.waits_for_token(watched));
            }
            Product::Trello => {}
        }
        parts
    }

    fn paste(&self, product: Product) -> Vec<AnyElement> {
        let t = text();
        let shown = self.shown;
        let service = service_name(shown.service);
        let wants_email = matches!(product, Product::BitbucketCloud | Product::JiraCloud)
            && shown.again.is_none();
        let mut parts = Vec::new();
        if wants_email {
            let (setting, sending) = (self.model.clone(), self.model.clone());
            let mut field = ConnectField::new(self.sub("email"), t.email, shown.email.clone())
                .kind(ConnectFieldType::Email)
                .on_change(move |email, _, _| setting.set_email(email))
                .on_submit(move |_, _| sending.submit_token());
            let known = shown.guide.as_ref().and_then(|guide| guide.email.as_ref());
            if let Some(known) = known.filter(|known| known.address == shown.email) {
                field = field.hint(t.email_from(known.project.as_deref()));
            }
            if let Some(error) = &shown.email_error {
                field = field.error(error.clone());
            }
            parts.push(field.into_any_element());
        }
        if let Some(clip) = &shown.clip {
            let taking = self.model.clone();
            parts.push(
                ConnectClip::new(
                    self.sub("clip"),
                    t.looks_like(service, product_id(product)),
                    token_shown(clip),
                )
                .busy(shown.saving)
                .on_use(move |_, _| taking.take_clip())
                .into_any_element(),
            );
        }
        let (setting, sending) = (self.model.clone(), self.model.clone());
        let mut field = ConnectField::new(
            self.sub("token-field"),
            if shown.clip.is_none() {
                t.paste_it
            } else {
                t.or_paste
            },
            shown.token.clone(),
        )
        .kind(ConnectFieldType::Password)
        .mono(true)
        .submit(t.check)
        .busy(shown.saving)
        .focus(shown.clip.is_none() && !wants_email)
        .on_change(move |token, _, _| setting.set_token(token))
        .on_submit(move |_, _| sending.submit_token());
        let begins = match product {
            Product::Github => Some("github_pat_…"),
            Product::Gitlab => Some("glpat-…"),
            Product::BitbucketCloud | Product::JiraCloud => Some("ATATT…"),
            Product::Linear => Some("lin_api_…"),
            Product::Trello => Some("ATTA…"),
            Product::Clickup => Some("pk_…"),
            Product::BitbucketDc | Product::JiraDc => None,
        };
        if let Some(begins) = begins {
            field = field.placeholder(begins);
        }
        if let Some(error) = &shown.token_error {
            field = field.error(error.clone());
        }
        parts.push(field.into_any_element());
        parts.push(self.note("kept", t.kept_token(self.home)));
        parts
    }

    /// What the connection can do, and what puts right the first thing it can't.
    fn check(&self, way: &Way, product: Product) -> Vec<AnyElement> {
        let t = text();
        let shown = self.shown;
        let service = service_name(shown.service);
        let items = check_lines(shown, product)
            .into_iter()
            .map(|line| ConnectCan {
                id: line.id.into(),
                text: line.text.into(),
                state: match line.state {
                    Can::Can => CanState::Can,
                    Can::Cannot => CanState::Cannot,
                    Can::Unknown => CanState::Unknown,
                    Can::Checking => CanState::Checking,
                    Can::Waiting => CanState::Waiting,
                },
                fact: line.fact.map(Into::into),
                why: line.why.map(Into::into),
            })
            .collect();
        let mut parts = vec![
            ConnectChecks::new(self.sub("checks"), t.can_do(service), items).into_any_element(),
        ];
        if shown.refused.is_some() {
            let page = shown
                .instance
                .as_ref()
                .and_then(|instance| instance.token_page.clone());
            let presses = page
                .map(FixPress::Remake)
                .into_iter()
                .chain([FixPress::PasteAnother])
                .map(|press| self.fix_press(press))
                .collect();
            parts.push(self.row("on", presses));
            return parts;
        }
        if let Some(error) = &shown.check_error {
            parts.push(self.no(error.clone()));
            parts.push(self.row(
                "on",
                vec![
                    self.button(
                        "check-again",
                        t.fix.check_again,
                        Rc::new(|model| model.check_again()),
                    ),
                    self.fix_press(FixPress::AsItIs),
                ],
            ));
            return parts;
        }
        let Some(check) = &shown.check else {
            let owner = owner_of(&self.places(product));
            parts.push(self.note("asked", t.asked(service, owner.as_deref())));
            return parts;
        };
        if let Some(no) = first_no(shown) {
            let fix = fix_of(shown, no, product);
            parts.extend(fix.note.map(|note| self.note("fix", note)));
            parts.extend(names(&fix.names).map(IntoElement::into_any_element));
            let presses = fix
                .presses
                .into_iter()
                .map(|press| self.fix_press(press))
                .collect();
            parts.push(self.row("on", presses));
            return parts;
        }
        let expires = &t.expires;
        let expiry = match (&way.kind, &check.expires_at) {
            _ if check.renews => Some(expires.renews(service)),
            (WayKind::Cli(cli), _) => Some(expires.cli(tool_name(cli))),
            (_, Some(at)) => Some(expires.on(&long_date(at))),
            _ if product == Product::Trello => Some(expires.never.to_owned()),
            _ => None,
        };
        parts.extend(expiry.map(|expiry| self.note("expires", expiry)));
        parts.push(self.primary(
            "on",
            vec![self.button("done", t.done, Rc::new(|model| model.done()))],
        ));
        parts
    }

    fn fix_press(&self, press: FixPress) -> AnyElement {
        let t = &text().fix;
        let service = service_name(self.shown.service);
        let makes = |name: &'static str, label: &'static str, url: String| {
            self.leaves(
                name,
                label,
                Rc::new(move |model: &Connect| model.open_and_paste(&url)),
            )
        };
        match press {
            FixPress::Change(url) => self.opens("change", t.change_on(service), &url),
            FixPress::Remake(url) => makes("remake", t.make_new, url),
            FixPress::ClassicToken(url) => makes("classic", t.classic_token, url),
            FixPress::Authorize { owner, url } => {
                self.opens("authorize", t.authorize(&owner), &url)
            }
            FixPress::Fork(url) => self.opens("fork", t.fork, &url),
            FixPress::PasteAnother => self.link(
                "paste-another",
                t.paste_another,
                Rc::new(|model| model.paste_myself()),
            ),
            FixPress::TokenInstead(way) => self.link(
                "token-instead",
                t.token_instead,
                Rc::new(move |model| model.choose(&way)),
            ),
            FixPress::CheckAgain => self.link(
                "check-again",
                t.check_again,
                Rc::new(|model| model.check_again()),
            ),
            FixPress::AsItIs => self.link("as-it-is", t.as_it_is, Rc::new(|model| model.done())),
        }
    }
}
