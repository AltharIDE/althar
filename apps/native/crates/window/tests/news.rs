//! Althar's news (`features/news`, tests/renderer/features/news/news.test.tsx): the release this Althar is, read from the
//! notes the site keeps, and its tab: news after an update until it's looked at or the tab closed, and where the person
//! came from.

use althar_window::features::news::notes::{
    Art, Change, ChangeKind, Planned, Release, Stage, also_of, better_of, features_of, lead_of,
    release_for, releases, roadmap, roadmap_of, say_for,
};
use althar_window::features::news::{News, NewsState, news_from};
use althar_window::navigation::tabs::{self, Where};
use althar_window::navigation::{At, Place};
use althar_window::state::Saved;

const STORED: &str = "althar.news";

fn newest() -> &'static Release {
    &releases()[0]
}

fn before() -> &'static Release {
    &releases()[1]
}

fn release(changes: &[(ChangeKind, &str)]) -> Release {
    let change = |(kind, text): &(ChangeKind, &str)| Change {
        kind: *kind,
        text: (*text).to_owned(),
    };
    Release {
        version: "9.9.9".into(),
        date: "2026-01-01".into(),
        title: "A plain release".into(),
        changes: changes.iter().map(change).collect(),
    }
}

use ChangeKind::{Fixed, Improved, New};

#[test]
fn finds_the_release_this_althar_is_or_the_one_before_it_between_releases() {
    assert_eq!(release_for(Some(&newest().version)), (Some(newest()), true));
    let beta = format!("{}-beta.1", before().version);
    assert_eq!(release_for(Some(&beta)).0, Some(before()));
    for version in [Some("999.0.0"), Some("0.0.0"), None] {
        assert_eq!(release_for(version), (Some(newest()), false));
    }
}

#[test]
fn leads_with_the_sites_highlight_or_the_releases_title_and_its_first_new_line() {
    assert!(!lead_of(newest()).title.is_empty());
    let plain = lead_of(&release(&[(
        New,
        "Goals: give a lead a goal. It keeps going.",
    )]));
    assert_eq!(
        (plain.title.as_str(), plain.why.as_str()),
        ("A plain release", "Give a lead a goal.")
    );
    assert!(plain.picture.is_none() && plain.covers.is_empty());
    assert_eq!(lead_of(&release(&[(Fixed, "A fix.")])).why, "");
}

#[test]
fn makes_tiles_of_the_features_the_app_draws_named_and_with_their_way_in() {
    let release = release(&[
        (New, "Your own host: run Althar on a server."),
        (
            New,
            "More agents: connect any coding agent. Althar checks it.",
        ),
        (
            New,
            "Bring in work from Conductor and Orca: their worktrees become tasks.",
        ),
        (Improved, "Goals: not new."),
    ]);
    let features = features_of(&release, &[]);
    let names: Vec<_> = features.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["More agents", "Bring in your work"]);
    assert_eq!(features[0].line, "Connect any coding agent.");
    assert_eq!(features[0].art, Some(Art::Agents));
    assert_eq!(features[0].way.as_ref().map(|way| way.1), Some("agents"));
    assert_eq!(features[1].whole, "Their worktrees become tasks.");
}

#[test]
fn makes_tiles_of_the_first_named_features_where_the_app_draws_none_leaving_out_what_the_lead_covers()
 {
    let lines: Vec<String> = (0..8).map(|i| format!("Feature {i}: does {i}.")).collect();
    let mut changes: Vec<_> = lines.iter().map(|line| (New, line.as_str())).collect();
    changes.push((New, "No name here."));
    let features = features_of(&release(&changes), &[0]);
    let names: Vec<_> = features.iter().map(|one| one.name.as_str()).collect();
    let expected = [
        "Feature 1",
        "Feature 2",
        "Feature 3",
        "Feature 4",
        "Feature 5",
        "Feature 6",
    ];
    assert_eq!(names, expected);
    assert_eq!(features[0].art, None);
}

#[test]
fn lists_the_rest_of_whats_new_where_nothing_of_it_is_drawn_or_named_past_what_the_lead_covers() {
    let lines = release(&[
        (New, "Undo from here. Files and all."),
        (New, "Markdown files open rendered. With what changed."),
        (Fixed, "A fix."),
    ]);
    assert!(features_of(&lines, &[0]).is_empty());
    assert_eq!(also_of(&lines, &[0]), ["Markdown files open rendered."]);
    // Fewer named ones than a row of tiles read better as lines too.
    let two = release(&[
        (New, "Steer or queue: choose what a message does."),
        (New, "Merge without queue, where GitHub lets you."),
    ]);
    assert!(features_of(&two, &[]).is_empty());
    let expected = [
        "Steer or queue: Choose what a message does.",
        "Merge without queue, where GitHub lets you.",
    ];
    assert_eq!(also_of(&two, &[]), expected);
}

