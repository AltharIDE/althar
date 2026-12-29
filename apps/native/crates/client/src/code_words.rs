//! What a client says of a code (the contract's `codeWords`, `words/errorWords.ts`): which of `words.errors`' sentences
//! each code gives, in the language of the window rather than of the workspace that sent it. A code with none here, or a
//! fact of one this client doesn't know, is said by the workspace's message ([`super::errors::error_words`]).
//!
//! `tests/code_words.rs` holds every code and every reason to what the contract's own function says
//!.

use althar_contract::*;
use althar_words::args::{
    Attach, Branch, Change, ErrorsWorkCantFetchArg1, Failed, Folder, Image, Launch, Merge, Push,
    Remote, Review, Sent, Server,
};
use althar_words::words;

use crate::limits::{self, MB};

/// A sentence of a table, however the table keeps it: some codes have a reason only the workspace can put in words.
trait Said {
    fn said(self) -> Option<String>;
}

impl Said for &'static str {
    fn said(self) -> Option<String> {
        Some(self.to_owned())
    }
}

impl Said for String {
    fn said(self) -> Option<String> {
        Some(self)
    }
}

impl<T: Said> Said for Option<T> {
    fn said(self) -> Option<String> {
        self.and_then(Said::said)
    }
}

/// One of a table's sentences by the literal that picks it, as `said[why]` does: none for one this client doesn't know,
/// or, after the `;`, one only the workspace has the words for.
macro_rules! pick {
    ($table:expr, $why:expr, $ty:ident {
        $($variant:ident => $field:ident $(($($arg:expr),*))?),+ $(; $own:ident)* $(,)?
    }) => {{
        let table = $table;
        match $why {
            $($ty::$variant => table.$field $(($($arg),*))?.said(),)+
            $($ty::$own => None,)*
            $ty::Unknown(_) => None,
        }
    }};
}

/// A fact the code may leave out, as nothing.
fn text(fact: &Option<String>) -> &str {
    fact.as_deref().unwrap_or_default()
}

