//! A session's options, as the agent offers them.

use agent_client_protocol_schema::v1::{
    SessionConfigKind, SessionConfigOption, SessionConfigSelectOption, SessionConfigSelectOptions,
};

use super::events::{Choice, ConfigOption, OptionKind, OptionValue};
use super::normalize::on_the_wire;

fn choice_of(option: &SessionConfigSelectOption) -> Choice {
    Choice {
        value: option.value.to_string(),
        name: option.name.clone(),
        description: option.description.clone(),
    }
}

/// Every value an option allows, flattened out of any groups.
fn choices_of(options: &SessionConfigSelectOptions) -> Vec<Choice> {
    match options {
        SessionConfigSelectOptions::Ungrouped(all) => all.iter().map(choice_of).collect(),
        SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|group| group.options.iter().map(choice_of))
            .collect(),
        _ => Vec::new(),
    }
}

/// A session's options as Althar has them. One of a kind it doesn't know is left out.
pub fn normalize_options(options: &[SessionConfigOption]) -> Vec<ConfigOption> {
    let made = |option: &SessionConfigOption| {
        let (kind, current_value, choices) = match &option.kind {
            SessionConfigKind::Select(select) => (
                OptionKind::Select,
                OptionValue::Text(select.current_value.to_string()),
                choices_of(&select.options),
            ),
            SessionConfigKind::Boolean(switch) => (
                OptionKind::Boolean,
                OptionValue::Switch(switch.current_value),
                Vec::new(),
            ),
            _ => return None,
        };
        Some(ConfigOption {
            id: option.id.to_string(),
            name: option.name.clone(),
            category: option.category.as_ref().map(on_the_wire),
            kind,
            current_value,
            values: choices.iter().map(|choice| choice.value.clone()).collect(),
            choices,
        })
    };
    options.iter().filter_map(made).collect()
}
