//! What is said where a code host or tracker, or the sign-in to one, is refused (`codeWords`,
//! packages/contracts/src/versions/errorWords.ts).

use althar_kit::errors::{ErrorCode as Code, HostRefusal, PersonRequiredWhy};
use althar_words::args::Failed;
use althar_words::words;

/// The words of such a code; none for any other, or one that is said otherwise.
pub fn code_words(code: &Code) -> Option<String> {
    let errors = words().errors;
    let general = &errors.general.codes;
    Some(match code {
        Code::NotConnected { service } => general.not_connected(service.as_deref()),
        Code::CliUnanswered { tool } => general.cli_unanswered(tool),
        Code::CliElsewhere { tool, address } => general.cli_elsewhere(tool, address),
        Code::OtherAccount { login, expected } => general.other_account(login, expected),
        Code::PersonRequired { why } => {
            let table = &general.person_required;
            match why {
                PersonRequiredWhy::Socket => table.socket.to_owned(),
                PersonRequiredWhy::Trackers => table.trackers.to_owned(),
                PersonRequiredWhy::Unknown => return None,
            }
        }
        Code::ConnectorFailed { why, service, said } => {
            let table = &errors.host.connector_failed;
            let of = &Failed {
                service,
                said: said.as_deref().unwrap_or_default(),
            };
            match why {
                HostRefusal::Unauthorized => table.unauthorized(of),
                HostRefusal::Forbidden => table.forbidden(of),
                HostRefusal::NotFound => table.not_found(of),
                HostRefusal::RateLimited => table.rate_limited(of),
                HostRefusal::Unreachable => table.unreachable(of),
                HostRefusal::Rejected => table.rejected(of),
                HostRefusal::InvalidResponse => table.invalid_response(of),
                HostRefusal::Unknown => return None,
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use althar_connectors::errors::{ConnectorFailed, Ended, SignInEnded};
    use althar_rt_place::connections::{
        CliTool, CliUnanswered, ConnectionError, OtherAccount, WouldLoseReach,
    };
    use althar_rt_place::secrets::SecretsUnavailable;
    use althar_rt_store::ReadError;
    use althar_wire::server::Failure;
    use serde_json::{Value, json};

    use crate::errors::connection_failed;

    fn failure(given: &Value) -> ConnectionError {
        let text = |name: &str| given[name].as_str().unwrap_or_default().to_owned();
        let tool = CliTool::from_text(&text("tool"));
        match given["_tag"].as_str() {
            Some("ConnectorFailed") => {
                let failed: ConnectorFailed = serde_json::from_value(given.clone()).unwrap();
                failed.into()
            }
            Some("NotConnected") => ConnectionError::NotConnected {
                product: text("product"),
            },
            Some("SignInUnavailable") => ConnectionError::SignInUnavailable {
                product: text("product"),
            },
            Some("CliUnanswered") => ConnectionError::CliUnanswered(CliUnanswered {
                tool: tool.unwrap(),
                why: text("message"),
            }),
            Some("CliElsewhere") => ConnectionError::CliElsewhere {
                tool: tool.unwrap(),
                address: text("address"),
            },
            Some("OtherAccount") => ConnectionError::OtherAccount(OtherAccount {
                login: text("login"),
                expected: text("expected"),
            }),
            Some("WouldLoseReach") => ConnectionError::WouldLoseReach(WouldLoseReach {
                message: text("message"),
                install: None,
            }),
            Some("SignInEnded") => ConnectionError::Ended(SignInEnded {
                product: serde_json::from_value(given["product"].clone()).unwrap(),
                reason: Ended::Denied,
            }),
            Some("SecretsUnavailable") => ConnectionError::Secrets(SecretsUnavailable {
                reason: text("reason"),
                keyring: given["keyring"] == true,
                unreadable: false,
            }),
            Some("NotFound") => {
                let kind = if given["kind"] == "connection" {
                    "connection"
                } else {
                    "sign-in"
                };
                ReadError::not_found(kind, text("id")).into()
            }
            Some(other) => panic!("no failure {other}"),
            None => ConnectionError::CliSignedOut {
                tool: CliTool::Gh,
                host: "github.com".to_owned(),
            },
        }
    }

    /// Every failure of packages/runtime/tests/connections/connectionWordVectors.test.ts said as the TypeScript says it.
    #[test]
    fn a_connections_failure_is_said_as_the_typescript_says_it() {
        let cases = include_str!("../tests/vectors/connectionWords.json");
        let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 40);
        for case in &cases {
            let given = &case["input"];
            let Failure::Fail(said) = connection_failed("ListConnections")(failure(given)) else {
                panic!("a failure of the call's own")
            };
            let mut said = serde_json::to_value(*said).unwrap();
            let mut theirs = case["output"].clone();
            if given.get("_tag").is_none() {
                // Which computer it is says the system's own word.
                let here = althar_rt_store::device::this_device();
                let message = said["message"].as_str().unwrap().replace(here, "<device>");
                said["message"] = json!(message);
                theirs["code"] = json!({ "_tag": "CliSignedOut" });
            }
            theirs["_tag"] = json!("ApiError");
            assert_eq!(said, theirs, "{given}");
        }
    }
}
