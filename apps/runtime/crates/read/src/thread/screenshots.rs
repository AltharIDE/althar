//! A task's visual collection (packages/contracts/src/pictures/screenshots.ts): each report of its lead's changes the
//! views it names and leaves the rest. A report from before that replays the selection it was made with, so a direction
//! dropped then doesn't come back. A shot, a picture and an update are the contract's, as JSON.

use althar_kit::js::{self, pattern::patterns};
use serde_json::{Map, Value, json};

use crate::json::{is_true, text, text_or_none};

/// What follows a view's name in the key of its before.
pub const BEFORE: &str = ":before";

patterns! {
    /// A name a caption starts with: A1, Z.
    NAMED = new(r"^([A-Z])(\d*)");
    /// What a file's name is made without.
    NOT_NAMED = new(r"[^0-9A-Za-z_.\-]+");
}

/// What a lead's report says of its pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub id: String,
    pub sequence: i64,
    pub created_at: String,
    pub evidence: Vec<Value>,
    pub kept_views: Vec<String>,
    /// What it changes of the collection; null from before a report said.
    pub gallery: Value,
}

/// A task whose pictures are of a change: its options aren't of it, nor is what came before it became one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Of {
    pub change: bool,
    pub since: Option<String>,
}

/// A picture's name, from its caption, where it has one: a later picture of the same name is the same view taken again.
pub(super) fn view_of(caption: &str) -> Option<&str> {
    let [named, _, digits] = NAMED.exec::<3>(caption)?;
    let named = named?;
    let rest = &caption[named.len()..];
    let after = rest.trim_start_matches(js::is_space);
    let marked = after.strip_prefix(['·', ':']);
    let is_named = marked.is_some_and(|after| !after.is_empty())
        || (digits.is_some_and(|digits| !digits.is_empty())
            && after.len() < rest.len()
            && js::length(rest) > 1);
    is_named.then_some(named)
}

/// A view's name from a key, of its picture or of its before.
pub fn view_of_key(key: &str) -> &str {
    key.strip_suffix(BEFORE).unwrap_or(key)
}

/// A picture's view where it has a name: the one its lead gave, else its caption's; a before kept apart.
pub(super) fn view_key(piece: &Value) -> Option<String> {
    let given = text_or_none(piece, "view")
        .map(js::trim)
        .filter(|view| !view.is_empty());
    let named = given.or_else(|| view_of(text(piece, "caption")))?;
    let before = if is_true(piece, "before") { BEFORE } else { "" };
    Some(format!("{named}{before}"))
}

pub(super) fn key(shot: &Value) -> &str {
    text(shot, "key")
}

/// Whether Althar holds the picture.
fn is_usable(shot: &Value) -> bool {
    shot.pointer("/picture/digest")
        .is_some_and(|digest| !digest.is_null())
}

/// Puts a shot in its view's place, or last, as a map keeps it.
fn put(shown: &mut Vec<Value>, shot: Value) {
    match shown.iter_mut().find(|one| key(one) == key(&shot)) {
        Some(place) => *place = shot,
        None => shown.push(shot),
    }
}

fn needs_refresh(mut shot: Value) -> Value {
    shot["needsRefresh"] = true.into();
    shot
}

/// The collection after a report.
pub fn update(previous: Vec<Value>, report: &Report, of: &Of) -> Vec<Value> {
    if of.change
        && of
            .since
            .as_ref()
            .is_some_and(|since| report.created_at < *since)
    {
        return previous;
    }
    let pieces = report.evidence.iter().enumerate().filter(|(_, piece)| {
        piece
            .get("picture")
            .is_some_and(|picture| !picture.is_null())
            && !(of.change && is_true(piece, "option"))
    });
    let shots = pieces.map(|(index, piece)| {
        let id = format!("{}:{index}", report.id);
        json!({
            "key": view_key(piece).unwrap_or_else(|| id.clone()),
            "id": id,
            "caption": text(piece, "caption"),
            "picture": piece["picture"],
            "sequence": report.sequence,
            "reportedAt": report.created_at,
        })
    });
    let shots: Vec<Value> = shots.collect();
    if let Some(gallery) = report.gallery.as_object() {
        return patched(previous, shots, gallery);
    }
    let kept: Vec<&str> = report
        .kept_views
        .iter()
        .map(|view| js::trim(view))
        .collect();
    if shots.is_empty() && kept.is_empty() {
        return previous;
    }
    // Only views taken again leaves the others as they were. A view counts by its name, so a before added to one is a
    // retake of it too.
    let known: Vec<&str> = previous.iter().map(|shot| view_of_key(key(shot))).collect();
    let is_known = |shot: &Value| known.contains(&view_of_key(key(shot)));
    let retaken = !shots.is_empty() && shots.iter().all(is_known);
    let mut shown = previous;
    if !retaken {
        shown.retain(|shot| kept.contains(&view_of_key(key(shot))));
    }
    for shot in shots {
        put(&mut shown, shot);
    }
    shown
}

/// The collection as a report's own update has it.
fn patched(previous: Vec<Value>, shots: Vec<Value>, gallery: &Map<String, Value>) -> Vec<Value> {
    let views = |of: &str| -> Vec<&str> {
        let views = gallery
            .get(of)
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        views.filter_map(Value::as_str).collect()
    };
    // A capture that failed never takes away a usable earlier one, even in a report that replaces them all.
    let replaces = gallery.get("mode").and_then(Value::as_str) == Some("replace")
        && (shots.is_empty() || shots.iter().any(is_usable));
    let mut shown = if replaces {
        Vec::new()
    } else {
        previous.clone()
    };
    let removed = views("remove");
    shown.retain(|shot| !removed.contains(&view_of_key(key(shot))));
    for view in views("invalidate") {
        for shot in shown
            .iter_mut()
            .filter(|shot| view_of_key(key(shot)) == view)
        {
            *shot = needs_refresh(shot.take());
        }
    }
    let (usable, failed): (Vec<Value>, Vec<Value>) = shots.into_iter().partition(is_usable);
    for shot in failed {
        let same = |one: &&Value| key(one) == key(&shot);
        let earlier = shown
            .iter()
            .find(same)
            .or_else(|| previous.iter().find(same));
        let shot = earlier.cloned().unwrap_or(shot);
        put(&mut shown, needs_refresh(shot));
    }
    for shot in usable {
        put(&mut shown, shot);
    }
    shown
}

