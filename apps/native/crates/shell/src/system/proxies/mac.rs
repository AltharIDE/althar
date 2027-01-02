//! macOS' network settings, asked through CFNetwork: the proxies it says for an address, a proxy script among them run by
//! it and read in its place.

use std::ffi::c_void;
use std::ptr;
use std::time::{Duration, Instant};

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::runloop::{CFRunLoop, CFRunLoopSource};
use core_foundation::string::CFString;
use core_foundation::url::CFURL;
use core_foundation_sys::array::CFArrayRef;
use core_foundation_sys::base::{CFIndex, kCFAllocatorDefault};
use core_foundation_sys::dictionary::CFDictionaryRef;
use core_foundation_sys::error::CFErrorRef;
use core_foundation_sys::runloop::{CFRunLoopSourceInvalidate, CFRunLoopSourceRef};
use core_foundation_sys::string::CFStringRef;
use core_foundation_sys::url::{CFURLCreateWithString, CFURLRef};

use super::DIRECT;

/// How long a script may take to come and be run.
const RUNS: Duration = Duration::from_secs(10);

type Ways = CFArray<CFDictionary<CFString, CFType>>;

/// Hears what a script says: its proxies, or why it couldn't.
type Heard = extern "C" fn(client: *mut c_void, proxies: CFArrayRef, error: CFErrorRef);

/// CFStreamClientContext.
#[repr(C)]
struct Context {
    version: CFIndex,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

#[link(name = "CFNetwork", kind = "framework")]
unsafe extern "C" {
    static kCFProxyTypeKey: CFStringRef;
    static kCFProxyHostNameKey: CFStringRef;
    static kCFProxyPortNumberKey: CFStringRef;
    static kCFProxyAutoConfigurationURLKey: CFStringRef;
    static kCFProxyAutoConfigurationJavaScriptKey: CFStringRef;
    static kCFProxyTypeNone: CFStringRef;
    static kCFProxyTypeHTTP: CFStringRef;
    static kCFProxyTypeHTTPS: CFStringRef;
    static kCFProxyTypeSOCKS: CFStringRef;
    static kCFProxyTypeAutoConfigurationURL: CFStringRef;
    static kCFProxyTypeAutoConfigurationJavaScript: CFStringRef;

    fn CFNetworkCopySystemProxySettings() -> CFDictionaryRef;
    fn CFNetworkCopyProxiesForURL(url: CFURLRef, settings: CFDictionaryRef) -> CFArrayRef;
    fn CFNetworkCopyProxiesForAutoConfigurationScript(
        script: CFStringRef,
        url: CFURLRef,
        error: *mut CFErrorRef,
    ) -> CFArrayRef;
    fn CFNetworkExecuteProxyAutoConfigurationURL(
        script: CFURLRef,
        url: CFURLRef,
        heard: Heard,
        context: *mut Context,
    ) -> CFRunLoopSourceRef;
}

pub fn for_address(address: &str) -> Option<Vec<String>> {
    let url = url_of(address)?;
    // SAFETY: copied, so ours; none where there are no settings.
    let settings: CFDictionary = unsafe {
        let settings = CFNetworkCopySystemProxySettings();
        if settings.is_null() {
            return None;
        }
        CFDictionary::wrap_under_create_rule(settings)
    };
    // SAFETY: two references held through the call, and an array that is ours.
    let ways = unsafe {
        array(CFNetworkCopyProxiesForURL(
            url.as_concrete_TypeRef(),
            settings.as_concrete_TypeRef(),
        ))?
    };
    let mut said = Vec::new();
    for way in ways.iter() {
        said.extend(read(&way, &url, true));
    }
    if said.is_empty() {
        said.push(DIRECT.to_owned());
    }
    Some(said)
}

fn url_of(address: &str) -> Option<CFURL> {
    let words = CFString::new(address);
    // SAFETY: words held through the call; the URL is ours, or none where they are no address.
    unsafe {
        let url = CFURLCreateWithString(
            kCFAllocatorDefault,
            words.as_concrete_TypeRef(),
            ptr::null(),
        );
        (!url.is_null()).then(|| CFURL::wrap_under_create_rule(url))
    }
}

/// An array CFNetwork made for us.
///
/// # Safety
/// `array` is null, or an array of dictionaries by strings that is the caller's to release.
unsafe fn array(array: CFArrayRef) -> Option<Ways> {
    // SAFETY: as the caller has it.
    (!array.is_null()).then(|| unsafe { Ways::wrap_under_create_rule(array) })
}

/// One of the ways it says, written as ours; what a script says in the script's place, but for a script of its own.
fn read(way: &CFDictionary<CFString, CFType>, url: &CFURL, scripts: bool) -> Vec<String> {
    // SAFETY: CFNetwork's own constants.
    let named = |name: CFStringRef| unsafe { CFString::wrap_under_get_rule(name) };
    let found = |name: CFStringRef| way.find(named(name)).map(|value| value.clone());
    // SAFETY: reading extern statics of CFNetwork's, set as it loads.
    unsafe {
        let Some(kind) = found(kCFProxyTypeKey).and_then(|kind| kind.downcast::<CFString>()) else {
            return Vec::new();
        };
        if kind == named(kCFProxyTypeNone) {
            return vec![DIRECT.to_owned()];
        }
        let ways = if !scripts {
            None
        } else if kind == named(kCFProxyTypeAutoConfigurationURL) {
            found(kCFProxyAutoConfigurationURLKey)
                .and_then(|script| script.downcast::<CFURL>())
                .and_then(|script| scripted(&script, url))
        } else if kind == named(kCFProxyTypeAutoConfigurationJavaScript) {
            found(kCFProxyAutoConfigurationJavaScriptKey)
                .and_then(|script| script.downcast::<CFString>())
                .and_then(|script| {
                    let mut why: CFErrorRef = ptr::null_mut();
                    let ways = CFNetworkCopyProxiesForAutoConfigurationScript(
                        script.as_concrete_TypeRef(),
                        url.as_concrete_TypeRef(),
                        &mut why,
                    );
                    if !why.is_null() {
                        core_foundation_sys::base::CFRelease(why.cast());
                    }
                    array(ways)
                })
        } else {
            None
        };
        if let Some(ways) = ways {
            return ways.iter().flat_map(|way| read(&way, url, false)).collect();
        }
        let scheme = if kind == named(kCFProxyTypeHTTP) || kind == named(kCFProxyTypeHTTPS) {
            "http"
        } else if kind == named(kCFProxyTypeSOCKS) {
            "socks5"
        } else {
            // A script that failed says nothing: what is after it is tried.
            return Vec::new();
        };
        let host = found(kCFProxyHostNameKey).and_then(|host| host.downcast::<CFString>());
        let port = found(kCFProxyPortNumberKey)
            .and_then(|port| port.downcast::<CFNumber>())
            .and_then(|port| port.to_i64())
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port != 0)
            .unwrap_or(if scheme == "http" { 80 } else { 1080 });
        let Some(host) = host
            .map(|host| host.to_string())
            .filter(|host| !host.is_empty())
        else {
            return Vec::new();
        };
        let host = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host
        };
        vec![format!("{scheme}://{host}:{port}")]
    }
}

