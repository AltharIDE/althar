//! SSPI: Windows signs in as the account the person is signed in to Windows with, by Kerberos where it can and NTLM.

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Foundation::{SEC_E_OK, SEC_I_CONTINUE_NEEDED};
use windows_sys::Win32::Security::Authentication::Identity::{
    AcquireCredentialsHandleW, DeleteSecurityContext, FreeContextBuffer, FreeCredentialsHandle,
    ISC_REQ_ALLOCATE_MEMORY, InitializeSecurityContextW, SECBUFFER_TOKEN, SECBUFFER_VERSION,
    SECPKG_CRED_OUTBOUND, SECURITY_NATIVE_DREP, SecBuffer, SecBufferDesc,
};
use windows_sys::Win32::Security::Credentials::SecHandle;

use super::SignsIn;

const NO_HANDLE: SecHandle = SecHandle {
    dwLower: 0,
    dwUpper: 0,
};

struct Signs {
    account: SecHandle,
    context: Option<SecHandle>,
    /// Who the proxy is, as the network's directory names its service.
    service: Vec<u16>,
    done: bool,
}

fn wide(said: &str) -> Vec<u16> {
    said.encode_utf16().chain([0]).collect()
}

pub(super) fn begin(kind: &str, host: &str) -> Option<Box<dyn SignsIn>> {
    let kind = wide(kind);
    let (mut account, mut until) = (NO_HANDLE, 0i64);
    // SAFETY: a name that ends, and room for what it gives, which is let go as this drops. No name or password: the
    // account Windows is signed in to.
    let got = unsafe {
        AcquireCredentialsHandleW(
            ptr::null(),
            kind.as_ptr(),
            SECPKG_CRED_OUTBOUND,
            ptr::null(),
            ptr::null(),
            None,
            ptr::null(),
            &mut account,
            &mut until,
        )
    };
    (got == SEC_E_OK).then(|| {
        Box::new(Signs {
            account,
            context: None,
            service: wide(&format!("HTTP/{host}")),
            done: false,
        }) as Box<dyn SignsIn>
    })
}

impl SignsIn for Signs {
    fn next(&mut self, said: Option<&[u8]>) -> Option<Vec<u8>> {
        if self.done {
            return None;
        }
        let mut given = SecBuffer {
            cbBuffer: said.map_or(0, |said| said.len() as u32),
            BufferType: SECBUFFER_TOKEN,
            pvBuffer: said.map_or(ptr::null_mut(), |said| {
                said.as_ptr().cast_mut().cast::<c_void>()
            }),
        };
        let given = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 1,
            pBuffers: &mut given,
        };
        let mut token = SecBuffer {
            cbBuffer: 0,
            BufferType: SECBUFFER_TOKEN,
            pvBuffer: ptr::null_mut(),
        };
        let mut tokens = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 1,
            pBuffers: &mut token,
        };
        let mut next = self.context.unwrap_or(NO_HANDLE);
        let (mut told, mut until) = (0, 0i64);
        // SAFETY: what is read outlives the call; the token is Windows' own memory, copied and let go.
        let (came, token) = unsafe {
            let came = InitializeSecurityContextW(
                &self.account,
                self.context.as_ref().map_or(ptr::null(), ptr::from_ref),
                self.service.as_ptr(),
                ISC_REQ_ALLOCATE_MEMORY,
                0,
                SECURITY_NATIVE_DREP,
                match said {
                    Some(_) => &given,
                    None => ptr::null(),
                },
                0,
                &mut next,
                &mut tokens,
                &mut told,
                &mut until,
            );
            let copied = match token.pvBuffer.is_null() {
                true => Vec::new(),
                false => {
                    let copied = std::slice::from_raw_parts(
                        token.pvBuffer.cast::<u8>(),
                        token.cbBuffer as usize,
                    )
                    .to_vec();
                    FreeContextBuffer(token.pvBuffer);
                    copied
                }
            };
            (came, copied)
        };
        if came != SEC_E_OK && came != SEC_I_CONTINUE_NEEDED {
            self.done = true;
            return None;
        }
        self.context = Some(next);
        self.done = came == SEC_E_OK;
        (!token.is_empty()).then_some(token)
    }
}

impl Drop for Signs {
    fn drop(&mut self) {
        // SAFETY: both are this sign-in's own, let go once.
        unsafe {
            if let Some(context) = &self.context {
                DeleteSecurityContext(context);
            }
            FreeCredentialsHandle(&self.account);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_begins_both_kinds_as_the_account_it_is_signed_in_to() {
        let first =
            |kind| begin(kind, "proxy.company.example").and_then(|mut signs| signs.next(None));
        assert!(first("NTLM").unwrap().starts_with(b"NTLMSSP\0\x01"));
        assert!(!first("Negotiate").unwrap().is_empty());
        assert!(begin("Unheard of", "proxy.company.example").is_none());
    }
}
