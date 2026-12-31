//! Althar's quick settings (`features/settings/QuickSettings.tsx`, `QuickCards.tsx`), from the gear at the end of the
//! window's bar, on every screen: only what is changed often. Round switches for keeping this computer awake,
//! notifications, their sound, and how hard it works in the bar; under them, how many agents work at once, on a track of
//! its own. In the foot, which Althar this is, and All settings, which opens the Settings tab; a card's name opens it at
//! that card's section.

use std::cell::Cell;
use std::rc::Rc;

use althar_contract::calls;
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::keys::{chord, keys, mod_key};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{
    AgentsWhy, Button, ButtonSize, IconButton, IconButtonSize, LinkButton, Problem, ProblemSize,
};
use althar_kit_setup::control_center::{
    ControlCenter, ControlGrid, ControlPart, ControlPlace, ControlToggle,
};
use althar_kit_setup::{
    AgentsAtOnce, AgentsAtOnceProps, AppVersion, AppVersionProps, AtOnceMachine, FewerForNow,
};
use althar_words::words;
use gpui_kit::{App, ElementId, ParentElement, SharedString};

use super::cards::{Quick, cards_of, turn};
use super::choices::{Choices, alike};
use super::sections_view::MOST_AT_ONCE;
use crate::features::report::words::About;
use crate::host::Hosted;
use crate::model::State;
use crate::shared::computers::places::PlacesModel;
use crate::shared::window::preferences::PreferencesModel;
use crate::views::live::Redraws;
use crate::views::{Bar, Goes, Going};

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

/// What changed, release by release, on the website.
const CHANGELOG: &str = "https://althar.ai/changelog";

/// What the quick settings are drawn from.
pub struct QuickSettings {
    pub open: State<bool>,
    /// Has what it hangs from drawn again as it opens or shuts.
    pub redraws: Redraws,
    /// It was left for the Settings tab or a dialog, which has the focus then: the gear doesn't take it back.
    pub left: Rc<Cell<bool>>,
    pub preferences: PreferencesModel,
    pub choices: Rc<Choices>,
    pub places: Rc<PlacesModel>,
    pub host: Hosted,
    pub goes: Goes,
}

/// Opens the settings, on a section or the one their tab was last on.
pub type OnSection<S> = Rc<dyn Fn(S, &mut App)>;

/// The cards, `columns` of the grid wide: two to a row, or one under another down the side.
pub fn quick_cards(
    model: &PreferencesModel,
    host: &Hosted,
    side: bool,
    on_section: OnSection<&'static str>,
) -> ControlGrid {
    let mut cards = ControlGrid::new()
        .row(28.)
        .columns(if side { 2 } else { 4 });
    for (i, card) in (0u32..).zip(cards_of(&model.now())) {
        let row = if side { 1 + i * 2 } else { 1 + i / 2 * 2 };
        let (turning, host, opens) = (model.clone(), host.clone(), on_section.clone());
        let (quick, section) = (card.quick, card.section);
        cards = cards.child(
            ControlToggle::new(
                (ElementId::from("card"), card.key),
                card.title,
                card.on,
                Icon::new(match quick {
                    Quick::Awake => IconName::Cup,
                    Quick::Notify => IconName::Bell,
                    Quick::Sound => IconName::Sound,
                    Quick::Load => IconName::Load,
                })
                .size(16.),
            )
            .opens_name(format!("{} {}", card.title, card.line))
            .line(SharedString::from(card.line))
            .place(Some(ControlPlace {
                column: if side || i % 2 == 0 { (1, 3) } else { (3, 5) },
                row: Some((row, row + 2)),
            }))
            .on_change(move |on, _, _| {
                turn(&turning, quick, on, &host.sounds(), host.platform());
            })
            .on_open(move |_, _, cx| opens(section, cx)),
        );
    }
    cards
}

fn failed(id: &'static str) -> El {
    el(&STYLES, "failed")
        .element(Problem::new(id, words().app.settings.setting.failed).size(ProblemSize::Small))
}

