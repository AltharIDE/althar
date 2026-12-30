//! Where something left running listens, found from the machine (ports.test.ts): the ports as lsof, ss and netstat say them,
//! which of them is a command's own, and a real server's.

use std::collections::BTreeSet;

use althar_kit::machine::ports::{
    Found, Listener, listeners_of_lsof, listeners_of_netstat, listeners_of_ss, local_address,
    port_for,
};

fn listening(all: &[(u32, u16)]) -> Vec<Listener> {
    all.iter()
        .map(|&(pid, port)| Listener { pid, port })
        .collect()
}

#[test]
fn reads_lsofs_on_this_machine_only() {
    let out = "p4242\nf21\nn*:5173\nn127.0.0.1:24678\np4300\nn[::1]:3000\nn192.168.1.20:8080\np4400\nn[::]:8000\nnlocalhost:9229\n";
    let found = [
        (4242, 5173),
        (4242, 24678),
        (4300, 3000),
        (4400, 8000),
        (4400, 9229),
    ];
    assert_eq!(listeners_of_lsof(out), listening(&found));
    assert_eq!(listeners_of_lsof("p1\nn127.0.0:80\nn127.0.0.1:*\nn*\n"), []);
}

#[test]
fn reads_sss_which_says_the_process_in_its_last_column() {
    let out = [
        r#"LISTEN 0 511 127.0.0.1:5173 0.0.0.0:* users:(("node",pid=4242,fd=19))"#,
        r#"LISTEN 0 4096 *:3000 *:* users:(("bun",pid=4300,fd=7),("bun",pid=4301,fd=7))"#,
        "LISTEN 0 128 10.0.0.5:22 0.0.0.0:*",
        r#"ESTAB 0 0 127.0.0.1:5173 127.0.0.1:60000 users:(("node",pid=4242,fd=20))"#,
    ];
    let found = [(4242, 5173), (4300, 3000), (4301, 3000)];
    assert_eq!(listeners_of_ss(&out.join("\n")), listening(&found));
}

#[test]
fn reads_netstats_on_windows() {
    let out = [
        "Active Connections",
        "",
        "  Proto  Local Address          Foreign Address        State           PID",
        "  TCP    0.0.0.0:5173           0.0.0.0:0              LISTENING       4242",
        "  TCP    [::1]:3000             [::]:0                 LISTENING       4300",
        "  TCP    192.168.1.20:139       0.0.0.0:0              LISTENING       4",
        "  TCP    127.0.0.1:5173         127.0.0.1:55000        ESTABLISHED     4242",
    ];
    let found = [(4242, 5173), (4300, 3000)];
    assert_eq!(listeners_of_netstat(&out.join("\r\n")), listening(&found));
}

#[test]
fn says_where_a_port_answers_as_a_browser_opens_it() {
    assert_eq!(local_address(5173), "http://localhost:5173/");
}

fn found(ports: &[u16], own: bool) -> Found {
    Found {
        ports: ports.to_vec(),
        own,
        ..Found::default()
    }
}

#[test]
fn takes_the_first_port_not_claimed_in_a_tree_of_its_own_whatever_its_siblings_do() {
    let claimed = |ports: &[u16]| Found {
        claimed: BTreeSet::from([5173]),
        ..found(ports, true)
    };
    assert_eq!(port_for(&found(&[5173, 24678], true)), Some(5173));
    assert_eq!(port_for(&claimed(&[5173, 24678])), Some(24678));
    assert_eq!(port_for(&claimed(&[5173])), None);
    // A watcher with a tree of its own that listens on nothing is left without one.
    let none = Found {
        rivals: 2,
        ..found(&[], true)
    };
    assert_eq!(port_for(&none), None);
}

#[test]
fn takes_one_new_port_from_the_agents_whole_tree_only_where_no_other_command_waits_for_one() {
    let known = |ports: &[u16]| Found {
        known: BTreeSet::from([9000]),
        ..found(ports, false)
    };
    assert_eq!(port_for(&known(&[9000, 5173])), Some(5173));
    // A server and a watcher, both without an address: the port could be either's.
    let rival = Found {
        rivals: 1,
        ..found(&[5173], false)
    };
    assert_eq!(port_for(&rival), None);
    // Two new ports, as two servers started together: neither is told apart.
    assert_eq!(port_for(&found(&[5173, 3000], false)), None);
    // Only what listened before it began, as the agent's own: no server's.
    assert_eq!(port_for(&known(&[9000])), None);
}

#[cfg(unix)]
mod here {
    use std::fs::File;
    use std::net::TcpListener;
    use std::time::Duration;

    use althar_kit::machine::ports::{holding, ports_below, tree_of_command};
    use althar_kit::machine::spawner::Lanes;
    use althar_kit::machine::stopping::{Seen, stop_processes};

    use crate::support::{at, folder, until};

    /// Neither is on every computer: without them, nothing is said.
    fn has(programs: &[&str]) -> bool {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let on_it =
            |program: &&str| std::env::split_paths(&path).any(|at| at.join(program).exists());
        programs.iter().any(on_it)
    }

    #[tokio::test]
    async fn a_server_is_found_by_its_process_and_not_from_one_that_started_none() {
        let spawner = Lanes::new();
        let server = TcpListener::bind("127.0.0.1:0").expect("it listens");
        let port = server.local_addr().expect("its address").port();
        let own = std::process::id();
        assert!(ports_below(&spawner, &[]).await.is_empty());
        if has(&["lsof", "ss"]) {
            assert!(ports_below(&spawner, &[own]).await.contains(&port));
        }
        let another = ports_below(&spawner, &[2_147_483_000]).await;
        assert!(!another.contains(&port));
    }

    #[tokio::test]
    async fn a_command_is_known_by_the_file_its_output_goes_to_with_all_it_started() {
        let (spawner, folder) = (Lanes::new(), folder());
        let (output, ready) = (at(folder.path(), "output"), at(folder.path(), "ready"));
        let mut shell = std::process::Command::new("sh")
            .args([
                "-c",
                "sleep 30 > /dev/null 2>&1 & echo $! > \"$1.part\"; mv \"$1.part\" \"$1\"; wait",
                "sh",
            ])
            .arg(&ready)
            .stdout(File::create(&output).expect("its output"))
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("it started");
        assert!(until(Duration::from_secs(20), || ready.exists()).await);
        let started = std::fs::read_to_string(&ready).expect("what it started");
        let started: u32 = started.trim().parse().expect("a pid");
        let path = output.to_str().expect("a path");
        let whole = tree_of_command(&spawner, Some(path), None).await;
        let of_another = tree_of_command(&spawner, Some(path), Some(started)).await;
        let held = holding(&spawner, path).await;
        // Codex says no file, and nothing holds one that was let go of.
        let none = tree_of_command(&spawner, None, None).await;
        shell.kill().expect("it stopped");
        shell.wait().expect("reaped");
        stop_processes(&[Seen::now(started)], Duration::ZERO).await;
        let gone = tree_of_command(&spawner, Some(path), None).await;
        if has(&["lsof"]) {
            assert_eq!(held.unwrap(), [shell.id()]);
            let mut both = [shell.id(), started];
            both.sort_unstable();
            let whole: Vec<u32> = whole.unwrap().iter().map(|one| one.pid).collect();
            assert_eq!(whole, both);
            // What another process started isn't its to stop, nor is it known to have gone.
            assert_eq!(of_another, None);
            assert_eq!(holding(&spawner, path).await, Some(Vec::new()));
            assert_eq!(gone, Some(Vec::new()));
        }
        assert_eq!(none, None);
    }
}
