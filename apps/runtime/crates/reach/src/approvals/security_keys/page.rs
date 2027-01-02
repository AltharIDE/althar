//! The page a decision is confirmed on, and the one a key is registered on, as the TypeScript draws them
//! (`permissionApprovalPage`, packages/runtime/src/api/clients/permissionApprovalPage.ts), which writes them here
//! (`permissionApprovalPage.test.ts`, `ALTHAR_WRITE_VECTORS=1`). Each is served with a script and a style of its own that
//! nothing else on it can stand in for, and may reach this workspace alone.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use http_body_util::Full;
use hyper::Response;

use crate::door::Answer;

/// What stands in them for what each page's script and style are known by.
const NONCE: &str = "{{nonce}}";
const APPROVE: &str = include_str!("page/approve.html");
const ENROLL: &str = include_str!("page/enroll.html");

/// Something no one can guess, for one page's own script and style.
fn nonce() -> Option<String> {
    let mut bytes = [0_u8; 18];
    getrandom::fill(&mut bytes).ok()?;
    Some(STANDARD.encode(bytes))
}

/// A page, as it is served.
pub(super) fn served(enrolling: bool) -> Option<Answer> {
    let nonce = nonce()?;
    let page = if enrolling { ENROLL } else { APPROVE };
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; connect-src 'self'; \
         frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    );
    let may = "publickey-credentials-create=(self), publickey-credentials-get=(self)";
    Response::builder()
        .header("content-type", "text/html; charset=utf-8")
        .header("cache-control", "no-store")
        .header("content-security-policy", policy)
        .header("referrer-policy", "no-referrer")
        .header("permissions-policy", may)
        .header("x-content-type-options", "nosniff")
        .header("x-frame-options", "DENY")
        .body(Full::new(Bytes::from(page.replace(NONCE, &nonce))))
        .ok()
}
