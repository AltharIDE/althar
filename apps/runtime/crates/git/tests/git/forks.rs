//! How Althar tells a fork, and the repository it was forked from (packages/runtime/tests/kit/git/forks.test.ts, DEV-171):
//! as its host says, finding that one among the clone's remotes by address whatever it is called; else by the remotes'
//! names, `origin` and `upstream`, as it always has.

use althar_git::forks::{
    By, Fork, Forks, Named, OnRemote, Own, Parent, Place, Remote, Told, Upstream, address_like,
    base_branch, fork_said, from_parent, on_remote, parent_remote, work_remotes,
};

const ORIGIN: (&str, &str) = ("origin", "git@github.com:you/web.git");
const UPSTREAM: (&str, &str) = ("upstream", "https://github.com/meridian/web.git");

fn path(parts: &str) -> Vec<String> {
    parts.split('/').map(str::to_owned).collect()
}

fn remotes(named: &[(&str, &str)]) -> Vec<Remote> {
    let remote = |(name, url): &(&str, &str)| Remote {
        name: (*name).to_owned(),
        url: (*url).to_owned(),
    };
    named.iter().map(remote).collect()
}

fn named(at: &str) -> Named {
    Named {
        path: path(at),
        addresses: vec![],
    }
}

fn parent(at: &str) -> Parent {
    Parent {
        named: named(at),
        source: None,
    }
}

fn rooted(at: &str, root: &str) -> Parent {
    Parent {
        named: named(at),
        source: Some(named(root)),
    }
}

/// The fork these make as a host said it.
fn said(named: &[(&str, &str)], parent: Parent) -> Option<Fork> {
    fork_said(&remotes(named), Some(&parent), &Place::default())
}

/// The fork these make with no host to say, or one that said it is none.
fn unsaid(named: &[(&str, &str)]) -> Option<Fork> {
    fork_said(&remotes(named), None, &Place::default())
}

fn upstream(url: &str, at: &str, remote: Option<&str>) -> Upstream {
    Upstream {
        url: url.to_owned(),
        path: path(at),
        remote: remote.map(str::to_owned),
    }
}

/// The remote a fork's parent is on; a repository that is no fork fails.
fn on(fork: Option<Fork>) -> Option<String> {
    fork.expect("a fork").upstream.remote
}

/// A host's answer for a repository it read, kept.
fn told(forks: &Forks, url: &str, at: &str, parent: Option<Parent>, when: i64, scm: bool) -> bool {
    forks.tell_of(url, &path(at), Some(parent), when, scm)
}

#[test]
fn by_its_remotes_names_alone_with_no_host_to_say() {
    let fork = Fork {
        fork: Own {
            url: ORIGIN.1.to_owned(),
            path: path("you/web"),
            remote: "origin".to_owned(),
        },
        upstream: upstream(UPSTREAM.1, "meridian/web", Some("upstream")),
        by: By::Names,
    };
    assert_eq!(unsaid(&[ORIGIN, UPSTREAM]), Some(fork.clone()));
    assert_eq!(parent_remote(Some(&fork)), Some("upstream"));
    assert_eq!(parent_remote(None), None);
    // Its parent under another name, without a host to say, isn't one Althar can tell.
    assert_eq!(unsaid(&[ORIGIN, ("base", UPSTREAM.1)]), None);
}

#[test]
fn as_its_host_says_its_parent_found_by_its_address_whatever_it_is_called() {
    let base = ("Base", "https://github.com/Meridian/Web");
    let other = ("dana", "git@github.com:dana/web.git");
    let fork = said(&[ORIGIN, other, base], parent("meridian/web")).expect("a fork");
    assert_eq!(
        fork.upstream,
        upstream(base.1, "meridian/web", Some("Base"))
    );
    assert_eq!((fork.fork.path, fork.by), (path("you/web"), By::Host));
    // Where several remotes have it, `upstream` is the one, as before.
    let several = said(&[ORIGIN, base, UPSTREAM], parent("meridian/web"));
    assert_eq!(on(several).as_deref(), Some("upstream"));
    // An `upstream` naming another repository than the host's parent isn't it.
    let someone = ("upstream", "https://github.com/someone/web.git");
    let elsewhere = said(&[ORIGIN, someone, base], parent("meridian/web"));
    assert_eq!(on(elsewhere).as_deref(), Some("Base"));
}

