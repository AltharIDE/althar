//! The coordinator's folder whole, from the record to the disk: its copies, what a link in its place leaves alone, and
//! copies refreshed at once.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_kit::clock::{Clock as _, SystemClock};
use althar_record::{Options, Store};
use althar_rt_place::worktrees::coordinator_folder::{
    CoordinatorPlace, coordinator_folder, coordinator_folder_at, coordinator_place,
};
use althar_rt_place::worktrees::copies::{Copies, CopyOf, Fetched};
use althar_rt_place::worktrees::other_tasks::places_of;
use rusqlite::Connection;

use crate::stage::{Stage, althar, git, write};

const AT: &str = "2026-12-01T09:00:00.000Z";

/// An id of a kind, by a number.
fn id(kind: &str, number: u8) -> String {
    format!("{kind}_{number:032}")
}

/// A host's repository with one file, and the person's clone of it, with work of theirs not committed.
fn with_a_clone(stage: &Stage) -> PathBuf {
    let root = &stage.root;
    let repo = root.join("repo");
    git(root, &["init", "-q", "--bare", "-b", "main", "host.git"]);
    git(root, &["clone", "-q", "host.git", "repo"]);
    git(&repo, &["config", "maintenance.auto", "false"]);
    write(&repo.join("README.md"), "# Meridian\n");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "Start"]);
    git(&repo, &["push", "-q", "origin", "main"]);
    write(&repo.join("work.md"), "the person’s, not committed\n");
    repo
}

/// A profile's database, as a store opened makes it, where rows are put with only what is read of them.
fn database(stage: &Stage) -> Connection {
    let file = stage.root.join("althar.sqlite");
    drop(Store::open(Options::file(&file)).unwrap());
    let connection = Connection::open(&file).unwrap();
    connection
        .pragma_update(None, "foreign_keys", false)
        .unwrap();
    connection
}

fn bind(connection: &Connection, number: u8, slug: &str, more: (&str, Option<&str>), path: &Path) {
    let (base, within) = more;
    let sql = "INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, folder, created_at)
      VALUES (?1, ?2, ?3, 'primary', ?4, ?5, ?6, ?7)";
    let (binding, project) = (id("repo", number), id("proj", 1));
    let named = format!("The {slug}");
    connection
        .execute(sql, (&binding, &project, slug, named, base, within, AT))
        .unwrap();
    let sql = "INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
      VALUES (?1, ?2, ?3, ?4, 'checkout', ?5, 'ready', ?6)";
    let path = path.to_str().unwrap();
    let location = id("loc", number);
    let device = id("dev", 1);
    connection
        .execute(sql, (location, project, binding, device, path, AT))
        .unwrap();
}

/// The project `meridian`, with `repo` its one repository, about a folder inside it.
fn placed(stage: &Stage, repo: &Path) -> CoordinatorPlace {
    let connection = database(stage);
    let sql = "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES (?1, 'meridian', 'Meridian', ?1, ?2)";
    connection.execute(sql, (id("proj", 1), AT)).unwrap();
    bind(&connection, 1, "repo", ("main", Some("docs")), repo);
    bind(&connection, 2, "gone", ("main", None), Path::new("/none"));
    let sql = "UPDATE repository_bindings SET detached_at = ?1 WHERE slug = 'gone'";
    connection.execute(sql, [AT]).unwrap();
    let missing = coordinator_place(&connection, &id("dev", 1), &id("proj", 2));
    assert!(missing.is_err());
    coordinator_place(&connection, &id("dev", 1), &id("proj", 1)).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_folder_holds_a_copy_of_each_repository_the_project_has_here() {
    let stage = Stage::new();
    let repo = with_a_clone(&stage);
    let place = placed(&stage, &repo);
    let copies = Copies::new(althar().0, Arc::new(SystemClock));
    let work = stage.root.join("work");
    let made = coordinator_folder(&copies, &work, &place, None)
        .await
        .unwrap();
    assert_eq!(made.folder, coordinator_folder_at(&work, "meridian"));
    let [copy] = &*made.repositories else {
        panic!("{} copies", made.repositories.len());
    };
    let root = made.folder.join("repo");
    assert_eq!((&*copy.name, &*copy.base), ("The repo", "main"));
    assert_eq!((&copy.root, &copy.path), (&root, &root.join("docs")));
    assert_eq!(copy.fetched.fetched, Fetched::All);
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "# Meridian\n"
    );
    let mirrors = work.join("meridian").join(".coordinator-mirrors");
    let objects = repo.join(".git").join("objects");
    for place in [&made.folder, &mirrors, &objects] {
        assert!(made.reads.allowed.contains(place), "{}", place.display());
    }
}

