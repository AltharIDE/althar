//! Setting a workspace up (`features/workspaces/SetUp.tsx`'s pure parts), from `workspaceSetupView.test.tsx`: the steps as
//! main runs them, the troubles in words, the buttons and the chip, asserted on the model, not on markup.
//!
//! Left out, as the view's and the form's (`ConnectWorkspace`, `useFlow`, `useSetup`'s hooks), not the model's: the
//! dialogs' titles and radios and the form's fields and buttons (`opens a first workspace…`'s dialog parts, its
//! `inspect` and `connect` calls, the name `vps`, and the dialog closing); `Cancel` calling the setup off and closing the
//! dialog (`starts over on another host…`'s `setupAct`/`close` calls); that the Connect button and Name field are gone for
//! a stranger; the Flathub form's link to the docs (`sends a server set up by hand…`'s two form links); and the chip's
//! click opening the dialog (`workspacesUi`). Their model halves are ported below.

use althar_client::elsewhere::model::{
    CheckedWorkspace, Progress, SetupFacts, SetupIdentity, SetupPhase, SetupTarget, WorkspaceSetup,
};
use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;
use althar_window::features::workspaces::setup::{
    Actions, BY_HAND, ChipIcon, ChipTone, Failure, Flow, FlowStage, Going, Other, Piece, Secondary,
    SetupView, StepState, actions, chip_of, going, moved_on, started, trouble_of, typed_ssh,
    typed_wsl, wsl_trouble_of,
};
use althar_words::words;

fn ssh(target: &str) -> SetupTarget {
    SetupTarget::Ssh(SshTarget {
        target: target.into(),
        profile: None,
        launcher: None,
        config_file: None,
        port: None,
    })
}

fn setup(phase: SetupPhase, at: usize) -> WorkspaceSetup {
    WorkspaceSetup {
        phase,
        at,
        ..started(ssh("deploy@vps.test"))
    }
}

fn made() -> SetupIdentity {
    SetupIdentity {
        workspace_id: format!("home_{}", "2".repeat(32)),
        host_device_id: format!("dev_{}", "3".repeat(32)),
    }
}

fn checked(workspace_id: String) -> CheckedWorkspace {
    CheckedWorkspace {
        check_id: "opaque-confirmation".into(),
        workspace_id,
        host_device_id: made().host_device_id,
        api_version: 1,
        version: "0.14.2".into(),
        target: "deploy@vps.test".into(),
    }
}

fn flow(stage: FlowStage, found: Option<&CheckedWorkspace>) -> Flow<'_> {
    Flow {
        wsl: false,
        wsl_name: "",
        ssh_target: "deploy@vps.test",
        stage,
        found,
    }
}

fn view(setup: &WorkspaceSetup) -> SetupView {
    SetupView::of(Some(setup), &flow(FlowStage::Idle, None))
}

fn states(view: &SetupView) -> Vec<StepState> {
    (0..6).map(|step| view.step_state(step)).collect()
}

fn text_of(body: &[Piece]) -> String {
    body.iter()
        .map(|piece| match piece {
            Piece::Text(text) | Piece::Code(text) => text.as_str(),
            Piece::Link { label, .. } => label.as_str(),
        })
        .collect()
}