#[test]
fn with_its_parent_not_among_its_remotes_by_the_address_to_add_it_with() {
    let fork = said(&[ORIGIN], parent("meridian/web")).expect("a fork");
    let added = "git@github.com:meridian/web.git";
    assert_eq!(fork.upstream, upstream(added, "meridian/web", None));
    assert_eq!(fork.by, By::Host);
    // Written as origin's address is: HTTPS stays HTTPS.
    let https = [("origin", "https://github.com/you/web")];
    let https = said(&https, parent("meridian/web")).expect("a fork");
    assert_eq!(https.upstream.url, "https://github.com/meridian/web");
    // A remote of the same path on another host isn't it.
    let gitlab = ("base", "https://gitlab.com/meridian/web.git");
    assert_eq!(on(said(&[ORIGIN, gitlab], parent("meridian/web"))), None);
}

#[test]
fn isnt_one_where_its_host_says_it_isnt_but_as_its_remotes_names_make_it() {
    let forks = Forks::default();
    forks.tell(ORIGIN.1, None, 1, Place::default());
    let of = |named: &[(&str, &str)]| forks.fork_of(&remotes(named));
    assert_eq!(of(&[ORIGIN]), None);
    assert_eq!(of(&[ORIGIN, ("base", UPSTREAM.1)]), None);
    // A clone with an `upstream` is read as it always was, whatever its host says of its origin.
    assert_eq!(of(&[ORIGIN, UPSTREAM]).map(|fork| fork.by), Some(By::Names));
    assert_eq!(said(&[UPSTREAM], parent("meridian/web")), None);
}

#[test]
fn by_what_a_host_said_before_where_one_did() {
    let forks = Forks::default();
    let base = remotes(&[ORIGIN, ("base", UPSTREAM.1)]);
    // Nothing kept: no host said, so the names say, as before.
    assert_eq!(forks.told_of(ORIGIN.1), None);
    assert_eq!(forks.fork_of(&base), None);
    let by = forks.fork_of(&remotes(&[ORIGIN, UPSTREAM]));
    assert_eq!(by.map(|fork| fork.by), Some(By::Names));
    // Once a host said, it is kept for the same repository however its address is written.
    let url = "https://github.com/You/Web";
    forks.tell(url, Some(parent("meridian/web")), 1, Place::default());
    let kept = Told {
        at: 1,
        parent: Some(parent("meridian/web")),
        place: Place::default(),
    };
    assert_eq!(forks.told_of(ORIGIN.1), Some(kept));
    assert_eq!(on(forks.fork_of(&base)).as_deref(), Some("base"));
}

#[test]
fn a_hosts_answer_is_kept_only_for_the_repository_it_was_read_for_and_says_when_it_changed() {
    let forks = Forks::default();
    let web = || Some(parent("meridian/web"));
    // A read of another repository, the parent itself, says nothing of the clone's origin.
    assert!(!told(&forks, ORIGIN.1, "meridian/web", None, 1, false));
    // A read that doesn't say whether it is a fork keeps nothing.
    assert!(!forks.tell_of(ORIGIN.1, &path("you/web"), None, 1, false));
    assert_eq!(forks.told_of(ORIGIN.1), None);
    assert!(told(&forks, ORIGIN.1, "you/web", web(), 1, false));
    assert!(!told(&forks, ORIGIN.1, "you/web", web(), 2, false));
    assert_eq!(forks.told_of(ORIGIN.1).map(|told| told.at), Some(2));
    assert!(told(&forks, ORIGIN.1, "you/web", None, 3, false));
    // Bitbucket Data Center's remote has `scm/` in front of the path its host gives.
    let dc = "https://git.example.com/scm/dana/web.git";
    assert!(told(
        &forks,
        dc,
        "dana/web",
        Some(parent("PRJ/web")),
        1,
        false
    ));
    let context = forks.told_of(dc).map(|told| told.place.context);
    assert_eq!(context, Some(path("scm")));
    // Where only the root of its forks changed, it did.
    let nine = || Some(parent("ninemate/web"));
    let root = || Some(rooted("ninemate/web", "meridian/web"));
    assert!(told(&forks, ORIGIN.1, "you/web", nine(), 4, false));
    assert!(told(&forks, ORIGIN.1, "you/web", root(), 5, false));
    assert!(!told(&forks, ORIGIN.1, "you/web", root(), 6, false));
}