/// What a script said, once it has: its ways, or none where it failed.
#[derive(Default)]
struct Said(Option<Option<Ways>>);

extern "C" fn heard(client: *mut c_void, proxies: CFArrayRef, error: CFErrorRef) {
    // SAFETY: `scripted` gave its own `Said`, which outlives the source that calls this, on this very thread; the array
    // is CFNetwork's, kept here by a hold of our own.
    unsafe {
        let said = &mut *client.cast::<Said>();
        let ways =
            (error.is_null() && !proxies.is_null()).then(|| Ways::wrap_under_get_rule(proxies));
        said.0 = Some(ways);
    }
    CFRunLoop::get_current().stop();
}

/// What the script at `script` says of `url`: CFNetwork fetches it and runs it, heard on this thread's own run loop.
fn scripted(script: &CFURL, url: &CFURL) -> Option<Ways> {
    let mut said = Said::default();
    let to: *mut Said = &raw mut said;
    let mut context = Context {
        version: 0,
        info: to.cast(),
        retain: ptr::null(),
        release: ptr::null(),
        copy_description: ptr::null(),
    };
    // SAFETY: references held through the call, a context it copies, and a source that is ours.
    let source = unsafe {
        let source = CFNetworkExecuteProxyAutoConfigurationURL(
            script.as_concrete_TypeRef(),
            url.as_concrete_TypeRef(),
            heard,
            &mut context,
        );
        if source.is_null() {
            return None;
        }
        CFRunLoopSource::wrap_under_create_rule(source)
    };
    // A mode of its own: nothing else this thread may listen for is heard meanwhile.
    let mode = CFString::from_static_string("app.althar.proxy-script");
    let by = Instant::now() + RUNS;
    CFRunLoop::get_current().add_source(&source, mode.as_concrete_TypeRef());
    loop {
        // SAFETY: written by `heard` on this thread alone, within `run_in_mode`.
        if unsafe { (*to).0.is_some() } {
            break;
        }
        let left = by.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        CFRunLoop::run_in_mode(mode.as_concrete_TypeRef(), left, true);
    }
    // SAFETY: the source above: let go here, it calls `heard` no more, so `said` may go.
    unsafe { CFRunLoopSourceInvalidate(source.as_concrete_TypeRef()) };
    // SAFETY: as in the loop.
    unsafe { (*to).0.take() }.flatten()
}

#[cfg(test)]
mod tests {
    use super::super::tests::script;
    use super::*;

    #[test]
    fn a_proxy_script_says_each_address_its_own_way() {
        let at = url_of(&script()).unwrap();
        let ask = |address: &str| -> Option<Vec<String>> {
            let url = url_of(address).unwrap();
            let ways = scripted(&at, &url)?;
            Some(
                ways.iter()
                    .flat_map(|way| read(&way, &url, false))
                    .collect(),
            )
        };
        assert_eq!(
            ask("https://cdn.example/").expect("the script is run"),
            ["http://proxy.example:3128", "http://second.example:3129"]
        );
        assert_eq!(
            ask("https://inside.example/"),
            Some(vec![DIRECT.to_owned()])
        );
        let none = url_of("http://127.0.0.1:9/none.pac").unwrap();
        let url = url_of("https://cdn.example/").unwrap();
        assert!(scripted(&none, &url).is_none());
    }
}