#[test]
fn opens_a_first_workspace_on_what_a_workspace_is_then_sets_it_up_over_ssh_step_by_step_until_it_connects()
 {
    let text = &words().app.connections.set_up;
    // At once: the steps, on the first, before main says anything.
    let at_once = started(ssh("deploy@vps.test"));
    let now = SetupView::of(Some(&at_once), &flow(FlowStage::Idle, None));
    assert_eq!(now.step_state(0), StepState::Now);
    assert_eq!(now.step_label(0).as_deref(), Some(text.steps[0]));
    assert!(now.busy);
    let buttons = actions(&now).expect("buttons");
    assert_eq!(buttons.primary.as_deref(), Some(text.in_progress));
    assert!(buttons.busy);
    assert_eq!(buttons.secondary, Secondary::Stop);

    // Looked over, and downloading.
    let mut along = setup(SetupPhase::Running, 2);
    along.facts = Some(SetupFacts {
        arch: "x64".into(),
        free_kib: 22_020_096,
        git: true,
    });
    along.progress = Some(Progress {
        bytes: 20 * 1_048_576,
        total: 40 * 1_048_576,
    });
    let along = view(&along);
    assert_eq!(along.step_state(1), StepState::Done);
    assert_eq!(along.step_state(2), StepState::Now);
    assert_eq!(along.step_state(3), StepState::Later);
    assert_eq!(
        along.step_detail(1, StepState::Done),
        Some(text.facts("x64", 21.0, false))
    );
    assert_eq!(
        along.step_detail(2, StepState::Now),
        Some(text.downloading(20.0, 40.0))
    );
    assert_eq!(
        along.step_progress(2, StepState::Now).map(|p| p.fraction),
        Some(0.5)
    );

    // Set up: named and connected once its own check found it; the server's own command stays in view.
    let mut done = setup(SetupPhase::Done, 5);
    done.version = Some("0.14.2".into());
    done.linger = Some("sudo loginctl enable-linger -- deploy".into());
    done.identity = Some(made());
    let found = checked(made().workspace_id);
    let done_view = SetupView::of(Some(&done), &flow(FlowStage::Found, Some(&found)));
    assert_eq!(
        done_view.done_note(),
        text.running(Some("0.14.2"), "vps.test", false, false)
    );
    assert_eq!(
        done_view.leaves_to_do(),
        Some("sudo loginctl enable-linger -- deploy")
    );
    assert!(!done_view.stranger);
    assert_eq!(states(&done_view), vec![StepState::Done; 6]);
    assert_eq!(
        done_view.step_detail(2, StepState::Done),
        Some(text.checked("0.14.2", false))
    );
    // Its own check is read as any host's is: until it's found, the last step is on.
    let reading = SetupView::of(Some(&done), &flow(FlowStage::Checking, None));
    assert_eq!(reading.step_state(5), StepState::Now);
    assert!(reading.busy);
    assert_eq!(actions(&reading), None);
}

#[test]
fn says_where_a_setup_stopped_and_what_to_do_and_try_again_picks_up_there() {
    let mut stopped = setup(SetupPhase::Failed, 0);
    stopped.problem = Some("AuthFailed".into());
    let failed = view(&stopped);
    let troubles = &words().app.connections.set_up.troubles;
    let problem = failed.problem.as_ref().expect("a trouble");
    assert_eq!(
        problem.title,
        troubles
            .auth_failed
            .title(althar_window::shared::words::device().this)
    );
    assert_eq!(
        problem.command.as_deref(),
        Some("ssh-copy-id deploy@vps.test")
    );
    assert_eq!(failed.step_state(0), StepState::Failed);
    assert_eq!(
        failed.failure_under(0, StepState::Failed),
        Some(Failure::Trouble(problem.clone()))
    );
    let buttons = actions(&failed).expect("buttons");
    assert_eq!(
        buttons.primary.as_deref(),
        Some(words().app.connections.set_up.try_again)
    );
    // Try again: shown going at once, on the step it stopped at.
    let again = going(&stopped, Going::Resume);
    assert_eq!(again.phase, SetupPhase::Running);
    assert_eq!(again.problem, None);
    assert_eq!(view(&again).step_state(0), StepState::Now);
}

#[test]
fn asks_to_trust_a_servers_key_the_first_time_offers_to_send_althar_host_from_here_and_has_no_try_again_where_it_cant_help()
 {
    let text = &words().app.connections.set_up;
    let mut asking = setup(SetupPhase::Trust, 0);
    asking.host_key = Some(althar_client::elsewhere::model::HostKey {
        host: "vps.test".into(),
        kind: "ED25519".into(),
        fingerprint: "SHA256:q7Tf3kVxN2mWc9hZp1RaLd8yGs4uEoBi6tJ0nKvYw5M".into(),
    });
    let asked = view(&asking);
    assert!(asked.asks());
    assert!(asked.shows_host_key(asked.step_state(0)));
    assert_eq!(
        actions(&asked),
        Some(Actions {
            primary: Some(text.trust.to_owned()),
            other: None,
            secondary: Secondary::Cancel,
            busy: false,
        })
    );
    // Trusting goes on, with no key asked.
    let trusted = going(&asking, Going::Trust);
    assert_eq!(trusted.host_key, None);
    assert_eq!(trusted.phase, SetupPhase::Running);

    let mut cannot = setup(SetupPhase::Failed, 2);
    cannot.problem = Some("CannotDownload".into());
    let buttons = actions(&view(&cannot)).expect("buttons");
    assert_eq!(buttons.other, Some(Other::Upload));
    assert_eq!(buttons.primary.as_deref(), Some(text.try_again));
    assert!(going(&cannot, Going::Upload).upload);

    let mut systemd = setup(SetupPhase::Failed, 1);
    systemd.problem = Some("NoSystemd".into());
    let none = view(&systemd);
    assert_eq!(
        none.problem.as_ref().map(|p| p.title.as_str()),
        Some(text.troubles.no_systemd.title)
    );
    assert_eq!(actions(&none).expect("buttons").primary, None);
}

