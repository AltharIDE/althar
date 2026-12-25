use super::{kept::LETS_GO, *};
use crate::cookies::CookieKeep;

/// A page closed while its engine was still coming doesn't open once it is here; another owner's does.
#[test]
fn leaves_a_page_closed_that_was_closed_before_it_opened() {
    let cache = std::env::temp_dir().join(format!("althar-closes-{}", std::process::id()));
    let beside = Beside::new(Web::new("x".into(), cache.clone(), "t"), String::new());
    let [one, two] = ["a", "b"].map(|id| format!("task_{}", id.repeat(32)));
    let asked = beside.closes(&one);
    beside.close(&one);
    let opens = |owner: &str| beside.person_open_after(owner, "http://localhost:9/", asked);
    assert_eq!(opens(&one), Ok(false));
    // No helper is there to open it, so trying says why.
    assert!(opens(&two).is_err());
    let _ = std::fs::remove_dir_all(cache);
}

/// A settled task's pages keep nothing; one opened again before its files go keeps them.
#[test]
fn throws_away_what_a_settled_task_kept_unless_its_page_is_opened_again() {
    let cache = std::env::temp_dir().join(format!("althar-settles-{}", std::process::id()));
    let beside = Beside::new(Web::new("x".into(), cache.clone(), "t"), String::new());
    beside.set_keep(Arc::new(|| CookieKeep::Task));
    let [one, two] = ["a", "b"].map(|id| format!("task_{}", id.repeat(32)));
    let folders = [&one, &two].map(|owner| cache.join(owner.replace('_', "-")));
    for folder in &folders {
        std::fs::create_dir_all(folder).unwrap();
    }
    beside.settle(&[one, two.clone()]);
    // No helper is there to open it, but it was asked for.
    assert!(beside.person_open(&two, "http://localhost:9/").is_err());
    std::thread::sleep(LETS_GO + Duration::from_millis(500));
    assert!(!folders[0].exists() && folders[1].exists());
    let _ = std::fs::remove_dir_all(cache);
}

/// Settings' Clear all: what every page kept goes, those of a launch before this one among them, and nothing else.
#[test]
fn clears_what_every_page_kept_and_nothing_elses() {
    let cache = std::env::temp_dir().join(format!("althar-clear-all-{}", std::process::id()));
    let of = |name: &str| cache.join(name);
    let (task, project) = (
        format!("task-{}", "a".repeat(32)),
        format!("project-{}", "b".repeat(32)),
    );
    for name in [task.as_str(), project.as_str(), "canvases"] {
        std::fs::create_dir_all(of(name)).unwrap();
        std::fs::write(of(name).join("Cookies"), "kept").unwrap();
    }
    let beside = Beside::new(Web::new("x".into(), cache.clone(), "t"), String::new());
    assert_eq!(beside.clear_all(), Ok(()));
    assert!(!of(&task).exists() && !of(&project).exists());
    assert!(of("canvases").join("Cookies").exists());
    let _ = std::fs::remove_dir_all(cache);
}

/// Two asks at once, a press and what shows the place saying so, open one page: another would run on with nobody to close it.
#[cfg(unix)]
#[test]
fn a_page_asked_for_twice_at_once_is_one() {
    use std::os::unix::fs::PermissionsExt as _;
    let cache = std::env::temp_dir().join(format!("althar-twice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    std::fs::create_dir_all(&cache).unwrap();
    let helper = cache.join("helper");
    std::fs::write(&helper, "#!/bin/sh\nexec cat > /dev/null\n").unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let web = Web::new(
        helper,
        cache.clone(),
        format!("twice-{}", std::process::id()),
    );
    web.set_cef(cache.clone());
    let beside = Beside::new(web.clone(), String::new());
    let owner = crate::cookies::owner_of_str("task_0123456789abcdef0123456789abcdef").unwrap();
    let opened: Vec<_> = std::thread::scope(|scope| {
        let asks: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| beside.open(&owner, BLANK).map(|(page, _)| page)))
            .collect();
        asks.into_iter().map(|ask| ask.join().unwrap()).collect()
    });
    assert_eq!(web.pages(), 1);
    assert!(opened.iter().all(|page| page == &opened[0]));
    web.stop_now();
    let _ = std::fs::remove_dir_all(&cache);
}