/// Copies made inside whatever a link in the folder's place names would be made over what is there, a copy's git folder
/// removed first: a repository of the person's by the same name beside theirs would lose its history.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_in_the_folders_place_never_leads_to_the_persons_repositories() {
    let stage = Stage::new();
    let repo = with_a_clone(&stage);
    let place = placed(&stage, &repo);
    let copies = Copies::new(althar().0, Arc::new(SystemClock));
    let work = stage.root.join("work");
    let folder = coordinator_folder_at(&work, "meridian");
    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    // The folder the person's repository is in.
    symlink(&stage.root, &folder).unwrap();
    let head = git(&repo, &["rev-parse", "HEAD"]);
    coordinator_folder(&copies, &work, &place, None)
        .await
        .unwrap();
    assert!(fs::symlink_metadata(&folder).unwrap().is_dir());
    assert!(folder.join("repo").join("README.md").exists());
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&repo, &["status", "--porcelain"]), "?? work.md");
    let host = git(&repo, &["remote", "get-url", "origin"]);
    assert_eq!(Path::new(&host), stage.root.join("host.git"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refreshes_of_one_copy_wait_for_each_other_and_say_when_it_was_last_fetched() {
    let stage = Stage::new();
    let repo = with_a_clone(&stage);
    let copies = Copies::new(althar().0, Arc::new(SystemClock));
    let (path, from) = (stage.root.join("copy"), stage.root.join("mirror.git"));
    let copy = CopyOf {
        repository: &repo,
        path: &path,
        from: &from,
        remote: "origin",
    };
    let before = SystemClock.now_millis();
    let refreshes = (0..3).map(|_| copies.fresh(copy, "main", None));
    for made in futures_util::future::join_all(refreshes).await {
        assert_eq!(made.unwrap().last_fetched, None);
    }
    let after = SystemClock.now_millis();
    assert_eq!(git(&path, &["status", "--porcelain"]), "");
    let gone = stage.root.join("none.git");
    let gone = gone.to_str().unwrap();
    git(&repo, &["remote", "set-url", "origin", gone]);
    let made = copies.fresh(copy, "main", None).await.unwrap();
    assert_eq!(made.fetched, Fetched::None);
    let last = made.last_fetched.unwrap();
    assert!((before..=after).contains(&last), "{before} {last} {after}");
}

#[test]
fn a_tasks_places_are_the_folders_it_writes_in_here() {
    let stage = Stage::new();
    let connection = database(&stage);
    bind(&connection, 1, "app", ("main", None), Path::new("/a/app"));
    bind(&connection, 2, "api", ("main", None), Path::new("/a/api"));
    let task = id("task", 1);
    let folder = |number: u8, binding: u8, device: u8, more: [Option<&str>; 5], access: &str| {
        let [kind, state, branched, returned, toward] = more;
        let sql = "INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state,
          created_at, kind, branched_at, returned_at, toward) VALUES (?1, ?2, ?3, ?4, ?5, ?6, '/w/' || ?1, 'origin/main', 'althar/a', ?7, ?8, ?9, ?10, ?11, ?12)";
        let (folder, project) = (id("ws", number), id("proj", 1));
        let (binding, device) = (id("repo", binding), id("dev", device));
        let values: [Option<&str>; 12] = [
            Some(&folder),
            Some(&project),
            Some(&task),
            Some(&binding),
            Some(&device),
            Some(access),
            state,
            Some(AT),
            kind,
            branched,
            returned,
            toward,
        ];
        connection.execute(sql, values).unwrap();
    };
    let local = [
        Some("checkout"),
        Some("ready"),
        Some(AT),
        Some(AT),
        Some("next"),
    ];
    folder(1, 2, 1, local, "write");
    folder(2, 1, 1, [None, Some("cleaned"), None, None, None], "write");
    folder(3, 1, 2, [None, Some("ready"), None, None, None], "write");
    let places = places_of(&connection, &id("dev", 1), &task).unwrap();
    let [app, api] = &*places else {
        panic!("{places:?}");
    };
    assert_eq!((&*app.slug, &*app.name), ("app", "The app"));
    assert_eq!(app.root.as_deref(), Some(Path::new("/a/app")));
    assert!(app.cleaned && !app.local && !app.branched && !app.returned);
    assert_eq!(app.toward, None);
    assert!(api.ready && api.local && api.branched && api.returned);
    assert_eq!(api.toward.as_deref(), Some("next"));
    assert_eq!(api.path, Path::new("/w").join(id("ws", 1)));
}