#[test]
fn starts_over_on_another_host_typed_after_a_failure() {
    let mut stopped = setup(SetupPhase::Failed, 0);
    stopped.problem = Some("Unreachable".into());
    let same = typed_ssh(&SshTarget {
        target: "deploy@vps.test".into(),
        profile: None,
        launcher: None,
        config_file: None,
        port: None,
    });
    assert!(!moved_on(Some(&stopped), same.as_ref()));
    let other = typed_ssh(&SshTarget {
        target: "deploy@other.test".into(),
        profile: None,
        launcher: None,
        config_file: None,
        port: None,
    });
    assert!(moved_on(Some(&stopped), other.as_ref()));
    // Nothing typed, or nothing set up: nothing moved on.
    assert!(!moved_on(Some(&stopped), None));
    assert!(!moved_on(None, other.as_ref()));
    // It starts over there, on its first step, with its first line.
    let fresh = started(other.expect("typed"));
    assert_eq!(fresh.log, vec!["$ ssh deploy@other.test".to_owned()]);
    assert_eq!(view(&fresh).step_state(0), StepState::Now);
    // A distro: the same one picked is where it stands; another is a move.
    let in_distro = started(typed_wsl(Some("Ubuntu")).expect("picked"));
    assert!(!moved_on(
        Some(&in_distro),
        typed_wsl(Some("Ubuntu")).as_ref()
    ));
    assert!(moved_on(
        Some(&in_distro),
        typed_wsl(Some("Debian")).as_ref()
    ));
    assert!(moved_on(Some(&in_distro), other_server().as_ref()));
    assert_eq!(typed_wsl(None), None);
}

fn other_server() -> Option<SetupTarget> {
    Some(ssh("deploy@vps.test"))
}

#[test]
fn wont_connect_a_workspace_its_login_reaches_that_isnt_the_one_it_set_up() {
    let mut done = setup(SetupPhase::Done, 5);
    done.version = Some("0.14.2".into());
    done.identity = Some(made());
    let another = checked(format!("home_{}", "9".repeat(32)));
    let stranger = SetupView::of(Some(&done), &flow(FlowStage::Found, Some(&another)));
    assert!(stranger.stranger);
    assert_eq!(stranger.step_state(5), StepState::Failed);
    let Some(Failure::Trouble(trouble)) = stranger.failure_under(5, StepState::Failed) else {
        panic!("a trouble");
    };
    assert_eq!(
        trouble.title,
        words()
            .app
            .connections
            .set_up
            .stranger
            .title("deploy@vps.test")
    );
    assert_eq!(
        trouble.command.as_deref(),
        Some("ssh -G deploy@vps.test | grep -E '^(user|hostname|port) '")
    );
    assert!(trouble.retry);
    // Its identity read again, and it's the one.
    let the_one = checked(made().workspace_id);
    let read = SetupView::of(Some(&done), &flow(FlowStage::Found, Some(&the_one)));
    assert!(!read.stranger);
    assert_eq!(read.step_state(5), StepState::Done);
    // A setup with no identity of its own is nobody's but a stranger.
    done.identity = None;
    assert!(SetupView::of(Some(&done), &flow(FlowStage::Found, Some(&the_one))).stranger);
    // Set up but its check refused: its identity couldn't be read, which isn't a stranger.
    let refused = SetupView::of(Some(&done), &flow(FlowStage::Refused, None));
    assert_eq!(refused.step_state(5), StepState::Failed);
    assert_eq!(
        refused.failure_under(5, StepState::Failed),
        Some(Failure::Unread(
            words().app.connections.set_up.identity_unread.to_owned()
        ))
    );
}

#[test]
fn sets_up_where_althar_host_always_goes_leaving_a_launcher_or_profile_typed_for_connecting_out_of_it()
 {
    let typed = SshTarget {
        target: "deploy@vps.test".into(),
        profile: Some("/opt/other/profile".into()),
        launcher: Some("/opt/other/launcher".into()),
        config_file: None,
        port: None,
    };
    assert_eq!(typed_ssh(&typed), Some(ssh("deploy@vps.test")));
    // Nothing typed, nothing to set up.
    assert_eq!(
        typed_ssh(&SshTarget {
            target: "  ".into(),
            ..typed
        }),
        None
    );
}

