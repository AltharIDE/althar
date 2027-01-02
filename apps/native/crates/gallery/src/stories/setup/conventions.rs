//! `setup/Conventions`: `NamingRule` and `TemplateSources`.

use althar_kit_setup::{
    NamingRule, NamingRuleText, RepositoryNaming, RepositoryTemplate, TemplateSources,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Conventions/Conventions.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "NamingRule", naming_rule);
    registry.component(MODULE, "TemplateSources", template_sources);
    registry.story("setup-namingrule--typing", typing);
}

/// `Typing`: the rule over a value it keeps, as the story's `render` does with `useState`.
fn typing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let value = window.use_keyed_state((props.id(), "value"), cx, |_, _| None::<SharedString>);
    let mut rule = NamingRule::new(
        props.id(),
        value.read(cx).clone(),
        example_of,
        props.text("fallback"),
        props
            .get::<Vec<RepositoryNaming>>("repositories")
            .unwrap_or_default(),
    );
    let on = props.handler("onChange");
    rule = rule.on_change(move |pattern, _, cx| {
        if let Some(on) = &on {
            // One argument, a pattern or null: `onChange(null)` follows the repository again.
            on.call((pattern.as_ref().map(|p| p.to_string()),));
        }
        value.update(cx, |value, cx| {
            *value = pattern;
            cx.notify();
        });
    });
    if let Some(field) = props
        .at("text")
        .and_then(|text| text.get::<SharedString>("field"))
    {
        rule = rule.text(NamingRuleText { field: Some(field) });
    }
    rule.into_any_element()
}

/// The stories' `exampleOf`: what a branch pattern makes for an example task.
fn example_of(pattern: &str) -> String {
    pattern
        .replace("{key}", "DEV-42")
        .replace("{slug}", "fix-login")
}

fn naming_rule(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut rule = NamingRule::new(
        props.id(),
        props.get::<SharedString>("value"),
        example_of,
        props.text("fallback"),
        props
            .get::<Vec<RepositoryNaming>>("repositories")
            .unwrap_or_default(),
    );
    if let Some(error) = props.get::<SharedString>("error") {
        rule = rule.error(error);
    }
    if let Some(on) = props.handler("onChange") {
        rule = rule.on_change(move |pattern, _, _| on.call((pattern.map(|p| p.to_string()),)));
    }
    if let Some(field) = props
        .at("text")
        .and_then(|text| text.get::<SharedString>("field"))
    {
        rule = rule.text(NamingRuleText { field: Some(field) });
    }
    rule.into_any_element()
}

fn template_sources(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    TemplateSources::new(
        props.id(),
        props
            .get::<Vec<RepositoryTemplate>>("repositories")
            .unwrap_or_default(),
    )
    .into_any_element()
}
