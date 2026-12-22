//! A tool's tile as the kit draws it (what `features/elsewhere/tiles.tsx` makes of what was found, `tiles`).

use althar_contract::OtherTool;
use althar_kit::css::El;
use althar_kit::foundations::brands::Brand;
use althar_kit::foundations::{Icon, IconName};
use althar_kit_setup::{Bit, OtherToolGroup, OtherToolItem, OtherToolTile, Said};
use gpui_kit::IntoElement as _;

use super::tiles::{Fact, Place, Tile};

/// A tool's mark; none for one with no brand of its own.
fn brand_of(tool: &OtherTool) -> Option<Brand> {
    Some(match tool {
        OtherTool::Conductor => Brand::Conductor,
        OtherTool::Orca => Brand::Orca,
        OtherTool::TThreeCode => Brand::T3Code,
        OtherTool::Paradev => Brand::Paradev,
        OtherTool::Cursor => Brand::Cursor,
        OtherTool::Codex => Brand::Codex,
        OtherTool::ClaudeCode => Brand::ClaudeCode,
        OtherTool::Hand => return None,
    })
}

fn with_icon(icon: IconName, words: String) -> Said {
    Said::Line(vec![
        Bit::Inline(Icon::new(icon).size(12.).into_any_element()),
        Bit::Words(words.into()),
    ])
}

fn fact(fact: Fact) -> Said {
    match fact {
        Fact::Text(words) => words.into(),
        Fact::PullRequest(number) => with_icon(IconName::Pr, format!("#{number}")),
        Fact::Unpushed(words) => with_icon(IconName::Up, words),
    }
}

fn code(words: String) -> El {
    El::new().tag("code").text(words)
}

fn place(place: Place) -> Option<Said> {
    match place {
        Place::Worktree {
            branch,
            folder,
            path,
        } => Some(Said::Line(vec![
            Bit::Span(Box::new(code(branch))),
            Bit::Span(Box::new(code(folder).attr("title", path))),
        ])),
        Place::Code(words) => Some(Said::Line(vec![Bit::Span(Box::new(code(words)))])),
        Place::Text(words) if words.is_empty() => None,
        Place::Text(words) => Some(words.into()),
    }
}

/// What a screen reader hears of an item's line and facts.
fn heard(place: &Place, facts: &[Fact]) -> String {
    let mut said = Vec::new();
    match place {
        Place::Worktree { branch, folder, .. } => said.extend([branch.clone(), folder.clone()]),
        Place::Code(words) | Place::Text(words) => said.push(words.clone()),
    }
    said.extend(facts.iter().map(|fact| match fact {
        Fact::PullRequest(number) => format!("#{number}"),
        Fact::Text(words) | Fact::Unpushed(words) => words.clone(),
    }));
    said.retain(|one| !one.is_empty());
    said.join(" ")
}

pub fn tile_of(tile: Tile) -> OtherToolTile {
    let id = serde_json::to_value(tile.id)
        .ok()
        .and_then(|id| id.as_str().map(str::to_owned))
        .unwrap_or_default();
    let brand = tile.brand.as_ref().and_then(brand_of);
    OtherToolTile {
        id: id.into(),
        name: tile.name.into(),
        icon: brand.is_none().then_some(IconName::Branch),
        brand,
        size: tile.size.into(),
        fact: tile.fact.map(fact),
        groups: tile
            .groups
            .into_iter()
            .map(|group| OtherToolGroup {
                title: group.title.into(),
                items: group
                    .items
                    .into_iter()
                    .map(|item| OtherToolItem {
                        key: item.key.into(),
                        title: item.title.into(),
                        at: item.at.map(Into::into),
                        heard: Some(heard(&item.place, &item.facts).into()),
                        place: place(item.place),
                        facts: item.facts.into_iter().map(fact).collect(),
                        brand: item.brand.as_ref().and_then(brand_of),
                    })
                    .collect(),
            })
            .collect(),
    }
}