fn refs(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

fn list(all: &Option<Vec<String>>) -> Vec<&str> {
    all.as_deref().map(refs).unwrap_or_default()
}

/// A line git said, ending as a sentence does.
fn as_said(said: Option<&str>) -> String {
    let line = said.unwrap_or_default().trim();
    match line.chars().last() {
        None => String::new(),
        Some('.' | '!' | '?') => format!(" {line}"),
        Some(_) => format!(" {line}."),
    }
}

/// What a client says of a code: none for one it has no words for, or a fact of one it doesn't know, which the
/// workspace's message says.
pub fn code_words(code: &ErrorCode) -> Option<String> {
    let errors = words().errors;
    let (general, workspace, host) = (errors.general, errors.workspace, errors.host);
    let (project, work) = (errors.project, errors.work);
    let said = general.codes;
    let at = |text: &'static str| Some(text.to_owned());
    match code {
        ErrorCode::ApiVersionMismatch(code) => Some(match code.client_version {
            None => said.no_client_version(code.runtime_version as f64),
            Some(client) => version_words(code.runtime_version, client).to_owned(),
        }),
        ErrorCode::WorkspaceLacks(_) => at(said.workspace_lacks),
        ErrorCode::WorkspaceKeeps(_) => at(said.workspace_keeps),
        ErrorCode::PersonRequired(code) => {
            pick!(said.person_required, &code.why, ErrorCodePersonRequiredWhy {
                Socket => socket, Trackers => trackers,
            })
        }
        ErrorCode::Forbidden(code) => pick!(said.forbidden, &code.why, ErrorCodeForbiddenWhy {
            Admin => admin, Goals => goals, Network => network,
        }),
        ErrorCode::NotFound(code) => not_found(code.what.as_ref(), code.name.as_deref()),
        ErrorCode::ChangedSinceSeen(code) => {
            let table = said.changed_since_seen;
            match &code.what {
                None => at(table.pull_request),
                Some(what) => pick!(table, what, ErrorCodeChangedSinceSeenWhat {
                    Branch => branch, Folder => folder,
                }),
            }
        }
        ErrorCode::DraftChanged(code) => {
            pick!(said.draft_changed, &code.what, ErrorCodeDraftChangedWhat {
                Review => review, Issue => issue, Automation => automation,
            })
        }
        ErrorCode::NoRoom(code) => Some(said.no_room(code.free.0, code.needed.0)),
        ErrorCode::SessionRunning(_) => at(said.session_running),
        ErrorCode::NoSession(_) => at(said.no_session),
        ErrorCode::RetryRefused(_) => at(said.retry_refused),
        ErrorCode::NothingToClear(_) => at(said.nothing_to_clear),
        ErrorCode::AlreadyDelivered(_) => at(said.already_delivered),
        ErrorCode::AttentionClosed(_) => at(said.attention_closed),
        ErrorCode::QuestionUnanswered(_) => at(said.question_unanswered),
        ErrorCode::AlwaysNotOffered(_) => at(said.always_not_offered),
        ErrorCode::NothingToWaitFor(_) => at(said.nothing_to_wait_for),
        ErrorCode::NotHeld(_) => at(said.not_held),
        ErrorCode::RulesChanged(_) => at(said.rules_changed),
        ErrorCode::NotARepository(code) => Some(said.not_a_repository(&code.path)),
        ErrorCode::GitMissing(code) => {
            pick!(project.git_missing, &code.on, ErrorCodeGitMissingOn {
                Macos => macos, Windows => windows, Linux => linux,
            })
        }
        ErrorCode::BranchNotFound(code) => {
            Some(said.branch_not_found(&code.repository, &code.branch))
        }
        ErrorCode::UnknownAgent(code) => Some(said.unknown_agent(&code.agent_id)),
        ErrorCode::NotConnected(code) => Some(said.not_connected(code.service.as_deref())),
        ErrorCode::NotAnIssue(code) => Some(said.not_an_issue(&code.what)),
        ErrorCode::CliUnanswered(code) => Some(said.cli_unanswered(&code.tool)),
        ErrorCode::CliElsewhere(code) => Some(said.cli_elsewhere(&code.tool, &code.address)),
        ErrorCode::OtherAccount(code) => Some(said.other_account(&code.login, &code.expected)),
        // One about to be removed names the workspace's computer, where its sign-in may stay.
        ErrorCode::SignOutFailed(code) => match (&code.line, code.staying) {
            (Some(line), true) => Some(said.sign_out_failed(line)),
            _ => None,
        },
        ErrorCode::OutwardUncertain(_) => at(said.outward_uncertain),
        ErrorCode::DraftUntitled(_) => at(said.draft_untitled),
        ErrorCode::CommandIdReused(_) => at(said.command_id_reused),
        ErrorCode::OptionUnavailable(code) => Some(said.option_unavailable(&code.value)),
        ErrorCode::TurnInProgress(_) => at(said.turn_in_progress),
        ErrorCode::CoordinatorUnavailable(code) => Some(said.coordinator_unavailable(&code.name)),
        ErrorCode::DatabaseInUse(_) => at(said.database_in_use),
        ErrorCode::DiskFull(_) => at(said.disk_full),
        ErrorCode::SnapshotRequired(code) => {
            pick!(workspace.snapshot_required, &code.why, ErrorCodeSnapshotRequiredWhy {
                Unconfirmed => unconfirmed, Moved => moved, Elsewhere => elsewhere,
                Mismatch => mismatch, TooOld => too_old,
            })
        }
        ErrorCode::RequestFailed(_) => at(said.request_failed),
        ErrorCode::ConnectionClosed(_) => at(said.connection_closed),
        ErrorCode::CommandRefused(code) => {
            pick!(workspace.command_refused, &code.why, ErrorCodeCommandRefusedWhy {
                OutcomeUnknown => outcome_unknown, Unrecorded => unrecorded, BadId => bad_id,
                Unencodable => unencodable, IdReused => id_reused, TooMany => too_many,
            })
        }
        ErrorCode::DeviceRefused(code) => {
            pick!(workspace.device_refused, &code.why, ErrorCodeDeviceRefusedWhy {
                Unauthenticated => unauthenticated,
                ConnectionUnauthenticated => connection_unauthenticated, Revoked => revoked,
                KeyTaken => key_taken, TooMany => too_many, NotFound => not_found,
                NotAConnection => not_a_connection, Unreadable => unreadable,
                BadRequest => bad_request,
            })
        }
        ErrorCode::ConnectionRefused(code) => {
            pick!(workspace.connection_refused, &code.why, ErrorCodeConnectionRefusedWhy {
                Refused => refused, NoSocket => no_socket,
            })
        }
        ErrorCode::CloudRefused(code) => {
            let table = workspace.cloud_refused;
            match &code.why {
                ErrorCodeCloudRefusedWhy::HandleTaken => {
                    Some(table.handle_taken(code.handle.as_deref()))
                }
                why => pick!(table, why, ErrorCodeCloudRefusedWhy {
                    Unreachable => unreachable, SignedOut => signed_out,
                    NameMalformed => name_malformed, HandleMalformed => handle_malformed,
                    PictureUnreadable => picture_unreadable, PictureTooLarge => picture_too_large,
                    Confirm => confirm, SignInAgain => sign_in_again, SoleOwner => sole_owner,
                    Gone => gone, AnotherAccount => another_account, Refused => refused,
                    HandleTaken => refused,
                }),
            }
        }
        ErrorCode::InstructionsRefused(code) => match (code.why.as_str(), code.most) {
            ("long", Some(most)) => Some(said.instructions_too_long(most as f64)),
            _ => None,
        },
        ErrorCode::TaskRefused(code) => {
            pick!(general.task_refused, &code.why, ErrorCodeTaskRefusedWhy {
                Merged => merged, BranchGone => branch_gone, Abandoned => abandoned,
                NoTitle => no_title, TitleTooLong => title_too_long, FolderInUse => folder_in_use,
                FolderInWay => folder_in_way, NoLead => no_lead, PullOpen => pull_open,
                NoBoard => no_board,
            })
        }
        ErrorCode::ShipRefused(code) => {
            pick!(general.ship_refused, &code.why, ErrorCodeShipRefusedWhy {
                Held => held, Working => working, Nothing => nothing, NotShipping => not_shipping,
                Merging => merging,
            })
        }
        ErrorCode::CantMerge(code) => {
            let files = refs(&code.files);
            let of = &Merge {
                into: code.into.as_deref(),
                files: &files,
                detail: &code.detail,
                change: code.change.as_deref(),
            };
            pick!(general.cant_merge, &code.why, ErrorCodeCantMergeWhy {
                PullRequest => pull_request(), Settled => settled(), Changed => changed(),
                Conflicts => conflicts(of), Resolving => resolving(of), Busy => busy(of),
                Submodule => submodule(of), Unreadable => unreadable(), Untracked => untracked(of),
                Moved => moved(of), Missing => missing(), Nothing => nothing(of),
                Astray => astray(of),
            })
        }
        ErrorCode::NotInWorkspace(code) => {
            let (name, said) = (code.name.as_str(), as_said(code.said.as_deref()));
            pick!(general.not_in_workspace, &code.why, ErrorCodeNotInWorkspaceWhy {
                Unsent => unsent(name), Kept => kept(name), Old => old(name),
                SignIn => sign_in(name, &said), Push => push(name, &said),
            })
        }
        ErrorCode::NoChangeToOpen(code) => {
            let files = match &code.paths {
                Some(paths) => general.five_of(&refs(paths)),
                None => code.files.clone().unwrap_or_default(),
            };
            let branch = code.branch.as_deref().unwrap_or_default();
            let on = code.on.as_deref().unwrap_or_default();
            pick!(general.no_change_to_open, &code.why, ErrorCodeNoChangeToOpenWhy {
                Working => working(), Settled => settled(), Opened => opened(),
                Nothing => nothing(), Uncommitted => uncommitted(&files),
                Conflicts => conflicts(&files), Elsewhere => elsewhere(branch, on),
            })
        }
        ErrorCode::FolderRefused(code) => {
            let names = code.names.as_deref().map(refs);
            let of = &Folder {
                folder: &code.folder,
                r#in: code.r#in.as_deref(),
                count: code.count.map(|count| count.0),
                names: names.as_deref(),
            };
            pick!(project.folder_refused, &code.why, ErrorCodeFolderRefusedWhy {
                Unreadable => unreadable(of), TooWide => too_wide(of), TooMany => too_many(of),
                BrokenRepository => broken_repository(of),
                RepositoriesInside => repositories_inside(of), Taken => taken(of),
            })
        }
        ErrorCode::CloneRefused(code) => {
            let of = &Remote {
                remote: &code.remote,
                host: &code.host,
            };
            pick!(project.clone_refused, &code.why, ErrorCodeCloneRefusedWhy {
                Sso => sso(of), NotFound => not_found(of), Unreachable => unreachable(of),
                Failed => failed(of),
            })
        }
        ErrorCode::PublishRefused(code) => {
            let of = &Remote {
                remote: &code.remote,
                host: text(&code.host),
            };
            pick!(project.publish_refused, &code.why, ErrorCodePublishRefusedWhy {
                HasRemote => has_remote(of), Taken => taken(of), PushFailed => push_failed(of),
            })
        }
        ErrorCode::RepositoryRefused(code) => {
            pick!(project.repository_refused, &code.why, ErrorCodeRepositoryRefusedWhy {
                Taken => taken(text(&code.name), text(&code.r#in)), NoName => no_name,
            })
        }
        ErrorCode::ProjectRefused(code) => {
            pick!(project.project_refused, &code.why, ErrorCodeProjectRefusedWhy {
                NoName => no_name, LastRepository => last_repository, NoRole => no_role,
                NotAFork => not_a_fork, NoUpstreamAccess => no_upstream_access,
                IdTaken => id_taken, BadSetup => bad_setup,
            })
        }
        ErrorCode::DocumentRefused(code) => {
            pick!(project.document_refused, &code.why, ErrorCodeDocumentRefusedWhy {
                NotMarkdown => not_markdown, Outside => outside, TooLarge => too_large,
            })
        }
        ErrorCode::TableRefused(code) => {
            pick!(project.table_refused, &code.why, ErrorCodeTableRefusedWhy {
                NotTable => not_table, Outside => outside, TooLarge => too_large,
                Broken => broken(code.line.map(|line| line as f64)),
            })
        }
        ErrorCode::ImageRefused(code) => {
            let of = &Image {
                name: code.name.as_deref(),
                mb: (limits::IMAGE_BYTES / MB) as f64,
                count: limits::IMAGES as f64,
            };
            pick!(project.image_refused, &code.why, ErrorCodeImageRefusedWhy {
                Unsupported => unsupported(of), TooLarge => too_large(of), TooMany => too_many(of),
                Missing => missing(of), Unkept => unkept(),
            })
        }
        ErrorCode::FileRefused(code) => {
            let of = &Sent {
                name: code.name.as_deref(),
                mb: (limits::FILE_BYTES / MB) as f64,
                entries: limits::FOLDER_ENTRIES as f64,
                count: limits::FILES as f64,
                total: (limits::FILES_BYTES / MB) as f64,
            };
            pick!(project.file_refused, &code.why, ErrorCodeFileRefusedWhy {
                TooLarge => too_large(of), TooManyFiles => too_many_files(of),
                TooMany => too_many(of), TooMuch => too_much(of), Unreadable => unreadable(of),
                Missing => missing(of), Nowhere => nowhere(), Gone => gone(), InWay => in_way(),
            })
        }
        ErrorCode::ConnectorFailed(code) => {
            let of = &Failed {
                service: &code.service,
                said: text(&code.said),
            };
            pick!(host.connector_failed, &code.why, ErrorCodeConnectorFailedWhy {
                Unauthorized => unauthorized(of), Forbidden => forbidden(of),
                NotFound => not_found(of), RateLimited => rate_limited(of),
                Unreachable => unreachable(of), Rejected => rejected(of),
                InvalidResponse => invalid_response(of),
            })
        }
        ErrorCode::PushRefused(code) => {
            let needs: Option<Vec<&str>> =
                (code.needs.as_ref()).map(|all| all.iter().map(|need| need.as_str()).collect());
            let at = text(&code.host);
            let of = &Push {
                remote: &code.remote,
                host: at,
                r#where: if at.is_empty() { &code.remote } else { at },
                said: text(&code.said),
                needs: needs.as_deref(),
            };
            pick!(host.push_refused, &code.why, ErrorCodePushRefusedWhy {
                Behind => behind(of), Denied => denied(of), Forbidden => forbidden(of),
                Protected => protected(of), Unreachable => unreachable(of),
                Unanswered => unanswered(of), Refused => refused(of), Failed => failed(of),
                Moved => moved(of), Never => never(of),
                ContributorForcePush => contributor_force_push(of),
                MaintainerEditsDisabled => maintainer_edits_disabled(of),
                ForkGone => fork_gone(of), Unplaced => unplaced(of),
                NoPushAddress => no_push_address(of), SignInDenied => sign_in_denied(),
                SignInForbidden => sign_in_forbidden(), Queued => queued(of),
            })
        }
        ErrorCode::AccountRefused(code) => {
            pick!(host.account_refused, &code.why, ErrorCodeAccountRefusedWhy {
                NoRoom => no_room, NotAFolder => not_a_folder, Usual => usual, Taken => taken,
                NoName => no_name, One => one, NoTerminal => no_terminal, Host => host,
                NoSignOut => no_sign_out,
            })
        }
        ErrorCode::DraftClosed(code) => match &code.state {
            None => said.draft_closed.said(),
            Some(state) => {
                pick!(host.draft_closed, state, ErrorCodeDraftClosedState {
                    Filed => filed, Discarded => discarded, Filing => filing,
                })
            }
        },
        ErrorCode::ChangesClosed(code) => match &code.state {
            None => said.changes_closed.said(),
            Some(state) => {
                pick!(host.changes_closed, state, ErrorCodeChangesClosedState {
                    Applied => applied, Discarded => discarded, Applying => applying,
                })
            }
        },
        ErrorCode::ReviewDraftClosed(code) => match &code.state {
            None => said.review_draft_closed.said(),
            Some(state) => {
                pick!(host.review_draft_closed, state, ErrorCodeReviewDraftClosedState {
                    Posted => posted, Discarded => discarded, Posting => posting,
                })
            }
        },
        ErrorCode::ReviewDraftIncomplete(code) => {
            pick!(host.review_draft_incomplete, &code.missing, ErrorCodeReviewDraftIncompleteMissing {
                Verdict => verdict, Summary => summary, Comment => comment,
            })
        }
        ErrorCode::PairingRefused(code) => {
            pick!(workspace.pairing_refused, &code.why, ErrorCodePairingRefusedWhy {
                Code => code, TooMany => too_many, Unreachable => unreachable,
            })
        }
        ErrorCode::ApprovalRefused(code) => {
            pick!(workspace.approval_refused, &code.why, ErrorCodeApprovalRefusedWhy {
                Unverified => unverified, Unavailable => unavailable, KeyRefused => key_refused,
                Mismatch => mismatch, NotNeeded => not_needed,
            })
        }
        ErrorCode::ApproverRefused(code) => {
            pick!(workspace.approver_refused, &code.why, ErrorCodeApproverRefusedWhy {
                Enrollment => enrollment, OtherDevice => other_device, Device => device,
                Proof => proof, KeyTaken => key_taken, Attestation => attestation,
                AttestationUnavailable => attestation_unavailable, NotFound => not_found,
                Revoked => revoked,
            })
        }
        ErrorCode::PhonesRefused(code) => {
            pick!(workspace.phones_refused, &code.why, ErrorCodePhonesRefusedWhy {
                Unsaved => unsaved, Certificate => certificate, PortTaken => port_taken,
                ShutUnsaved => shut_unsaved,
            })
        }
        ErrorCode::RelayRefused(code) => {
            pick!(workspace.relay_refused, &code.why, ErrorCodeRelayRefusedWhy {
                Unsaved => unsaved, Key => key,
            })
        }
        ErrorCode::WorkersOff(code) => {
            pick!(workspace.workers_off, &code.why, ErrorCodeWorkersOffWhy {
                None => none, Certificates => certificates, Operator => operator,
            })
        }
        ErrorCode::FolderSnapshotRefused(code) => {
            pick!(workspace.folder_snapshot_refused, &code.why, ErrorCodeFolderSnapshotRefusedWhy {
                Downloading => downloading, Unavailable => unavailable, Unstaged => unstaged,
                Moved => moved, Unverified => unverified, Behind => behind,
                WorkerSaid => worker_said,
            })
        }
        ErrorCode::AgentConnectionRefused(code) => {
            pick!(workspace.agent_connection_refused, &code.why, ErrorCodeAgentConnectionRefusedWhy {
                Active => active, Unsaved => unsaved, Unsupported => unsupported,
                Invalid => invalid, Shell => shell, Modes => modes, Checking => checking,
                NotSaved => not_saved, Blocked => blocked,
            })
        }
        ErrorCode::GoalRefused(code) => {
            pick!(workspace.goal_refused, &code.why, ErrorCodeGoalRefusedWhy {
                NotTask => not_task, Length => length(limits::GOAL as f64), Closed => closed,
                Attachments => attachments,
            })
        }
        ErrorCode::PresetRefused(code) => {
            pick!(work.preset_refused, &code.why, ErrorCodePresetRefusedWhy {
                NothingKept => nothing_kept, NameTaken => name_taken(text(&code.name)),
            })
        }
        ErrorCode::MergeReviewRefused(code) => {
            pick!(work.merge_review_refused, &code.why, ErrorCodeMergeReviewRefusedWhy {
                NoneWaiting => none_waiting, NoLead => no_lead, TaskGone => task_gone,
                NoReviewer => no_reviewer, SavedWaiting => saved_waiting, Merged => merged,
            })
        }
        ErrorCode::SkillRefused(code) => {
            pick!(work.skill_refused, &code.why, ErrorCodeSkillRefusedWhy {
                Off => off, NotGithub => not_github(text(&code.source)),
            })
        }
        ErrorCode::ServerRefused(code) => {
            let agents = list(&code.agents);
            let of = &Server {
                name: text(&code.name),
                agents: &agents,
            };
            pick!(work.server_refused, &code.why, ErrorCodeServerRefusedWhy {
                NotRead => not_read(), NotInRepository => not_in_repository(of),
                NotHad => not_had(of), Unchanged => unchanged(), NoAgent => no_agent(),
                BadName => bad_name(), Althar => althar(), Nowhere => nowhere(), Both => both(),
                Scheme => scheme(), Arguments => arguments(), Variables => variables(),
                Headers => headers(), BadVariable => bad_variable(of), BadHeader => bad_header(of),
                Taken => taken(of),
            })
        }
        ErrorCode::UndoRefused(code) => {
            let why = pick!(work.undo_refused, &code.why, ErrorCodeUndoRefusedWhy {
                StopFirst => stop_first, NotUndoable => not_undoable, Busy => busy,
                SharedFolder => shared_folder, Unread => unread, NoCheckpoint => no_checkpoint,
                IncompleteCheckpoint => incomplete_checkpoint, FoldersMoved => folders_moved,
                EditedBetween => edited_between, Changed => changed, Outside => outside,
                FolderChanged => folder_changed, FileChanged => file_changed,
                Unchecked => unchecked, BranchChanged => branch_changed, Edited => edited,
                Staged => staged, Link => link, Unrestored => unrestored,
                InterruptedBranch => interrupted_branch, InterruptedFiles => interrupted_files,
            })?;
            Some(work.undo_files(&why, &refs(&code.files)))
        }
        ErrorCode::BranchRefused(code) => {
            let of = &Branch {
                repository: text(&code.repository),
                branch: text(&code.branch),
                r#where: text(&code.r#where),
                said: text(&code.said),
            };
            pick!(work.branch_refused, &code.why, ErrorCodeBranchRefusedWhy {
                NoClone => no_clone(of), BadName => bad_name(of),
                NotConnected => not_connected(of), Unreachable => unreachable(of),
                BranchesUnread => branches_unread(of), Unread => unread(of),
                NotTaken => not_taken(of),
            })
        }
        ErrorCode::ScreenshotsRefused(code) => {
            pick!(work.screenshots_refused, &code.why, ErrorCodeScreenshotsRefusedWhy {
                Unkept => unkept(text(&code.caption)), AllLeftOut => all_left_out, None => none,
                NoPictures => no_pictures(text(&code.service), text(&code.noun)),
            })
        }
        ErrorCode::AttachRefused(code) => {
            let (files, repositories) = (
                general.five_of(&list(&code.files)),
                list(&code.repositories),
            );
            let of = &Attach {
                name: text(&code.name),
                state: text(&code.state),
                branch: text(&code.branch),
                path: text(&code.path),
                pushes: text(&code.pushes),
                task: text(&code.task),
                files: &files,
                repositories: &repositories,
                said: text(&code.said),
            };
            pick!(work.attach_refused, &code.why, ErrorCodeAttachRefusedWhy {
                TaskClosed => task_closed(of), LinkUnconnected => link_unconnected(),
                NotAPullRequest => not_a_pull_request(), OtherRepository => other_repository(of),
                NoNumber => no_number(), RepositoryUnconnected => repository_unconnected(),
                Several => several(of), NotThere => not_there(), HostSaid => host_said(of),
                Closed => closed(of), Unplaced => unplaced(of), ForkGone => fork_gone(of),
                EditsDisabled => edits_disabled(of), CantPush => cant_push(of),
                Elsewhere => elsewhere(of), Followed => followed(of), SentTo => sent_to(of),
                Unfetched => unfetched(of), BranchTaken => branch_taken(of),
                LeadWorking => lead_working(of), Uncommitted => uncommitted(of),
                Conflicts => conflicts(of),
            })
        }
        ErrorCode::ReviewRefused(code) => {
            let repositories = list(&code.repositories);
            let of = &Review {
                name: text(&code.name),
                state: text(&code.state),
                path: text(&code.path),
                repositories: &repositories,
                said: text(&code.said),
            };
            pick!(work.review_refused, &code.why, ErrorCodeReviewRefusedWhy {
                LinkUnconnected => link_unconnected(), NotAPullRequest => not_a_pull_request(),
                OtherRepository => other_repository(of), NoNumber => no_number(),
                RepositoryUnconnected => repository_unconnected(), Several => several(of),
                NotThere => not_there(), HostSaid => host_said(of), Unsupported => unsupported(),
                Closed => closed(of), Unfetched => unfetched(of), HeadMoved => head_moved(of),
                NoAgent => no_agent(), Settled => settled(), NothingToRun => nothing_to_run(),
                CopyElsewhere => copy_elsewhere(), NothingRuns => nothing_runs(),
            })
        }
        ErrorCode::RepositoriesNeeded(code) => {
            let choices = refs(&code.choices);
            let said = project.repositories_needed;
            Some(match code.unknown.is_empty() {
                true => said.which(&choices),
                false => said.no_such(&refs(&code.unknown), &choices),
            })
        }
        ErrorCode::NoteRefused(code) => {
            let said = project.note_refused;
            let most = code.most.map(|most| most as f64);
            match code.why {
                ErrorCodeNoteRefusedWhy::Empty => at(said.empty),
                ErrorCodeNoteRefusedWhy::Long => Some(said.long(most?)),
                ErrorCodeNoteRefusedWhy::Full => Some(said.full(most?)),
                ErrorCodeNoteRefusedWhy::Unknown(_) => None,
            }
        }
        ErrorCode::RuleOnAnotherList(code) => match &code.list {
            ErrorCodeRuleOnAnotherListList::Unknown(_) => None,
            list => Some(said.rule_on_another_list(&code.pattern, list.as_str(), code.exact)),
        },
        ErrorCode::OpenElsewhere(code) => {
            // The tools that may hold a conversation brought into a thread, by the name the person knows them by.
            let tool = match code.agent {
                ErrorCodeOpenElsewhereAgent::ClaudeCode => "Claude Code",
                ErrorCodeOpenElsewhereAgent::Codex => "Codex",
                ErrorCodeOpenElsewhereAgent::Unknown(_) => return None,
            };
            Some(said.open_elsewhere(tool))
        }
        ErrorCode::ApprovalRequired(_) => at(workspace.approval_required),
        ErrorCode::ApprovalExpired(_) => at(workspace.approval_expired),
        ErrorCode::ApprovalStale(_) => at(workspace.approval_stale),
        ErrorCode::ApprovalNotEnrolled(_) => at(workspace.approval_not_enrolled),
        ErrorCode::ChangeRefused(code) => change_refused(code),
        ErrorCode::LaunchRefused(code) => launch_refused(code),
        ErrorCode::PlacementRefused(code) => placement_refused(code),
        // What names the workspace's computer, or says what git or a worker's manager said, only the workspace can say.
        ErrorCode::CliSignedOut(_)
        | ErrorCode::GitFailed(_)
        | ErrorCode::WorkerRefused(_)
        | ErrorCode::Unknown(_) => None,
    }
}

fn change_refused(code: &ErrorCodeChangeRefused) -> Option<String> {
    let work = words().errors.work;
    if code.why == ErrorCodeChangeRefusedWhy::WorkerRepositories {
        return Some(work.repositories(None, code.count? as f64, code.most? as f64));
    }
    let repositories = list(&code.repositories);
    let of = &Change {
        name: text(&code.name),
        repository: text(&code.repository),
        repositories: &repositories,
        branch: text(&code.branch),
    };
    pick!(work.change_refused, &code.why, ErrorCodeChangeRefusedWhy {
        QueueHeld => queue_held(), TaskGone => task_gone(), MergeLine => merge_line(),
        Unnamed => unnamed(), NoWorktree => no_worktree(), NoRepository => no_repository(of),
        NameTaken => name_taken(of), NothingBelow => nothing_below(of),
        NothingWaited => nothing_waited(of), StacksAndWaits => stacks_and_waits(),
        BranchTaken => branch_taken(of), ReviewStays => review_stays(),
        ReviewFromPullRequest => review_from_pull_request(),
        NoReviewerModel => no_reviewer_model(of) ; WorkerRepositories
    })
}

/// Why it can't run as asked; what names the workspace's computer, and what a worker or a fetch said, the workspace says.
fn launch_refused(code: &ErrorCodeLaunchRefused) -> Option<String> {
    let work = words().errors.work;
    let repositories = list(&code.repositories);
    let of = &Launch {
        repository: text(&code.repository),
        repositories: &repositories,
        in_task: code.task == Some(true),
        runnable: text(&code.runnable),
        worker: text(&code.worker),
        on: code.on.as_deref(),
    };
    pick!(work.launch_refused, &code.why, ErrorCodeLaunchRefusedWhy {
        NoRepositoryNamed => no_repository_named(of), BranchInWorktree => branch_in_worktree(),
        Aside => aside(), TaskNotHere => task_not_here(), RunnableGone => runnable_gone(),
        TaskRepositoryNotHere => task_repository_not_here(), NoWayToRun => no_way_to_run(of),
        WorkerOld => worker_old(of), WorkerTaken => worker_taken(of),
        ProjectRemoved => project_removed(), OtherRepository => other_repository(of),
        WhichRepository => which_repository(of), WhichRepositoryIn => which_repository_in(of),
        PreviewStopped => preview_stopped(),
        PreviewUnreached => preview_unreached(code.port? as f64),
        WorkerNoTask => worker_no_task(of), NoWorktreeForWorker => no_worktree_for_worker(),
        WorkerNoTerminals => worker_no_terminals(of), ProjectOffComputer => project_off_computer(),
        TaskOffComputer => task_off_computer() ; ProjectNotHere ; RepositoryNotHere ; WorkerRefused
        ; WorkerSaid ; Unfetched ; NoneToKeep ; NoneToRunIn
    })
}

/// Where a task runs that can't be as asked, by why: as a worker's check or the task's plan says it, by the worker's
/// name.
fn placement_refused(code: &ErrorCodePlacementRefused) -> Option<String> {
    use ErrorCodePlacementRefusedWhy as Why;
    let work = words().errors.work;
    let (said, plan, worker) = (work.placement_refused, work.plan_unfit, work.worker_unfit);
    let name = code.name.as_deref().unwrap_or(work.that_worker);
    let home = code.workspace.as_deref().unwrap_or(work.the_workspace);
    Some(match &code.why {
        Why::Aside => said.aside.to_owned(),
        Why::NoneFree => said.none_free.to_owned(),
        Why::Started => said.started.to_owned(),
        Why::NotUnderWay => said.not_under_way.to_owned(),
        Why::NotBroughtBack => said.not_brought_back(name),
        // Connected, its work there is the task's newest: never left behind, so the task stays with it until it comes
        // back.
        Why::KeptThere => said.kept_there(name, code.problem.as_deref()),
        Why::OnWorker => said.on_worker(name, home),
        Why::UpdateWorkspace => plan.unknown.to_owned(),
        Why::Workspace => plan.workspace(home),
        Why::Review => plan.review(home),
        Why::Local => plan.local.to_owned(),
        Why::Repositories => work.repositories(
            code.name.as_deref(),
            code.count.unwrap_or(0) as f64,
            code.most.unwrap_or(1) as f64,
        ),
        Why::Lead => worker.lead.to_owned(),
        Why::Gone => worker.gone(name),
        Why::Busy => worker.busy(name),
        Why::Full => worker.full(name),
        Why::Unchecked => worker.unchecked(name),
        Why::Git => worker.git(name),
        Why::Agent => worker.agent(name),
        Why::SignedOut => worker.signed_out(name),
        Why::AgentStarts => worker.agent_starts(name, code.problem.as_deref()),
        Why::Sandbox => worker.sandbox(name, text(&code.problem)),
        Why::Disk => worker.disk(name, code.free_mib?.0 / 1024.0),
        Why::Model => work.worker_model(name, text(&code.model)),
        Why::Fetch => cant_fetch_words(
            name,
            (code.repository.as_deref()).unwrap_or(work.project_repository),
            code.host.as_deref(),
            text(&code.problem),
            code.sign_in.as_deref(),
        ),
        Why::CloseFailed | Why::Unknown(_) => return None,
    })
}

/// Why a worker can't fetch a repository from its code host, in sentences: what git said there, and how to sign it in.
pub fn cant_fetch_words(
    name: &str,
    repository: &str,
    host: Option<&str>,
    problem: &str,
    sign_in: Option<&[String]>,
) -> String {
    let space = |c: char| c.is_whitespace() || c == '\u{feff}';
    let sign_in = sign_in.map(refs);
    words().errors.work.cant_fetch(
        name,
        &ErrorsWorkCantFetchArg1 {
            repository,
            host,
            // Without the stops and spaces it ends in: the sentence has its own.
            said: (problem.trim_end_matches(|c: char| c == '.' || space(c))).trim_matches(space),
            sign_in: sign_in.as_deref(),
        },
    )
}

/// What a client says of a workspace of another major version than its own: which of the two to update.
pub(crate) fn version_words(home: i64, client: i64) -> &'static str {
    let version = words().errors.general.version;
    match home.cmp(&client) {
        std::cmp::Ordering::Equal => version.split,
        std::cmp::Ordering::Greater => version.newer_workspace,
        std::cmp::Ordering::Less => version.older_workspace,
    }
}

/// What isn't there any more, by what the workspace says it is: `thing` where it doesn't say, and its own words for
/// what a workspace's workers and windows elsewhere ask of it.
fn not_found(what: Option<&ErrorCodeNotFoundWhat>, name: Option<&str>) -> Option<String> {
    use ErrorCodeNotFoundWhat as What;
    let general = words().errors.general;
    let gone = general.gone;
    let own = general.gone_own_way;
    let name = name.unwrap_or_default();
    let Some(what) = what else {
        return Some(gone.thing.to_owned());
    };
    Some(match what {
        What::Project => gone.project.to_owned(),
        What::Task => gone.task.to_owned(),
        What::Worktree => gone.worktree.to_owned(),
        What::Message => gone.message.to_owned(),
        What::Plan => gone.plan.to_owned(),
        What::Automation => gone.automation.to_owned(),
        What::Call => gone.call.to_owned(),
        What::Agent => gone.agent.to_owned(),
        What::Folder => gone.folder.to_owned(),
        What::Account => gone.account.to_owned(),
        What::Repository => gone.repository.to_owned(),
        What::Output => gone.output.to_owned(),
        What::Document => gone.document.to_owned(),
        What::File => gone.file.to_owned(),
        What::Note => gone.note.to_owned(),
        What::Preset => gone.preset.to_owned(),
        What::Helper => gone.helper.to_owned(),
        What::Change => gone.change.to_owned(),
        What::Remote => own.remote(),
        What::Picture => own.picture(),
        What::Snapshot => own.snapshot(),
        What::Preview => own.preview(),
        What::OfferedModel => own.offered_model(),
        What::Worker => own.worker(),
        What::ProjectHere => own.project_here(),
        What::WorkerFile => own.worker_file(),
        What::TaskFile => own.task_file(name),
        What::Terminal => own.terminal(name),
        // `unknown`, and what a newer workspace says, is said by the workspace.
        _ => return None,
    })
}
