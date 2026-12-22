//! The tour's pages on the card: what the workspace is, set out as a spec, each figure landing in turn and then standing
//! still; and what work there has, a row each.

use althar_kit::{
    css::{El, el},
    foundations::{Icon, IconName},
    primitives::HeadingLevel,
};
use althar_words::types::WorkspaceWelcomeText;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ElementId, InteractiveElement as _, Role, SharedString, StatefulInteractiveElement as _, div,
};

use super::{NeedState, STYLES, WelcomeNeed, WorkspaceWelcome, fix, letters};
use crate::whats_new::{heading, listed, sub};

const GIB: f64 = 1024. * 1024. * 1024.;
const GB: f64 = 1e9;

/// A disk's size: in gigabytes, or in terabytes from a thousand.
pub(super) fn size_of(bytes: f64, t: &WorkspaceWelcomeText) -> String {
    let gb = (bytes / GB).round();
    if gb < 1000. {
        return gb.to_string();
    }
    let said = if gb >= 10_000. {
        format!("{:.0}", gb / 1000.)
    } else {
        format!("{:.1}", gb / 1000.)
    };
    t.terabytes(said.strip_suffix(".0").unwrap_or(&said))
}

impl WorkspaceWelcome {
    /// The first page.
    pub(super) fn facts(&self, t: &WorkspaceWelcomeText) -> El {
        let p = &self.props;
        let machine = p.machine.as_ref();
        let disk = machine.and_then(|machine| machine.disk);
        let whole = |value: Option<f64>| value.map_or(t.unknown.clone(), |value| value.to_string());
        let figures = [
            (
                &t.cores,
                whole(machine.map(|one| f64::from(one.cores))),
                None,
            ),
            (
                &t.memory,
                whole(machine.map(|one| (one.memory / GIB).round())),
                Some(t.gb.clone()),
            ),
            (
                &t.free,
                whole(disk.map(|disk| (disk.free / GB).round())),
                disk.map(|disk| t.of(&size_of(disk.size, t))),
            ),
        ];
        let title: SharedString = t.this_is(&p.name).into();
        let hello = el(&STYLES, "display")
            .class(&STYLES, "title")
            .class(&STYLES, "hello")
            .tag("h1")
            .on(div()
                .id(sub(&self.id, "title"))
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(title))
            .observed()
            .child(El::new().tag("span").text(t.this_is("")))
            .child(letters(&p.name));
        let figures = figures
            .into_iter()
            .enumerate()
            .map(|(i, (what, value, unit))| {
                el(&STYLES, "figure")
                    .style("--i", i.to_string())
                    .child(El::new().tag("dt").text(what.clone()))
                    .child(
                        El::new()
                            .tag("dd")
                            .child(El::new().tag("b").text(value))
                            .when_some(unit, |figure, unit| {
                                figure.child(El::new().tag("small").text(unit))
                            }),
                    )
            });
        let said = |words: SharedString| El::new().tag("span").text(words);
        let agents = (p.needs.iter().flatten())
            .filter(|one| one.ready() && one.brand.is_some())
            .map(|one| {
                let says = match &one.note {
                    None => one.name.to_string(),
                    Some(note) => format!("{} {note}", one.name),
                };
                El::new()
                    .tag("span")
                    .attr("data-ready", "true")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Check).size(11.)),
                    )
                    .text(says)
            });
        let git = p.git.as_ref().map(|git| said(format!("git {git}").into()));
        let answering = el(&STYLES, "answering")
            .child(
                el(&STYLES, "words")
                    .child(
                        el(&STYLES, "eyebrow")
                            .tag("span")
                            .child(el(&STYLES, "dot").tag("span").attr("aria-hidden", "true"))
                            .text(p.at.clone()),
                    )
                    .child(hello)
                    .child(el(&STYLES, "line").tag("p").text(t.workspace_line.clone())),
            )
            .child(
                el(&STYLES, "spec")
                    .child(el(&STYLES, "figures").tag("dl").children(figures))
                    .child(
                        el(&STYLES, "tools")
                            .tag("p")
                            .children(machine.map(|one| said(one.system.clone())))
                            .children(git)
                            .children(agents),
                    ),
            );
        el(&STYLES, "body").child(answering)
    }

    /// The second page.
    pub(super) fn what_it_has(
        &self,
        copied: Option<&SharedString>,
        t: &WorkspaceWelcomeText,
    ) -> El {
        let name = &self.props.name;
        let title = heading(
            &STYLES,
            "display",
            sub(&self.id, "title"),
            HeadingLevel::H1,
            t.ready_title(name),
        )
        .class(&STYLES, "title");
        el(&STYLES, "body")
            .child(
                el(&STYLES, "words")
                    .child(title)
                    .child(el(&STYLES, "line").tag("p").text(t.ready_line(name))),
            )
            .child(el(&STYLES, "scene").child(self.needs(copied, t)))
    }

    /// What work on the workspace needs, a row each: ready with a tick, or the one thing that makes it so.
    fn needs(&self, copied: Option<&SharedString>, t: &WorkspaceWelcomeText) -> El {
        let list = el(&STYLES, "needs")
            .tag("ul")
            .on(div()
                .id(sub(&self.id, "needs"))
                .role(Role::List)
                .aria_label(t.ready_label(&self.props.name)))
            .observed();
        let Some(needs) = &self.props.needs else {
            let checking = listed(el(&STYLES, "checking"), sub(&self.id, "checking"), "li")
                .text(t.checking.clone());
            return list.child(checking);
        };
        let rows = (needs.iter())
            .filter(|need| need.state != NeedState::Connect || self.does.connect.is_some())
            .enumerate()
            .map(|(i, need)| self.need(i, need, copied, t));
        list.children(rows)
    }

    fn need(
        &self,
        i: usize,
        need: &WelcomeNeed,
        copied: Option<&SharedString>,
        t: &WorkspaceWelcomeText,
    ) -> El {
        let note = el(&STYLES, "needNote").tag("span");
        let note = match &need.state {
            NeedState::SignedOut { command } if self.does.sign_in.is_none() => note
                .attr("data-code", "true")
                .child(
                    el(&STYLES, "needState")
                        .tag("span")
                        .text(t.signed_out.clone()),
                )
                .child(El::new().tag("code").text(command.clone())),
            _ => match need.said(t) {
                Some(said) => note.text(said),
                None => note,
            },
        };
        let end = el(&STYLES, "needEnd").tag("span");
        let end = if need.ready() {
            end.child(
                el(&STYLES, "needTick")
                    .tag("svg")
                    .styling(Icon::new(IconName::Check).size(14.)),
            )
        } else {
            let fixed = fix(&self.id, &self.props.name, need, copied, &self.does, t);
            end.when_some(fixed, El::element)
        };
        let id = ElementId::from((self.id.clone(), format!("need-{}", need.id)));
        listed(El::new(), id, "li")
            .attr("data-state", need.state_name())
            .style("--i", i.to_string())
            .child(el(&STYLES, "needMark").tag("span").child(need.mark(16.)))
            .child(el(&STYLES, "needName").tag("span").text(need.name.clone()))
            .child(note)
            .child(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_a_disks_size_in_gigabytes_then_in_terabytes() {
        let t = super::super::text();
        assert_eq!(size_of(512e9, &t), "512");
        assert_eq!(size_of(1e12, &t), t.terabytes("1"));
        assert_eq!(size_of(1.92e12, &t), t.terabytes("1.9"));
        assert_eq!(size_of(12.4e12, &t), t.terabytes("12"));
    }
}
