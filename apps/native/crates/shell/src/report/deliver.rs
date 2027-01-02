//! Where a report goes (apps/desktop/src/main/report/deliver.ts). With the Worker's address in the app's config, it is
//! posted there as a form: the report, the screenshot and the logs, as the Worker's contract has them (apps/report).
//! With none, it is saved in Downloads as a zip, shown in the file manager, and a message to Althar's address opens in
//! the person's mail app for them to attach it to.

use std::path::Path;
use std::time::Duration;

use althar_words::words;

use super::bundle::{Assembled, Picture, readable};
use super::zip::{ZipEntry, zip};
use crate::net;

/// How long the Worker has to answer.
const WAIT: Duration = Duration::from_secs(30);

fn picture_name(picture: &Picture) -> &'static str {
    if picture.kind == "image/jpeg" {
        "screenshot.jpg"
    } else {
        "screenshot.png"
    }
}

/// Where reports are posted, where the address is one the app may post to: https, or a local one for `wrangler dev`;
/// the Worker's address alone posts to its /reports.
pub fn report_address(configured: Option<&str>) -> Option<String> {
    let configured = configured?.trim();
    let (scheme, rest) = configured.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return None;
    }
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next().unwrap_or_default()
    } else {
        authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host)
            .split(':')
            .next()
            .unwrap_or_default()
    };
    let local =
        scheme.eq_ignore_ascii_case("http") && ["localhost", "127.0.0.1", "[::1]"].contains(&host);
    if !scheme.eq_ignore_ascii_case("https") && !local {
        return None;
    }
    let path = &rest[authority.len()..];
    Some(if path.is_empty() || path == "/" {
        format!("{}://{authority}/reports", scheme.to_ascii_lowercase())
    } else {
        format!("{}://{authority}{path}", scheme.to_ascii_lowercase())
    })
}

/// The report as the Worker's form takes it, and the content type that names its boundary.
pub fn form(report: &Assembled) -> (Vec<u8>, String) {
    let boundary = format!("----althar{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::new();
    let mut part = |name: &str, file: Option<(&str, &str)>, bytes: &[u8]| {
        body.extend(format!("--{boundary}\r\n").as_bytes());
        match file {
            Some((file, kind)) => body.extend(
                format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{file}\"\r\nContent-Type: {kind}\r\n\r\n").as_bytes(),
            ),
            None => body.extend(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes()),
        }
        body.extend(bytes);
        body.extend(b"\r\n");
    };
    part("report", None, report.json.to_string().as_bytes());
    if let Some(picture) = &report.screenshot {
        part(
            "screenshot",
            Some((picture_name(picture), picture.kind)),
            &picture.bytes,
        );
    }
    if let Some(logs) = &report.logs {
        part("logs", Some(("logs.txt", "text/plain")), logs.as_bytes());
    }
    body.extend(format!("--{boundary}--\r\n").as_bytes());
    (body, format!("multipart/form-data; boundary={boundary}"))
}

/// Posts the report to the Worker; why it didn't go, in words the window shows.
pub fn post(address: &str, report: &Assembled) -> Result<(), String> {
    let said = &words().main.processes.report;
    let (body, kind) = form(report);
    let agent = net::agent_for(address, Some(WAIT));
    let response = agent
        .post(address)
        .header("Content-Type", &kind)
        .config()
        .http_status_as_error(false)
        .build()
        .send(&body[..]);
    let mut response = match response {
        Ok(response) => response,
        Err(ureq::Error::Timeout(_)) => return Err(said.no_answer.to_owned()),
        Err(_) => return Err(said.unreachable.to_owned()),
    };
    let status = response.status().as_u16();
    if status == 429 {
        return Err(said.too_many.to_owned());
    }
    if !(200..300).contains(&status) {
        // What the Worker said went wrong, from its JSON, or its status.
        let refused = response
            .body_mut()
            .read_to_string()
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|said| {
                said.get("error")
                    .and_then(|error| error.as_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| said.answered(f64::from(status)));
        return Err(said.not_taken(&refused));
    }
    Ok(())
}

/// A name for the zip in `folder` that nothing there has yet: althar-report-2026-10-11-1405.zip, then -2, -3.
pub fn zip_name(folder: &Path, at: &jiff::civil::DateTime) -> String {
    let stem = format!(
        "althar-report-{}-{:02}-{:02}-{:02}{:02}",
        at.year(),
        at.month(),
        at.day(),
        at.hour(),
        at.minute()
    );
    (1..)
        .map(|n| {
            if n == 1 {
                format!("{stem}.zip")
            } else {
                format!("{stem}-{n}.zip")
            }
        })
        .find(|name| !folder.join(name).exists())
        .unwrap_or_default()
}

/// What `encodeURIComponent` keeps as it is.
fn uri_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The mail the person sends the zip with: to Althar's address, with what they wrote, cut to what a mailto link holds.
pub fn mailto(to: &str, report: &Assembled, file: &str) -> String {
    let said = &words().main.processes.report;
    let text = report.json["text"].as_str().unwrap_or_default();
    let wrote = if text.chars().count() > 1_500 {
        format!("{}…", text.chars().take(1_500).collect::<String>())
    } else {
        text.to_owned()
    };
    let first = wrote
        .split('\n')
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim().chars().take(80).collect::<String>());
    let subject = said.subject(first.as_deref());
    let body = format!("{wrote}\n\n{}\n", said.attach(file));
    let plain = to.split_once('@').is_some_and(|(name, domain)| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.+-".contains(c))
            && !domain.is_empty()
            && domain
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
    });
    let address = if plain {
        to.to_owned()
    } else {
        uri_component(to)
    };
    format!(
        "mailto:{address}?subject={}&body={}",
        uri_component(&subject),
        uri_component(&body)
    )
}

