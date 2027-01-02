//! Issues' keys as they are typed (`keyRange`, `keysOf`, packages/runtime/src/connections/issues/issues.ts): one, a run of them
//! (DEV-170..DEV-185, #10..#20) or a list.

use althar_connectors::model::Product;
use althar_connectors::trackers::tracker_capabilities;
use althar_kit::js::{is_space, patterns, trim};

patterns! {
    A_RUN = any_case(r"^\s*(#?)([A-Za-z][A-Za-z0-9]*-)?(\d+)\s*(?:\.\.\.?|–|—|to)\s*#?([A-Za-z][A-Za-z0-9]*-)?(\d+)\s*$");
    /// DEV-12, #12, `owner/repo#12`, a Trello card's short link.
    A_KEY = new(r"^(?:[A-Za-z][A-Za-z0-9]*-\d+|(?:[^\s#]+/[^\s#]+)?#\d+|[A-Za-z0-9]{8})$");
    A_SHORT_LINK = new(r"^[A-Za-z0-9]{8}$");
    IN_A_PROJECT = new(r"^[A-Za-z][A-Za-z0-9]*-\d+$");
}

/// How many issues a run of keys reads at most.
pub const RANGE: usize = 50;

/// A run of keys as typed: DEV-170..DEV-185, DEV-170..185, #10..#20, 10 to 20.
pub fn key_range(typed: &str) -> Option<Vec<String>> {
    let [_, hash, prefix, first, second, last] = A_RUN.exec::<6>(typed)?;
    let prefix = prefix.unwrap_or_default().to_uppercase();
    if second.is_some_and(|second| second.to_uppercase() != prefix) {
        return None;
    }
    let from: u64 = first?.parse().ok()?;
    let to: u64 = last?.parse().ok()?;
    if to < from || to - from >= RANGE as u64 {
        return None;
    }
    let before = match (prefix.as_str(), hash) {
        ("", _) => "#",
        (prefix, _) => prefix,
    };
    Some((from..=to).map(|at| format!("{before}{at}")).collect())
}

/// Keys as typed, runs of them read as their keys; none where any isn't a key, or there are more than a range reads.
pub fn keys_of<'a>(typed: impl IntoIterator<Item = &'a str>) -> Option<Vec<String>> {
    let mut keys: Vec<String> = Vec::new();
    let mut add = |key: String| {
        if !keys.contains(&key) {
            keys.push(key);
        }
    };
    for one in typed {
        if let Some(run) = key_range(one) {
            run.into_iter().for_each(&mut add);
            continue;
        }
        let parts = one.split(|c: char| is_space(c) || c == ',');
        for part in parts.filter(|part| !part.is_empty()) {
            match key_range(part) {
                Some(run) => run.into_iter().for_each(&mut add),
                None if A_KEY.test(part) => add(part.to_owned()),
                None => return None,
            }
        }
    }
    (!keys.is_empty() && keys.len() <= RANGE).then_some(keys)
}

/// Issues as named, by key or link, a run of them read as its keys.
pub fn keys_in<'a>(typed: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let named = typed.into_iter().flat_map(|one| {
        let one_alone = || vec![trim(one).to_owned()];
        key_range(one).unwrap_or_else(one_alone)
    });
    named.filter(|one| !one.is_empty()).collect()
}

/// Whether a tracker's issues are a repository's, on the code host it is: each `owner/repo#12`.
pub fn in_repositories(product: Product) -> bool {
    tracker_capabilities(product).is_some_and(|its| its.repositories)
}

/// The keys of a run or list that a tracker could have: a code host's `#12`, Linear's and Jira's DEV-12, Trello's short links.
pub fn keys_for(product: Product, keys: &[String]) -> Vec<String> {
    let its = |key: &&String| match product {
        product if in_repositories(product) => key.contains('#'),
        Product::Trello => A_SHORT_LINK.test(key),
        _ => IN_A_PROJECT.test(key),
    };
    keys.iter().filter(its).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(typed: &str) -> String {
        key_range(typed).unwrap_or_default().join(" ")
    }

    #[test]
    fn a_run_is_read_as_its_keys() {
        assert_eq!(range("dev-9..DEV-11"), "DEV-9 DEV-10 DEV-11");
        assert_eq!(range(" DEV-9 – 10 "), "DEV-9 DEV-10");
        assert_eq!(range("#10...#11"), "#10 #11");
        assert_eq!(range("10 to 11"), "#10 #11");
        for no in ["DEV-9..OPS-11", "DEV-11..DEV-9", "#1..#51", "DEV-9"] {
            assert_eq!(key_range(no), None, "{no}");
        }
        assert_eq!(key_range("#1..#50").map(|run| run.len()), Some(50));
    }

    #[test]
    fn a_list_is_read_each_once_and_not_at_all_where_one_is_no_key() {
        let keys = |typed: &[&str]| keys_of(typed.iter().copied()).unwrap_or_default().join(" ");
        assert_eq!(keys(&["DEV-1, DEV-4", "DEV-3..DEV-4"]), "DEV-1 DEV-4 DEV-3");
        assert_eq!(
            keys(&["kestrel/api#7 #8 aBcD1234"]),
            "kestrel/api#7 #8 aBcD1234"
        );
        assert_eq!(keys(&["DEV-1, soon"]), "");
        assert_eq!(keys(&["  "]), "");
        assert_eq!(keys(&["#1..#50", "#51"]), "");
    }

    #[test]
    fn each_tracker_is_asked_for_the_keys_it_could_have() {
        let keys = ["DEV-1", "#2", "aBcD1234"].map(str::to_owned);
        assert_eq!(keys_for(Product::Linear, &keys), ["DEV-1"]);
        assert_eq!(keys_for(Product::GitHub, &keys), ["#2"]);
        assert_eq!(keys_for(Product::Trello, &keys), ["aBcD1234"]);
    }
}
