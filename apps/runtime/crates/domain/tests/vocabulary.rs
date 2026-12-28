//! The vocabularies, as packages/domain/tests/states/vocabulary.test.ts holds the TypeScript's: distinct snake_case
//! words, and nothing else; read and written as their words.

use std::collections::HashSet;

use althar_domain::*;

/// Checks one vocabulary: its words distinct and in snake_case, each read back as itself, and a word it hasn't
/// refused, by every way of reading one.
fn holds_its_words_and_nothing_else<
    V: Vocabulary + serde::Serialize + serde::de::DeserializeOwned,
>() {
    assert!(V::ALL.len() > 1, "{}", V::NAME);
    let words: HashSet<&str> = V::ALL.iter().map(|word| word.as_str()).collect();
    assert_eq!(words.len(), V::ALL.len(), "{}", V::NAME);
    for &word in V::ALL {
        let written = word.as_str();
        assert!(snake_case(written), "{}: {written}", V::NAME);
        assert_eq!(V::from_word(written), Some(word));
        assert_eq!(V::from_str(written), Ok(word));
        assert_eq!(word.to_string(), written);
        assert_eq!(
            serde_json::to_string(&word).unwrap(),
            format!("\"{written}\"")
        );
        assert_eq!(
            serde_json::from_str::<V>(&format!("\"{written}\"")).unwrap(),
            word
        );
    }
    let unknown = "not_a_word_in_any_list";
    assert_eq!(V::from_word(unknown), None);
    assert_eq!(
        V::from_str(unknown),
        Err(UnknownWord {
            vocabulary: V::NAME,
            word: unknown.to_owned(),
        })
    );
    assert!(serde_json::from_str::<V>(&format!("\"{unknown}\"")).is_err());
    // Only a string is a word: not its variant's name, nor a map of it, nor a word in another case.
    let first = V::ALL[0].as_str();
    assert!(serde_json::from_str::<V>(&format!("{{\"{first}\":null}}")).is_err());
    assert!(serde_json::from_str::<V>("0").is_err());
    assert_eq!(V::from_word(&first.to_uppercase()), None);
}

fn snake_case(word: &str) -> bool {
    !word.is_empty()
        && word
            .split('_')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase()))
}

macro_rules! each_vocabulary {
    ($($vocabulary:ident),+ $(,)?) => {
        #[test]
        fn holds_distinct_snake_case_words_and_nothing_else() {
            $(holds_its_words_and_nothing_else::<$vocabulary>();)+
            // Every vocabulary the crate generates is checked here.
            let generated = [
                include_str!("../src/generated/vocabulary.rs"),
                include_str!("../src/generated/lifecycles.rs"),
            ];
            let made: usize = generated.iter().map(|file| file.matches("\nvocabulary! {").count()).sum();
            assert_eq!([$($vocabulary::NAME),+].len(), made);
            assert!(made > 30);
        }
    };
}

each_vocabulary!(
    ActorKind,
    RepositoryAccess,
    RepositoryRole,
    ChangeTarget,
    LocationKind,
    LocationState,
    TaskState,
    PlanState,
    RunState,
    RunAttemptState,
    FolderState,
    WorksIn,
    FolderKind,
    OtherTool,
    BroughtKind,
    ExecutionState,
    GraphRevisionCause,
    NodeType,
    NodeState,
    ThreadKind,
    ThreadItemKind,
    InputDisposition,
    UserInputState,
    TurnDeliveryState,
    InstallationStatus,
    AuthMode,
    AccountState,
    AccountStatusSource,
    ProcessPurpose,
    ProcessState,
    ToolKind,
    PermissionRequestState,
    DecisionOutcome,
    DecisionScope,
    FindingSeverity,
    FindingState,
    SnapshotReason,
    HoldReason,
    AttentionKind,
    AttentionState,
    ChangeSetState,
    PullRequestState,
    WorkItemState,
    MutationState,
    ConnectionProduct,
    ConnectionAuth,
    ConnectionCli,
    ConnectionState,
    ExternalKind,
    IssueDraftState,
    IssueChangeState,
    ReviewDraftState,
    AutomationState,
    AutomationPausedBy,
    AutomationOccurrenceCause,
    AutomationOccurrenceState,
    ReviewVerdict,
    ConflictResolutionState,
    ArtifactKind,
    Sensitivity,
    AggregateType,
    NodeAttemptState,
    ProviderSessionState,
);

#[test]
fn keeps_the_words_in_the_order_the_typescript_lists_them() {
    assert_eq!(
        TaskState::WORDS,
        ["draft", "open", "done", "abandoned"].as_slice()
    );
    assert_eq!(TaskState::ALL[2], TaskState::Done);
    assert_eq!(ThreadItemKind::ToolCall.as_str(), "tool_call");
    assert_eq!(
        OtherTool::from_word("t_three_code"),
        Some(OtherTool::TThreeCode)
    );
    assert_eq!(<RunState as Vocabulary>::NAME, "RunState");
}

#[test]
fn says_which_word_it_does_not_have() {
    let unknown = "archived".parse::<TaskState>().unwrap_err();
    assert_eq!(unknown.to_string(), "`archived` isn't a word of TaskState");
    assert_eq!(TaskState::try_from("open"), Ok(TaskState::Open));
    assert_eq!(format!("{:>6}", TaskState::Open), "  open");
    let refused = serde_json::from_str::<TaskState>("\"archived\"").unwrap_err();
    assert!(
        refused.to_string().contains("unknown variant `archived`"),
        "{refused}"
    );
}