#[test]
fn sends_a_server_set_up_by_hand_to_the_workspaces_docs() {
    // With no release to install, setting it up over SSH stops there, and says where to read how.
    let at = setup(SetupPhase::Failed, 2);
    let trouble = trouble_of("NoRelease", &at);
    let links: Vec<_> = trouble
        .body
        .iter()
        .filter_map(|piece| match piece {
            Piece::Link { label, href } => Some((label.as_str(), *href)),
            _ => None,
        })
        .collect();
    assert_eq!(
        links,
        vec![(
            words().app.connections.set_up.troubles.no_release.by_hand,
            BY_HAND
        )]
    );
    assert_eq!(BY_HAND, "https://althar.ai/docs/homes#setting-up");
    // A distro says it the same way.
    let wsl = WslTarget {
        distro: "Ubuntu".into(),
        user: None,
    };
    assert_eq!(wsl_trouble_of("NoRelease", &wsl, 2).body, trouble.body);
}

#[test]
fn shows_a_setup_under_way_on_the_chip_while_its_dialog_is_closed() {
    let text = &words().app.connections.set_up;
    let mut getting = setup(SetupPhase::Running, 2);
    getting.progress = Some(Progress {
        bytes: 21,
        total: 50,
    });
    let chip = chip_of(&getting);
    assert_eq!(chip.said, text.chip.getting(42.0));
    assert_eq!(
        chip.label,
        text.chip.label("vps.test", &text.chip.getting(42.0))
    );
    assert_eq!(chip.icon, ChipIcon::Spin);
    assert_eq!(chip.tone, ChipTone::Quiet);
    assert_eq!(chip.name, "vps");
    assert_eq!(chip.title, "deploy@vps.test");

    let asking = chip_of(&setup(SetupPhase::Trust, 0));
    assert_eq!(asking.said, text.chip.needs_you);
    assert_eq!(
        asking.label,
        text.chip.label("vps.test", text.chip.needs_you)
    );
    assert_eq!(
        (asking.icon, asking.tone),
        (ChipIcon::Answer, ChipTone::Ask)
    );

    let stopped = chip_of(&setup(SetupPhase::Failed, 1));
    assert_eq!(
        (stopped.said.as_str(), stopped.icon, stopped.tone),
        (text.chip.stopped, ChipIcon::Problem, ChipTone::Down)
    );
    let paused = chip_of(&setup(SetupPhase::Stopped, 1));
    assert_eq!(
        (paused.said.as_str(), paused.icon),
        (text.chip.paused, ChipIcon::Pause)
    );
    let dropped = chip_of(&setup(SetupPhase::Reconnecting, 2));
    assert_eq!(dropped.said, text.chip.reconnecting);
    let ready = chip_of(&setup(SetupPhase::Done, 5));
    assert_eq!(
        (ready.said.as_str(), ready.icon),
        (text.chip.ready, ChipIcon::Check)
    );
    // Before it's getting anything, it says the step.
    assert_eq!(
        chip_of(&setup(SetupPhase::Running, 1)).said,
        text.chip.at(1.0)
    );
    // A distro is named whole, and says its own step.
    let distro = started(typed_wsl(Some("Ubuntu-24.04")).expect("picked"));
    let in_distro = chip_of(&distro);
    assert_eq!(in_distro.name, "Ubuntu-24.04");
    assert_eq!(
        in_distro.said,
        words()
            .app
            .connections
            .wsl
            .set_up
            .chip_at("Ubuntu-24.04", 0.0)
    );
}