/// The gear, and its panel. `version` is Althar's own, once it is known.
pub fn quick_settings(quick: &QuickSettings, version: Option<String>) -> ControlCenter {
    let t = &words().app.settings.setting;
    // Leaving for the Settings tab closes the panel.
    let (opened, goes, left) = (quick.open.clone(), quick.goes.clone(), quick.left.clone());
    let redraws = quick.redraws.clone();
    let settings: OnSection<Option<&'static str>> = Rc::new(move |section, cx| {
        left.set(true);
        opened.set(false);
        redraws(cx);
        goes.tell(Going::OpenSettings(section.map(str::to_owned)), cx);
    });
    let sections = settings.clone();
    let mut sheet = el(&STYLES, "quick").element(quick_cards(
        &quick.preferences,
        &quick.host,
        false,
        Rc::new(move |section, cx| sections(Some(section), cx)),
    ));
    if quick.preferences.failed() {
        sheet = sheet.child(failed("preferences-failed"));
    }
    if let Some(kept) = quick.choices.settings() {
        let at_once = &kept.agents_at_once;
        let count = |count| -> u32 { alike(&count).unwrap_or(1) };
        let choices = quick.choices.clone();
        let fewer = quick.places.places().and_then(|places| {
            let why = match places.why.as_ref()?.as_str() {
                "memory" => AgentsWhy::Memory,
                _ => AgentsWhy::Cpu,
            };
            (places.at_once < places.configured).then(|| FewerForNow {
                at_once: u32::try_from(places.at_once).unwrap_or_default(),
                why,
            })
        });
        let slider = AgentsAtOnce::new(
            "at-once",
            AgentsAtOnceProps {
                count: count(at_once.count),
                own: Some(at_once.own.is_some()),
                machine: AtOnceMachine {
                    count: count(at_once.machine.count),
                    memory: at_once.machine.memory as f64,
                    cores: at_once.machine.cores as f64,
                },
                most: MOST_AT_ONCE,
                fewer,
                compact: true,
                disabled: !quick.choices.takes::<calls::SetAgentsAtOnce>(),
            },
        )
        .on_change(move |count, _, _| choices.set_at_once(count));
        let mut part = ControlPart::sheet().child(slider);
        if quick.choices.at_once.failed() {
            part = part.child(failed("at-once-failed"));
        }
        sheet = sheet.element(part);
    }
    let mut start = ControlPart::foot_start();
    if let Some(version) = version {
        let (opened, goes, left) = (quick.open.clone(), quick.goes.clone(), quick.left.clone());
        let redraws = quick.redraws.clone();
        start = start.child(
            AppVersion::new(
                "version",
                AppVersionProps {
                    version: version.into(),
                    notes: Some(CHANGELOG.into()),
                },
            )
            // What's new is Althar's own page, in the window; leaving for it closes the panel.
            .on_notes(move |_, cx| {
                left.set(true);
                opened.set(false);
                redraws(cx);
                goes.tell(Going::Bar(Bar::Althar), cx);
            }),
        );
    }
    let (closes, reports, away) = (quick.open.clone(), quick.goes.clone(), quick.left.clone());
    let redraws = quick.redraws.clone();
    start = start.child(
        LinkButton::new("report", t.report).on_click(move |_, _, cx| {
            // The panel closes, and the dialog opens over the window.
            away.set(true);
            closes.set(false);
            redraws(cx);
            reports.tell(Going::Report(About::Asked), cx);
        }),
    );
    let (opens, left, leaving) = (quick.open.clone(), quick.left.clone(), quick.left.clone());
    let redraws = quick.redraws.clone();
    ControlCenter::new(
        "quick-settings",
        IconButton::new("gear", IconName::Gear, t.gear)
            .kbd(mod_key(","))
            .size(IconButtonSize::Small),
    )
    .label(t.quick)
    .open(*quick.open.get())
    .return_focus(move |_| !leaving.get())
    .on_open_change(move |open, _, cx| {
        left.set(false);
        opens.set(open);
        redraws(cx);
    })
    .child(sheet)
    .child(
        ControlPart::foot().child(start).child(
            Button::new("all-settings", t.all)
                .size(ButtonSize::Small)
                .icon(IconName::Gear)
                .kbd(chord(&[keys().r#mod, keys().shift, ","]))
                .on_click(move |_, _, cx| settings(None, cx)),
        ),
    )
}