#[test]
fn says_what_feels_better_in_the_first_few_improvements_first_sentences() {
    let lines: Vec<String> = (0..6).map(|i| format!("Better {i}. And more.")).collect();
    let changes: Vec<_> = lines.iter().map(|line| (Improved, line.as_str())).collect();
    let better = better_of(&release(&changes));
    assert_eq!(better, ["Better 0.", "Better 1.", "Better 2.", "Better 3."]);
}

#[test]
fn puts_whats_being_built_first_then_next_and_later_each_with_its_picture_and_where_to_say_what_youd_need()
 {
    let planned = |stage, title: &str| Planned {
        stage,
        title: title.into(),
        detail: "It.".into(),
    };
    let items = roadmap_of(&[
        planned(Stage::Later, "Teams, in the cloud"),
        planned(Stage::Now, "Mobile app"),
        planned(Stage::Next, "Something undrawn"),
    ]);
    let stages: Vec<_> = items.iter().map(|one| one.stage).collect();
    assert_eq!(stages, [Stage::Now, Stage::Next, Stage::Later]);
    assert_eq!(items[0].picture, Some("phone"));
    assert_eq!(items[0].say, say_for("Mobile app"));
    assert_eq!(items[1].picture, None);
    let address =
        "https://github.com/AltharIDE/althar/issues/new?title=Teams%2C%20in%20the%20cloud%3A%20";
    assert_eq!(say_for("Teams, in the cloud"), address);
    assert!(!roadmap().is_empty());
}

#[test]
fn reads_what_it_kept_and_nothing_of_what_it_cant_read() {
    for unread in [
        None,
        Some("not json"),
        Some("7"),
        Some(r#"{"seen":9,"from":"","closed":"yes"}"#),
    ] {
        assert_eq!(news_from(unread), NewsState::default());
    }
    let whole = news_from(Some(r#"{"seen":"0.9.0","from":"0.8.0","closed":true}"#));
    assert_eq!(whole, kept(Some("0.9.0"), Some("0.8.0"), true));
}

#[test]
fn is_the_windows_own_place() {
    for address in ["#/althar", "#/althar/"] {
        let place = Place::parse(address).unwrap();
        assert_eq!(place.at, At::Althar);
        assert_eq!(tabs::where_of(&place.at), Where::Althar);
    }
}

fn kept(seen: Option<&str>, from: Option<&str>, closed: bool) -> NewsState {
    NewsState {
        seen: seen.map(str::to_owned),
        from: from.map(str::to_owned),
        closed,
    }
}

/// The news on a version of Althar, with what its tab kept.
fn on(version: &str, was: Option<NewsState>) -> News {
    let saved = Saved::in_memory();
    if let Some(was) = was {
        saved.set_json(STORED, &was);
    }
    News::new(saved, Some(version.to_owned()))
}

#[test]
fn has_a_dot_after_an_update_until_its_looked_at_and_says_where_the_person_came_from() {
    let (now, was) = (newest().version.as_str(), before().version.as_str());
    let news = on(now, Some(kept(Some(was), None, false)));
    assert!(news.unseen() && news.tab());
    news.look();
    assert!(!news.unseen());
    assert_eq!(news.from().as_deref(), Some(was));
    assert_eq!(news.kept(), kept(Some(now), Some(was), false));
}

#[test]
fn has_no_news_on_the_first_launch_with_it_what_runs_is_whats_been_seen() {
    let news = on(&newest().version, None);
    assert!(news.tab() && !news.unseen());
    assert_eq!(news.kept(), kept(Some(&newest().version), None, false));
}

#[test]
fn has_no_news_where_this_althar_has_no_notes_of_its_own() {
    let news = on("999.0.0", Some(kept(Some(&newest().version), None, false)));
    assert!(news.tab() && !news.unseen());
}

#[test]
fn closes_until_the_next_update_brings_news_and_its_news_goes_with_it() {
    let (now, was) = (newest().version.as_str(), before().version.as_str());
    let news = on(now, Some(kept(Some(now), Some(was), false)));
    news.close();
    assert!(!news.tab());
    assert_eq!(news.kept(), kept(Some(now), Some(was), true));
    // Opened again, as from the quick settings' version line.
    news.look();
    assert!(news.tab() && !news.kept().closed);
}

#[test]
fn comes_back_with_its_dot_when_an_update_brings_news_and_closing_it_then_is_looking_at_it() {
    let (now, was) = (newest().version.as_str(), before().version.as_str());
    let news = on(now, Some(kept(Some(was), None, true)));
    assert!(news.unseen() && news.tab());
    news.close();
    assert_eq!(news.kept(), kept(Some(now), Some(was), true));
}