#[test]
fn a_tasks_base_is_read_on_whichever_remote_its_parent_is() {
    let fork = said(&[ORIGIN, ("base", UPSTREAM.1)], parent("meridian/web"));
    let fork = fork.expect("a fork");
    let of = |base| from_parent(base, &fork);
    assert_eq!(of(Some("base/release/0.8")), Some("release/0.8"));
    // Started when the clone called it upstream: renamed since by hand, it is still the parent's.
    assert_eq!(of(Some("upstream/main")), Some("main"));
    assert_eq!(of(Some("origin/main")), None);
    assert_eq!(of(None), None);
    assert_eq!(base_branch("base/main", false, &["base"]), "main");
    assert_eq!(base_branch("upstream/main", false, &[]), "main");
    assert_eq!(base_branch("feature/x", false, &[]), "feature/x");
    assert_eq!(base_branch("origin/main", true, &[]), "origin/main");
    let dana = on_remote("dana.v2/main", &["dana.v2"]);
    let there = OnRemote {
        remote: "dana.v2",
        branch: "main",
    };
    assert_eq!(dana, Some(there));
    assert_eq!(on_remote("danaXv2/main", &["dana.v2"]), None);
}

#[test]
fn a_repositorys_work_goes_to_its_origin_first() {
    let work = |named: &[(&str, &str)], recorded: &[&str]| {
        let recorded: Vec<String> = recorded.iter().map(|url| (*url).to_owned()).collect();
        work_remotes(&remotes(named), &recorded)
    };
    assert_eq!(
        work(&[ORIGIN], &["git@github.com:me/web.git", ORIGIN.1]),
        [ORIGIN.1, "git@github.com:me/web.git"]
    );
    assert_eq!(work(&[UPSTREAM], &["a", "b"]), ["a", "b"]);
}

#[test]
fn the_address_to_add_a_parent_by_is_written_as_its_origins_is() {
    for (like, at, own, context, written) in [
        (
            "git@gitlab.com:dana/group/api.git",
            "meridian/group/api",
            "dana/group/api",
            "",
            "git@gitlab.com:meridian/group/api.git",
        ),
        (
            "ssh://git@host:7999/dana/api.git",
            "PRJ/api",
            "dana/api",
            "",
            "ssh://git@host:7999/PRJ/api.git",
        ),
        // What the server puts in front of the repository stays.
        (
            "https://git.example.com/scm/~dana/api.git",
            "PRJ/api",
            "scm/~dana/api",
            "scm",
            "https://git.example.com/scm/PRJ/api.git",
        ),
        (
            "https://example.com/gitlab/dana/api.git",
            "meridian/api",
            "gitlab/dana/api",
            "gitlab",
            "https://example.com/gitlab/meridian/api.git",
        ),
        // However deep the parent's namespace, beside one as long as origin's path with the server's in front.
        (
            "https://example.com/gitlab/alice/api.git",
            "group/subgroup/api",
            "gitlab/alice/api",
            "gitlab",
            "https://example.com/gitlab/group/subgroup/api.git",
        ),
    ] {
        let context = if context.is_empty() {
            vec![]
        } else {
            path(context)
        };
        let made = address_like(like, &path(at), &path(own), &context);
        assert_eq!(made.as_deref(), Some(written));
    }
}