/// Saves the report as a zip in `folder`; its name.
pub fn save(
    folder: &Path,
    report: &Assembled,
    at: &jiff::civil::DateTime,
) -> std::io::Result<String> {
    let name = zip_name(folder, at);
    let text = readable(report);
    let json = format!(
        "{}\n",
        serde_json::to_string_pretty(&report.json).unwrap_or_default()
    );
    let mut entries = vec![
        ZipEntry {
            name: "report.txt",
            data: text.as_bytes(),
        },
        ZipEntry {
            name: "report.json",
            data: json.as_bytes(),
        },
    ];
    if let Some(logs) = &report.logs {
        entries.push(ZipEntry {
            name: "logs.txt",
            data: logs.as_bytes(),
        });
    }
    if let Some(picture) = &report.screenshot {
        entries.push(ZipEntry {
            name: picture_name(picture),
            data: &picture.bytes,
        });
    }
    std::fs::write(folder.join(&name), zip(&entries, at))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn report() -> Assembled {
        Assembled {
            json: json!({ "version": 1, "text": "It broke\nwhen I pressed it", "app": {}, "context": {} }),
            logs: Some("a log".into()),
            screenshot: None,
        }
    }

    #[test]
    fn posts_only_to_https_or_this_computer_and_to_the_worker_s_reports() {
        assert_eq!(
            report_address(Some("https://reports.althar.ai")).as_deref(),
            Some("https://reports.althar.ai/reports")
        );
        assert_eq!(
            report_address(Some("https://x.dev/custom")).as_deref(),
            Some("https://x.dev/custom")
        );
        assert_eq!(
            report_address(Some("http://127.0.0.1:8787")).as_deref(),
            Some("http://127.0.0.1:8787/reports")
        );
        assert_eq!(report_address(Some("http://example.com")), None);
        assert_eq!(report_address(Some(" ")), None);
        assert_eq!(report_address(None), None);
    }

    #[test]
    fn names_a_zip_nothing_has_yet_and_writes_the_mail_to_send_it_with() {
        let dir = tempfile::tempdir().unwrap();
        let at = jiff::civil::date(2026, 10, 11).at(14, 5, 0, 0);
        let first = save(dir.path(), &report(), &at).unwrap();
        assert_eq!(first, "althar-report-2026-10-11-1405.zip");
        assert_eq!(
            zip_name(dir.path(), &at),
            "althar-report-2026-10-11-1405-2.zip"
        );
        let mail = mailto("reports@althar.ai", &report(), &first);
        assert!(mail.starts_with("mailto:reports@althar.ai?subject="));
        assert!(mail.contains("It%20broke%0Awhen%20I%20pressed%20it"));
    }

    #[test]
    fn makes_the_form_the_worker_takes() {
        let (body, kind) = form(&report());
        let body = String::from_utf8(body).unwrap();
        let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
        assert!(body.starts_with(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"report\"\r\n\r\n{{"
        )));
        assert!(body.contains(
            "name=\"logs\"; filename=\"logs.txt\"\r\nContent-Type: text/plain\r\n\r\na log\r\n"
        ));
        assert!(body.ends_with(&format!("--{boundary}--\r\n")));
    }
}