/// What Althar keeps of the comment that shows a task's screenshots on a pull request, null where a part doesn't read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Posted {
    pub comment_id: Option<String>,
    pub comment_url: Option<String>,
    pub shown: Value,
    pub left_out: Vec<String>,
    pub failed: Option<String>,
}

/// A screenshot as it would go up: one that is kept, of a view not left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posting {
    pub key: String,
    /// Its caption, with what it says of when it was taken.
    pub caption: String,
    pub digest: String,
    pub name: String,
    pub media_type: String,
}

fn extension_of(media_type: &str) -> &'static str {
    match media_type {
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        _ => ".png",
    }
}

/// The screenshots as they are now that go up: those kept, of the views not left out, in Outputs' order.
pub fn posting_of(now: &[Value], left_out: &[String]) -> Vec<Posting> {
    let posted = now.iter().filter_map(|shot| {
        let picture = shot.get("picture")?;
        let digest = text_or_none(picture, "digest")?;
        let of = key(shot);
        if left_out.iter().any(|left| left == of) {
            return None;
        }
        let mut caption = text(shot, "caption").to_owned();
        if is_true(shot, "needsRefresh") {
            caption.push_str(" · Needs a new capture");
        }
        if let Some(at) = text_or_none(shot, "reportedAt") {
            caption.push_str(&format!(" · Reported {at}"));
        }
        let media_type = text(picture, "mediaType");
        let named = || {
            let name = NOT_NAMED.replace_all(of, "-");
            format!("{name}{}", extension_of(media_type))
        };
        Some(Posting {
            key: of.to_owned(),
            caption,
            digest: digest.to_owned(),
            name: text_or_none(picture, "name").map_or_else(named, str::to_owned),
            media_type: media_type.to_owned(),
        })
    });
    posted.collect()
}

/// How many screenshots differ between what would go up and what the comment shows: a view taken again, one new, or one
/// gone. Its order alone isn't a change.
pub fn changed_between(posting: &[Posting], shown: &[&Value]) -> usize {
    // Its latest, should one key be there twice.
    let before = |of: &str| shown.iter().rev().find(|shot| key(shot) == of);
    let differs = posting.iter().filter(|one| {
        before(&one.key).is_none_or(|before| {
            text(before, "url").is_empty()
                || text(before, "digest") != one.digest
                || text(before, "caption") != one.caption
        })
    });
    let gone = (shown.iter()).filter(|shot| !posting.iter().any(|one| one.key == key(shot)));
    differs.count() + gone.count()
}

/// Where a pull request's screenshots stand (`standingOf`, packages/runtime/src/workflow/pullRequests/
/// screenshotsComment.ts): none posted yet, posted as Outputs shows them, or with so many changed since.
pub fn standing_of(now: &[Value], kept: Option<&Posted>, synced: bool) -> Value {
    let left_out: &[String] = kept.map_or(&[], |kept| &kept.left_out);
    let posting = posting_of(now, left_out);
    let posted = kept.filter(|kept| kept.comment_id.is_some());
    let shown: Vec<&Value> = (kept.into_iter())
        .flat_map(|kept| kept.shown.as_array().into_iter().flatten())
        .collect();
    let changed = match posted {
        None => posting.len(),
        Some(_) => changed_between(&posting, &shown),
    };
    let notes = shown.iter().filter(|shot| {
        text(shot, "url").is_empty()
            && (posting.iter())
                .any(|one| one.key == key(shot) && one.digest == text(shot, "digest"))
    });
    let notes = notes.map(|shot| {
        let own = text_or_none(shot, "note").map(str::to_owned);
        own.unwrap_or_else(|| format!("Left out: {}", text(shot, "caption")))
    });
    let notes = notes.collect::<Vec<_>>().join(" ");
    let failed = kept.and_then(|kept| kept.failed.clone());
    // Only the views Outputs still shows: one gone is nothing to leave out.
    let still = left_out
        .iter()
        .filter(|left| now.iter().any(|shot| key(shot) == *left));
    json!({
        "standing": match posted {
            None => "unposted",
            Some(_) if changed == 0 => "posted",
            Some(_) => "changed",
        },
        "changed": changed,
        "synced": synced,
        "leftOut": still.collect::<Vec<_>>(),
        "commentUrl": kept.and_then(|kept| kept.comment_url.as_deref()),
        "failed": failed.or((!notes.is_empty()).then_some(notes)),
    })
}

/// The screenshots a comment shows, as their row keeps them: none of them where one doesn't read.
pub fn shown_in(kept: &str) -> Value {
    let kept = crate::json::parse(kept);
    let reads = |shot: &Value| {
        let said = |key| text_or_none(shot, key).is_some();
        ["key", "caption", "digest", "url"]
            .iter()
            .all(|key| said(key))
            && shot.get("note").is_none_or(Value::is_string)
            && shot
                .get("head")
                .is_some_and(|head| head.is_null() || head.is_string())
    };
    let whole = kept.as_array().is_some_and(|shots| shots.iter().all(reads));
    if whole { kept } else { json!([]) }
}
