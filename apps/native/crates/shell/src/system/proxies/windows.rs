//! Windows' internet settings, asked through WinHTTP, in Chromium's order: a script found by itself where they say to look
//! for one, the script they name, then the proxies they name.

use std::ffi::c_void;
use std::ptr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use url::Url;
use windows_sys::Win32::Foundation::{GetLastError, GlobalFree};
use windows_sys::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_LOGIN_FAILURE, WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY,
    WINHTTP_AUTO_DETECT_TYPE_DHCP, WINHTTP_AUTO_DETECT_TYPE_DNS_A, WINHTTP_AUTOPROXY_AUTO_DETECT,
    WINHTTP_AUTOPROXY_CONFIG_URL, WINHTTP_AUTOPROXY_OPTIONS, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG,
    WINHTTP_PROXY_INFO, WinHttpCloseHandle, WinHttpGetIEProxyConfigForCurrentUser,
    WinHttpGetProxyForUrl, WinHttpOpen, WinHttpSetTimeouts,
};
use windows_sys::core::PWSTR;

use super::{DIRECT, listed, passed_over};

/// How long a network with no script of its own isn't looked through for one again: it takes seconds to say so.
const LOOKS_AGAIN: Duration = Duration::from_secs(5 * 60);

pub fn for_address(address: &str) -> Option<Vec<String>> {
    let settings = Settings::now()?;
    let url = Url::parse(address).ok()?;
    if settings.finds && !lately_unfound() {
        match scripted(None, &url) {
            Some(ways) => return Some(ways),
            None => unfound(),
        }
    }
    if let Some(script) = &settings.script
        && let Some(ways) = scripted(Some(script), &url)
    {
        return Some(ways);
    }
    let named = settings.proxies.as_deref().unwrap_or_default();
    let bypass = settings.bypass.as_deref().unwrap_or_default();
    let ways = if passed_over(bypass, &url) {
        Vec::new()
    } else {
        listed(named, url.scheme())
    };
    Some(or_direct(ways))
}

fn or_direct(ways: Vec<String>) -> Vec<String> {
    if ways.is_empty() {
        vec![DIRECT.to_owned()]
    } else {
        ways
    }
}

static UNFOUND: Mutex<Option<Instant>> = Mutex::new(None);

fn lately_unfound() -> bool {
    let at = *UNFOUND.lock().unwrap_or_else(PoisonError::into_inner);
    at.is_some_and(|at| at.elapsed() < LOOKS_AGAIN)
}

fn unfound() {
    *UNFOUND.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

/// The person's settings, as Internet Options has them.
struct Settings {
    /// Look for the network's own script (WPAD).
    finds: bool,
    script: Option<String>,
    proxies: Option<String>,
    bypass: Option<String>,
}

impl Settings {
    fn now() -> Option<Self> {
        let mut said = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        // SAFETY: a place for its answer, whose words are ours to free after (`taken`).
        if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut said) } == 0 {
            return None;
        }
        Some(Self {
            finds: said.fAutoDetect != 0,
            script: taken(said.lpszAutoConfigUrl),
            proxies: taken(said.lpszProxy),
            bypass: taken(said.lpszProxyBypass),
        })
    }
}

/// Words WinHTTP gave, read and freed; none for none, or nothing in them.
fn taken(words: PWSTR) -> Option<String> {
    if words.is_null() {
        return None;
    }
    // SAFETY: WinHTTP's words end with a nul, and are the caller's to free with GlobalFree, once.
    let read = unsafe {
        let long = (0..).take_while(|at| *words.add(*at) != 0).count();
        let read = String::from_utf16_lossy(std::slice::from_raw_parts(words, long));
        GlobalFree(words.cast::<c_void>());
        read
    };
    Some(read).filter(|read| !read.trim().is_empty())
}

fn wide(words: &str) -> Vec<u16> {
    words.encode_utf16().chain([0]).collect()
}

/// WinHTTP's own session, closed with it.
struct Session(*mut c_void);

impl Session {
    fn new() -> Option<Self> {
        let agent = wide("Althar");
        // SAFETY: words that outlive the call, and no proxy of its own.
        let session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        };
        if session.is_null() {
            return None;
        }
        // SAFETY: the session just opened. A script's server that never answers is waited for no longer than this.
        unsafe { WinHttpSetTimeouts(session, 5_000, 5_000, 5_000, 5_000) };
        Some(Self(session))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: opened by `new`, and closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// What a script says of an address: the one at `script`, or the network's own; none where there is none, or it fails.
fn scripted(script: Option<&str>, url: &Url) -> Option<Vec<String>> {
    let session = Session::new()?;
    let (address, script) = (wide(url.as_str()), script.map(wide));
    let mut options = WINHTTP_AUTOPROXY_OPTIONS::default();
    match &script {
        Some(script) => {
            options.dwFlags = WINHTTP_AUTOPROXY_CONFIG_URL;
            options.lpszAutoConfigUrl = script.as_ptr();
        }
        None => {
            options.dwFlags = WINHTTP_AUTOPROXY_AUTO_DETECT;
            options.dwAutoDetectFlags =
                WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A;
        }
    }
    let mut said = WINHTTP_PROXY_INFO::default();
    let mut ask = |options: &mut WINHTTP_AUTOPROXY_OPTIONS| {
        // SAFETY: words and places that outlive the call; its answer's words are freed below (`taken`).
        unsafe { WinHttpGetProxyForUrl(session.0, address.as_ptr(), options, &mut said) != 0 }
    };
    let mut answered = ask(&mut options);
    // Signed in to the script's server as the person only once it asks, as Microsoft has it: it is slower.
    // SAFETY: this thread's last error, read at once.
    if !answered && unsafe { GetLastError() } == ERROR_WINHTTP_LOGIN_FAILURE {
        options.fAutoLogonIfChallenged = 1;
        answered = ask(&mut options);
    }
    if !answered {
        return None;
    }
    let (named, bypass) = (taken(said.lpszProxy), taken(said.lpszProxyBypass));
    if said.dwAccessType != WINHTTP_ACCESS_TYPE_NAMED_PROXY
        || passed_over(bypass.as_deref().unwrap_or_default(), url)
    {
        return Some(vec![DIRECT.to_owned()]);
    }
    Some(or_direct(listed(
        named.as_deref().unwrap_or_default(),
        url.scheme(),
    )))
}

#[cfg(test)]
mod tests {
    use super::super::tests::script;
    use super::*;

    #[test]
    fn a_proxy_script_says_each_address_its_own_way() {
        let at = script();
        let ask = |address: &str| scripted(Some(&at), &Url::parse(address).unwrap());
        let ways = ask("https://cdn.example/").expect("the script is run");
        assert_eq!(ways[0], "http://proxy.example:3128", "{ways:?}");
        assert_eq!(
            ask("https://inside.example/"),
            Some(vec![DIRECT.to_owned()])
        );
        assert_eq!(
            scripted(
                Some("http://127.0.0.1:9/none.pac"),
                &Url::parse("https://cdn.example/").unwrap()
            ),
            None
        );
    }
}