#[test]
fn says_for_every_trouble_what_happened_and_what_to_run_or_press_to_get_past_it() {
    let at = WorkspaceSetup {
        target: SetupTarget::Ssh(SshTarget {
            target: "deploy@vps.test".into(),
            profile: None,
            launcher: None,
            config_file: None,
            port: Some(2222),
        }),
        ..setup(SetupPhase::Failed, 2)
    };
    let codes = [
        "AuthFailed",
        "Unreachable",
        "Dropped",
        "HostKeyChanged",
        "KeyScanFailed",
        "UnsupportedOS",
        "UnsupportedArchitecture",
        "NoSystemd",
        "NoUserManager",
        "NotEnoughDisk",
        "DiskUnavailable",
        "NoRelease",
        "CannotDownload",
        "UploadFailed",
        "SignatureMismatch",
        "KnownHostsUnwritable",
        "IdentityMismatch",
        "LockHeld",
        "AccountConflict",
        "AccountCreationFailed",
        "NoPublicKey",
    ];
    let troubles: Vec<_> = codes.iter().map(|code| trouble_of(code, &at)).collect();
    // Each says something of its own, about this server.
    let titles: std::collections::BTreeSet<_> =
        troubles.iter().map(|one| one.title.clone()).collect();
    assert!(titles.len() > 15);
    assert!(
        troubles
            .iter()
            .all(|one| !one.title.is_empty() && !one.body.is_empty())
    );
    assert_eq!(
        troubles[0].command.as_deref(),
        Some("ssh-copy-id -p 2222 deploy@vps.test")
    );
    let said = &words().app.connections.set_up.troubles;
    assert_eq!(troubles[1].title, said.unreachable.title("vps.test"));
    assert_eq!(troubles[2].title, said.dropped.title("vps.test"));
    // Where trying again can't help, it doesn't offer to; where sending it from here can, it does.
    assert!(!trouble_of("NoRelease", &at).retry);
    assert!(!trouble_of("AccountConflict", &at).retry);
    assert_eq!(trouble_of("CannotDownload", &at).other, Some(Other::Upload));
    // One it doesn't know says where it stopped, and where to read why.
    let unheard = trouble_of("Unheard", &at);
    assert_eq!(unheard.title, said.other.title("vps.test", 2.0));
    assert!(
        unheard
            .command
            .is_some_and(|command| command.contains("journalctl"))
    );
    let later = WorkspaceSetup { at: 99, ..at };
    assert_eq!(
        trouble_of("Unheard", &later).title,
        said.other.title("vps.test", 99.0)
    );
    assert_ne!(trouble_of("Unheard", &later).title, unheard.title);
}

#[test]
fn says_a_distros_troubles_for_a_windows_terminal_with_the_way_round_each() {
    let target = WslTarget {
        distro: "Ubuntu".into(),
        user: Some("althar".into()),
    };
    let wsl = &words().app.connections.wsl.set_up.troubles;
    let missing = wsl_trouble_of("WslDistroMissing", &target, 0);
    assert_eq!(
        (missing.title, missing.retry, missing.other),
        (wsl.missing.title("Ubuntu"), false, Some(Other::Pick))
    );
    let systemd = wsl_trouble_of("NoSystemd", &target, 1);
    assert_eq!(
        (systemd.retry, systemd.other),
        (false, Some(Other::Systemd))
    );
    let pending = wsl_trouble_of("SystemdPending", &target, 1);
    assert_eq!(pending.other, Some(Other::Restart));
    assert_eq!(pending.command.as_deref(), Some("wsl --terminate Ubuntu"));
    assert_eq!(
        wsl_trouble_of("Dropped", &target, 1).command.as_deref(),
        Some("wsl --distribution Ubuntu --user althar -- true")
    );
    assert_eq!(
        wsl_trouble_of("Unheard", &target, 3).title,
        wsl.other.title("Ubuntu", 3.0)
    );
    assert_eq!(
        text_of(&wsl_trouble_of("WslDistroMissing", &target, 0).body),
        wsl.missing.body
    );

    // Their buttons: turn systemd on, or only restart it.
    let mut at = started(SetupTarget::Wsl(target));
    at.phase = SetupPhase::Failed;
    at.problem = Some("NoSystemd".into());
    assert_eq!(
        actions(&view(&at)).and_then(|buttons| buttons.primary),
        Some(
            words()
                .app
                .connections
                .wsl
                .set_up
                .turn_on_systemd
                .to_owned()
        )
    );
    at.problem = Some("SystemdPending".into());
    let restart = actions(&view(&at)).expect("buttons");
    assert_eq!(
        restart.primary,
        Some(words().app.connections.wsl.set_up.restart("Ubuntu"))
    );
    assert_eq!(restart.other, Some(Other::Restart));
    assert!(going(&at, Going::Systemd).systemd == Some(true));
}

#[test]
fn offers_resume_where_a_setup_was_stopped() {
    let paused = view(&setup(SetupPhase::Stopped, 2));
    let text = &words().app.connections.set_up;
    assert_eq!(
        actions(&paused)
            .and_then(|buttons| buttons.primary)
            .as_deref(),
        Some(text.resume)
    );
    assert_eq!(
        paused.stopped_note(),
        Some(text.stopped_partway("vps.test"))
    );
    // Stopped, the step it was on waits.
    assert_eq!(paused.step_state(2), StepState::Later);
    assert_eq!(paused.step_state(1), StepState::Done);
}