#[test]
fn a_self_hosted_gitlabs_own_path_is_kept_for_its_parent_however_deep_its_namespace() {
    let forks = Forks::default();
    let mounted = ("origin", "https://example.com/gitlab/alice/api.git");
    // As reading it from its host told: the host's path for origin is alice/api, so the server's own path is gitlab.
    let group = || Some(parent("group/subgroup/api"));
    assert!(told(&forks, mounted.1, "alice/api", group(), 1, false));
    let fork = forks.fork_of(&remotes(&[mounted])).expect("a fork");
    let added = "https://example.com/gitlab/group/subgroup/api.git";
    assert_eq!(fork.upstream, upstream(added, "group/subgroup/api", None));
    // A remote at that address, by any name, is it.
    let base = ("base", "https://example.com/gitlab/group/subgroup/api");
    let fork = forks.fork_of(&remotes(&[mounted, base]));
    assert_eq!(on(fork).as_deref(), Some("base"));
}

#[test]
fn is_never_a_repository_whose_path_only_ends_in_its_parents() {
    let lab = ("origin", "git@gitlab.com:you/repo.git");
    let archived = "git@gitlab.com:archive/group/repo.git";
    let base = ("base", "git@gitlab.com:group/repo.git");
    // Beside the parent, the archived one called upstream isn't it.
    let fork = said(&[lab, ("upstream", archived), base], parent("group/repo"));
    assert_eq!(on(fork).as_deref(), Some("base"));
    // On its own, under another name, the parent is among none of the remotes.
    let fork = said(&[lab, ("archive", archived)], parent("group/repo"));
    assert_eq!(on(fork), None);
    // Bitbucket Data Center's HTTPS address has scm/ in front of what its SSH one has, either one the parent.
    let center = ("origin", "ssh://git@host:7999/~dana/api.git");
    let dc = Place {
        context: vec![],
        scm: true,
    };
    let of = |other| fork_said(&remotes(&[center, other]), Some(&parent("PRJ/api")), &dc);
    let https = of(("base", "https://host/scm/prj/api.git"));
    assert_eq!(on(https).as_deref(), Some("base"));
    assert_eq!(on(of(("old", "https://host/scm/old/prj/api.git"))), None);
}

#[test]
fn takes_scm_in_front_of_its_parents_path_only_where_its_host_has_it() {
    let forks = Forks::default();
    // On GitLab, scm/group/repo is a project of its own, never group/repo; nor on a host whose adapter doesn't say so.
    let lab = ("origin", "git@gitlab.com:alice/api.git");
    let scm = ("scm", "git@gitlab.com:scm/group/repo.git");
    let repo = Some(parent("group/repo"));
    assert!(told(&forks, lab.1, "alice/api", repo, 1, false));
    assert_eq!(on(forks.fork_of(&remotes(&[lab, scm]))), None);
    // Asked of a Data Center over SSH, the same remote over HTTPS, with its scm/, is the parent.
    let center = ("origin", "ssh://git@host:7999/~dana/api.git");
    let https = ("base", "https://host/scm/prj/api.git");
    let api = Some(parent("PRJ/api"));
    assert!(told(&forks, center.1, "~dana/api", api, 1, true));
    let fork = forks.fork_of(&remotes(&[center, https]));
    assert_eq!(on(fork).as_deref(), Some("base"));
}

#[test]
fn a_fork_of_a_fork_is_by_the_remote_that_has_the_root_where_none_has_its_parent() {
    // GitHub says a fork of ninemate/web, itself forked from meridian/web, which the clone has as upstream.
    let root = || rooted("ninemate/web", "meridian/web");
    let fork = said(&[ORIGIN, UPSTREAM], root()).expect("a fork");
    let at = upstream(UPSTREAM.1, "meridian/web", Some("upstream"));
    assert_eq!((fork.upstream, fork.by), (at, By::Host));
    // Under another name, the root is it too; a remote with the parent itself comes first.
    let other = said(&[ORIGIN, ("root", UPSTREAM.1)], root());
    assert_eq!(on(other).as_deref(), Some("root"));
    let middle = ("nine", "git@github.com:ninemate/web.git");
    let fork = said(&[ORIGIN, UPSTREAM, middle], root()).expect("a fork");
    let at = upstream(middle.1, "ninemate/web", Some("nine"));
    assert_eq!(fork.upstream, at);
}

