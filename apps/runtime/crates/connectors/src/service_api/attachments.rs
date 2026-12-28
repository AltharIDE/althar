//! A file put on an issue: uploaded where the service takes it, and linked from the issue where the two are apart.

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::client::Client;
use super::{ApiRequest, ApiResponse, ServiceApi as _};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Http, without_trailing_slashes};
use crate::model::{PictureUpload, Product};
use crate::products::escapes::encode_component;
use crate::products::info_of;
use crate::trackers::linear::upload::upload_to_linear;

/// How big an attachment may be, in bytes.
const ATTACHMENT_LIMIT: usize = 5 * 1024 * 1024;

althar_kit::js::patterns! {
    /// A type without parameters.
    MEDIA_TYPE = new(r"^[\w!#$&^.+-]+\/[\w!#$&^.+-]+$");
    /// A repository's issue.
    NUMBERED = new(r"^(.+)#(\d+)$");
}

impl Client {
    fn rejected(&self, message: &str) -> ConnectorFailed {
        ConnectorFailed::new(self.product, Reason::Rejected, message)
    }

    pub(super) async fn attach(
        &self,
        issue: &str,
        filename: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<ApiResponse, ConnectorFailed> {
        if bytes.len() > ATTACHMENT_LIMIT {
            return Err(self.rejected("An issue attachment is at most 5 MiB."));
        }
        let unsafe_name = filename.contains(['\r', '\n', '"', '\\', '/']);
        if filename.is_empty() || unsafe_name || !MEDIA_TYPE.test(media_type) {
            let why = "Give a plain filename and a MIME type without parameters.";
            return Err(self.rejected(why));
        }
        match self.product {
            Product::Linear => {
                upload_to_linear(self, &self.options, issue, filename, media_type, bytes).await
            }
            Product::GitHub | Product::GitLab => {
                self.attach_by_link(issue, filename, media_type, bytes)
                    .await
            }
            Product::JiraCloud | Product::JiraDataCenter | Product::Trello | Product::ClickUp => {
                self.attach_as_form(issue, filename, media_type, bytes)
                    .await
            }
            Product::BitbucketCloud | Product::BitbucketDataCenter => {
                Err(self.rejected("This product has no issue attachment upload API."))
            }
        }
    }

    /// Uploaded as a picture for the repository is, and linked from a comment on the issue.
    async fn attach_by_link(
        &self,
        issue: &str,
        filename: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<ApiResponse, ConnectorFailed> {
        let Some([_, Some(repository), Some(number)]) = NUMBERED.exec::<3>(issue) else {
            return Err(self.rejected("An issue attachment needs its repository and issue number."));
        };
        let made = info_of(self.product)
            .make
            .and_then(|make| make(self.options.clone()).host);
        let nowhere =
            || self.rejected("This server does not expose a supported file-upload endpoint.");
        let host = made.ok_or_else(nowhere)?;
        let path: Vec<String> = repository.split('/').map(str::to_owned).collect();
        let on = host.repository(&path).await?;
        if !host.capabilities().pictures {
            return Err(nowhere());
        }
        let picture = PictureUpload {
            name: filename.to_owned(),
            media_type: media_type.to_owned(),
            bytes: bytes.to_vec(),
        };
        let url = host
            .upload_picture(&on, &picture)
            .ok_or_else(nowhere)?
            .await?;
        let path = match self.product {
            Product::GitHub => format!("/repos/{repository}/issues/{number}/comments"),
            _ => {
                let project = encode_component(repository);
                format!("/projects/{project}/issues/{number}/notes")
            }
        };
        let named = filename.replace(['[', ']'], "");
        let link = ApiRequest {
            method: Some("POST".to_owned()),
            path: Some(path),
            body: Some(json!({ "body": format!("[{named}]({url})") })),
            ..ApiRequest::default()
        };
        self.request(&link).await.map_err(|_| {
            let why = "The file was uploaded, but its issue comment was not confirmed. Read the issue before trying again.";
            ConnectorFailed::new(self.product, Reason::InvalidResponse, why)
        })?;
        Ok(ApiResponse {
            status: 201,
            body: json!({ "filename": filename, "url": url, "linked": true }),
            next: None,
        })
    }

    /// Sent to the issue itself, as a form's file.
    async fn attach_as_form(
        &self,
        issue: &str,
        filename: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<ApiResponse, ConnectorFailed> {
        let hash: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let boundary = format!("althar-{}", hash.get(..24).unwrap_or(&hash));
        let issue = encode_component(issue);
        let (field, path) = match self.product {
            Product::Trello => ("file", format!("/cards/{issue}/attachments")),
            Product::ClickUp => ("attachment", format!("/task/{issue}/attachment")),
            _ => ("file", format!("/issue/{issue}/attachments")),
        };
        let mut form = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: {media_type}\r\n\r\n"
        )
        .into_bytes();
        form.extend_from_slice(bytes);
        form.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let http = Http::new(self.product, &self.options);
        let http = match self.product {
            Product::Trello | Product::ClickUp => http,
            // Atlassian's guard against a form a page sends unasked.
            _ => http.with_headers(&[("x-atlassian-token", "no-check")]),
        };
        let at = format!("{}{path}", without_trailing_slashes(&self.options.api_url));
        let media_type = format!("multipart/form-data; boundary={boundary}");
        let body: Value = http.upload(&at, &form, &media_type).await?;
        Ok(ApiResponse {
            status: 201,
            body,
            next: None,
        })
    }
}
