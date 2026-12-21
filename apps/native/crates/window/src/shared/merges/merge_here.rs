//! Merging a task's repositories that have no pull request into their default branches on this Mac: what the button
//! says, and what it sends (the renderer's `shared/merges/mergeHere.ts`).

use althar_contract::TaskRepositoryHere;
use althar_words::words;

/// The button's words: the branch it merges into, or each one's where they differ. Beside a pull request, which merges
/// the rest, it names the repositories it merges.
pub fn merge_here_label(here: &[TaskRepositoryHere], beside: bool) -> String {
    let mut branches: Vec<&str> = Vec::new();
    for repository in here {
        if !branches.contains(&repository.branch.as_str()) {
            branches.push(&repository.branch);
        }
    }
    let named: Vec<&str> = if beside {
        here.iter()
            .map(|repository| repository.name.as_str())
            .collect()
    } else {
        Vec::new()
    };
    let merge_here = words().app.shared.merge_here;
    match branches.as_slice() {
        [branch] => merge_here.into(&named, branch),
        _ => merge_here.into_each(&named),
    }
}

/// A head a merge here sends, as last read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub repository: String,
    pub head: String,
}

/// The heads it merges, as last read: none where a repository's branch couldn't be read, which then can't be merged.
pub fn heads_of(here: &[TaskRepositoryHere]) -> Vec<Head> {
    here.iter()
        .filter_map(|repository| {
            repository.head.as_ref().map(|head| Head {
                repository: repository.repository.clone(),
                head: head.clone(),
            })
        })
        .collect()
}