#[test]
fn is_by_its_upstream_where_no_remote_has_what_its_host_said_and_it_cant_say_the_root() {
    // GitLab says only the parent, dana/web, of a fork whose upstream is the root, meridian/web.
    let fork = said(&[ORIGIN, UPSTREAM], parent("dana/web")).expect("a fork");
    let at = upstream(UPSTREAM.1, "meridian/web", Some("upstream"));
    assert_eq!((fork.upstream, fork.by), (at, By::Names));
    // Where the host says the root of its forks, as GitHub does, an upstream that is neither isn't it.
    let someone = ("upstream", "https://github.com/someone/web.git");
    let fork = said(&[ORIGIN, someone], rooted("dana/web", "dana/web"));
    let fork = fork.expect("a fork");
    assert_eq!((fork.upstream.remote, fork.by), (None, By::Host));
    // An upstream on another host is none the names make: the parent is then among none of the remotes.
    let elsewhere = ("upstream", "https://gitlab.com/meridian/web.git");
    let fork = said(&[ORIGIN, elsewhere], parent("dana/web")).expect("a fork");
    assert_eq!((fork.upstream.remote, fork.by), (None, By::Host));
}

#[test]
fn finds_its_parent_at_an_address_its_host_gave_and_offers_the_one_written_as_origins_is() {
    // A GitLab under a path of its own, origin over SSH: its parent over HTTPS has the server's path, as the host says.
    let ssh = ("origin", "git@git.example.com:alice/api.git");
    let https = ("base", "https://git.example.com/gitlab/group/api");
    let addresses = [
        "https://git.example.com/gitlab/group/api.git",
        "git@git.example.com:group/api.git",
    ];
    let given = || Parent {
        named: Named {
            path: path("group/api"),
            addresses: addresses.map(str::to_owned).to_vec(),
        },
        source: None,
    };
    assert_eq!(on(said(&[ssh, https], given())).as_deref(), Some("base"));
    // Without the host's addresses, an HTTPS remote under a path Althar wasn't told of isn't taken for it.
    assert_eq!(on(said(&[ssh, https], parent("group/api"))), None);
    // Not a remote: the host's own address, written as origin's is.
    let fork = said(&[ssh], given()).expect("a fork");
    assert_eq!(fork.upstream.url, addresses[1]);
    let mounted = remotes(&[("origin", "https://git.example.com/gitlab/alice/api.git")]);
    let gitlab = Place {
        context: path("gitlab"),
        scm: false,
    };
    let fork = fork_said(&mounted, Some(&given()), &gitlab).expect("a fork");
    assert_eq!(fork.upstream.url, addresses[0]);
}

#[test]
fn takes_an_ssh_remote_at_its_parents_path_where_origins_https_address_has_the_servers_own_in_front()
 {
    let forks = Forks::default();
    let mounted = ("origin", "https://git.example.com/gitlab/alice/api.git");
    let api = Some(parent("group/api"));
    assert!(told(&forks, mounted.1, "alice/api", api, 1, false));
    let of = |url| on(forks.fork_of(&remotes(&[mounted, ("base", url)])));
    let ssh = of("git@git.example.com:group/api.git");
    assert_eq!(ssh.as_deref(), Some("base"));
    // Over HTTPS, the same path without the server's isn't it: another repository's address, or none.
    assert_eq!(of("https://git.example.com/group/api.git"), None);
    // On Data Center under a path of its own, its SSH address has neither that path nor scm/.
    let center = ("origin", "https://host/bitbucket/scm/~dana/api.git");
    let api = Some(parent("PRJ/api"));
    assert!(told(&forks, center.1, "~dana/api", api, 1, true));
    let base = ("base", "ssh://git@host:7999/prj/api.git");
    let fork = forks.fork_of(&remotes(&[center, base]));
    assert_eq!(on(fork).as_deref(), Some("base"));
}
