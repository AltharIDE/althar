//! What an installation lets go of (apps/host/src/updates/retention.ts): the releases, snapshots and receipts nothing refers to,
//! but for the newest. Only the updater asks, which holds the installation's lock.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use super::store::{forget, ids_in, is_hash, is_identifier, load, read_receipt};
use crate::config::error::Hosted;

/// How many releases and snapshots nothing refers to are kept, and how many receipts.
const KEPT: usize = 3;
const RECEIPTS: usize = 100;

/// All but the newest `kept` of these, each a name and where it is.
fn oldest(
    names: impl Iterator<Item = String>,
    place: impl Fn(&str) -> std::path::PathBuf,
    kept: usize,
) -> Hosted<Vec<String>> {
    let mut all: Vec<(SystemTime, String)> = Vec::new();
    for name in names {
        all.push((fs::symlink_metadata(place(&name))?.modified()?, name));
    }
    all.sort_by(|(a, one), (b, other)| b.cmp(a).then_with(|| one.cmp(other)));
    let past = all.into_iter().skip(kept);
    Ok(past.map(|(_, name)| name).collect())
}

fn names_in(folder: &Path) -> Hosted<Vec<String>> {
    let all = fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
    let names = all.into_iter();
    Ok(names
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect())
}

/// Lets go of what nothing refers to. What a recovery would need is always kept, whatever its age.
pub fn prune(root: &Path) -> Hosted<()> {
    let installation = load(root)?;
    // A loss of power leaves what was being staged. No other downloader has one while this updater holds the lock.
    for name in names_in(root)? {
        if name.strip_prefix(".staging-").is_some_and(is_identifier) {
            fs::remove_dir_all(root.join(name))?;
        }
    }
    let (config, state) = (&installation.config, &installation.state);
    let under_way = state.transaction.as_ref();
    let named = [&state.staged, &state.failed, &state.seen]
        .into_iter()
        .flatten();
    let named = named.chain([&config.bootstrap, &state.current, &state.active]);
    let named = named.chain(
        under_way
            .into_iter()
            .flat_map(|under_way| [&under_way.from, &under_way.to]),
    );
    let mut retained: HashSet<String> = named.cloned().collect();
    let requests: HashSet<String> = ids_in(root, "requests", ".json")?.into_iter().collect();
    for id in &requests {
        retained.extend(read_receipt(root, id)?.release);
    }
    let releases = root.join("releases");
    let unnamed = names_in(&releases)?.into_iter();
    let unnamed = unnamed.filter(|name| is_hash(name) && !retained.contains(name));
    for id in oldest(unnamed, |name| releases.join(name), KEPT)? {
        forget(root, &id)?;
    }
    let is_under_way = |id: &String| under_way.is_some_and(|under_way| under_way.id == *id);
    for (kind, end, kept) in [
        ("snapshots", ".sqlite", KEPT),
        ("receipts", ".json", RECEIPTS),
    ] {
        let place = |id: &str| root.join(kind).join(format!("{id}{end}"));
        let over = ids_in(root, kind, end)?.into_iter();
        let over =
            over.filter(|id| !is_under_way(id) && (kind == "snapshots" || !requests.contains(id)));
        for id in oldest(over, place, kept)? {
            let _ = fs::remove_file(place(&id));
        }
    }
    Ok(())
}
