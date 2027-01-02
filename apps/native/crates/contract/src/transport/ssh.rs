//! A workspace on a server reached over SSH (`@althar/transport-node`'s `ssh/`): the person's own OpenSSH runs the
//! workspace's launcher there, `connect-stdio` for a connection or `status --json` for a check, and its stdio is the
//! bridge, carrying the same length-prefixed frames as the profile's private socket. OpenSSH owns the config, ProxyJump,
//! host-key pinning and the person's keys and agent: nothing of a shell's is ever passed it, and nothing is forwarded.
//!
//! What's here first is what every caller of `ssh` shares, the commands and the environment it runs with: the
//! connection's, a check's, the claim of a workspace as the person's (`claim-owner`), its update and what it runs
//! (`release-info`). Opening a connection and checking a host are below them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{API_VERSION, ApiError};

/// A server's workspace, as the person gave it: the SSH target as typed (an alias of their `~/.ssh/config`, or
/// `user@host`), and where they said, the launcher and profile there, an SSH config of their own and a port.
/// Connection settings only: credentials stay with OpenSSH.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTarget {
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

/// The words of a target or a path that won't be passed to OpenSSH.
pub fn invalid() -> Box<ApiError> {
    ApiError::new(
        "InvalidConnection",
        "Use an SSH host name or alias, an absolute remote launcher/profile and a valid port.",
    )
}

/// Whether text has the shape of an id `prefix_` and 32 lowercase hex digits, as the contract's identities have.
pub fn is_identity(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('_'))
        .is_some_and(|hex| {
            hex.len() == 32
                && hex
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Whether text is a key as the contract's `ClientPublicKey` is: 43 characters of unpadded base64url.
pub fn is_public_key(text: &str) -> bool {
    text.len() == 43
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Text as long as JavaScript counts it: in UTF-16 units.
pub fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Text a shell would take as one word, and no control character: not empty, at most 4,096 long.
pub fn clean(value: &str) -> bool {
    let length = js_length(value);
    length > 0
        && length <= 4096
        && !value
            .chars()
            .any(|character| (character as u32) < 32 || character as u32 == 127)
}

/// Quoted for a POSIX shell: the whole in single quotes, each of its own closed, escaped and opened again.
pub fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Whether a path is absolute as Node's `path.isAbsolute` reads one on this platform: on Windows, a drive's or a share's,
/// or one from the root of the drive.
pub fn is_absolute(path: &str) -> bool {
    if cfg!(windows) {
        let bytes = path.as_bytes();
        let separator = |byte: u8| byte == b'/' || byte == b'\\';
        bytes.first().copied().is_some_and(separator)
            || (bytes.len() > 2
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && separator(bytes[2]))
    } else {
        path.starts_with('/')
    }
}

/// Whether the target is a host as OpenSSH takes one, with its user before it where there is one: a name or an alias,
/// or an IPv6 address in brackets. Nothing a shell or OpenSSH's own options would read.
pub fn is_host(target: &str) -> bool {
    if target.len() > 255 {
        return false;
    }
    let (user, host) = match target.split_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, target),
    };
    let word = |text: &str, more: &[u8]| {
        let bytes = text.as_bytes();
        !bytes.is_empty()
            && (bytes[0].is_ascii_alphanumeric() || bytes[0] == b'_')
            && bytes[1..]
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || more.contains(byte))
    };
    if user.is_some_and(|user| !word(user, b"_.-")) {
        return false;
    }
    if let Some(inside) = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        return !inside.is_empty()
            && inside
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b':');
    }
    word(host, b"_.:-")
}

/// OpenSSH's arguments for a check of the server (`status --json`), or, given the workspace to reach, a connection to it
/// (`connect-stdio`): as its owner's window where a device is given, which signs in through the bridge itself, else
/// with the SSH account's socket's authority.
pub fn ssh_arguments(
    target: &SshTarget,
    workspace_id: Option<&str>,
    device_id: Option<&str>,
) -> Result<Vec<String>, Box<ApiError>> {
    if workspace_id.is_some_and(|id| !is_identity(id, "home")) {
        return Err(invalid());
    }
    if let Some(device) = device_id
        && (workspace_id.is_none() || !is_identity(device, "dev"))
    {
        return Err(invalid());
    }
    let command = match workspace_id {
        None => "status --json".to_owned(),
        Some(workspace) => format!(
            "connect-stdio --home-id {} --client-api-version {API_VERSION}{}",
            quote(workspace),
            device_id
                .map(|device| format!(" --device-id {}", quote(device)))
                .unwrap_or_default()
        ),
    };
    arguments_for(target, &command)
}

/// Makes the person's window the workspace's owner, by its key and its computer's name, said as JSON (`claim-owner`): the
/// workspace's service stops while its key is enrolled, and starts again.
pub fn ssh_claim_arguments(
    target: &SshTarget,
    public_key: &str,
    name: &str,
) -> Result<Vec<String>, Box<ApiError>> {
    if !is_public_key(public_key) || !clean(name) || js_length(name) > 120 {
        return Err(invalid());
    }
    arguments_for(
        target,
        &format!(
            "claim-owner --owner-key {} --owner-name {} --json",
            quote(public_key),
            quote(name)
        ),
    )
}

/// The workspace's own managed update, by the launcher and profile its connection runs: it checks for a release, applies
/// it (restarting the workspace) and waits for the result, said as JSON.
pub fn ssh_update_arguments(
    target: &SshTarget,
    allow_incompatible: bool,
) -> Result<Vec<String>, Box<ApiError>> {
    arguments_for(
        target,
        &format!(
            "update --apply{} --wait --json",
            if allow_incompatible {
                " --allow-incompatible"
            } else {
                ""
            }
        ),
    )
}

/// What the workspace's installed release is, by the launcher and profile its connection runs: its version, API version
/// and storage format, as JSON.
pub fn ssh_release_info_arguments(target: &SshTarget) -> Result<Vec<String>, Box<ApiError>> {
    arguments_for(target, "release-info --json")
}

fn arguments_for(target: &SshTarget, command: &str) -> Result<Vec<String>, Box<ApiError>> {
    if !is_host(&target.target) {
        return Err(invalid());
    }
    for path in [&target.launcher, &target.profile].into_iter().flatten() {
        if !path.starts_with('/') || !clean(path) {
            return Err(invalid());
        }
    }
    if target
        .config_file
        .as_deref()
        .is_some_and(|file| !is_absolute(file) || !clean(file))
    {
        return Err(invalid());
    }
    if target.port == Some(0) {
        return Err(invalid());
    }
    let program = match &target.launcher {
        None => "\"${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher\"".to_owned(),
        Some(launcher) => quote(launcher),
    };
    let profile = target
        .profile
        .as_deref()
        .map(|profile| format!(" --profile {}", quote(profile)))
        .unwrap_or_default();
    let script = format!("exec /bin/sh {program} {command}{profile}");
    // Expansion belongs to a known POSIX shell, not the account's possibly non-POSIX login shell.
    let remote = format!("exec /bin/sh -c {}", quote(&script));
    let mut arguments: Vec<String> = [
        "-T",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oForwardAgent=no",
        "-oClearAllForwardings=yes",
        "-oControlMaster=no",
        "-oControlPath=none",
        "-oControlPersist=no",
        "-oConnectTimeout=20",
        "-oServerAliveInterval=15",
        "-oServerAliveCountMax=3",
        "-oRequestTTY=no",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if let Some(file) = &target.config_file {
        arguments.extend(["-F".to_owned(), file.clone()]);
    }
    if let Some(port) = target.port {
        arguments.extend(["-p".to_owned(), port.to_string()]);
    }
    arguments.extend(["--".to_owned(), target.target.clone(), remote]);
    Ok(arguments)
}

/// What of the app's environment goes on to OpenSSH, by the names it is read by here.
const PASSED_ON: [&str; 16] = [
    "HOME",
    "USER",
    "LOGNAME",
    "PATH",
    "SSH_AUTH_SOCK",
    "SSH_ASKPASS",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "SystemRoot",
    "WINDIR",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
];

/// The environment OpenSSH runs with: only what it needs to find the person's config, agent and askpass, in a known
/// language. Provider tokens and the app's own variables have no purpose in an SSH transport or on the server.
pub fn ssh_environment(source: &HashMap<String, String>) -> HashMap<String, String> {
    let mut result = HashMap::from([
        ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ("LC_ALL".to_owned(), "C.UTF-8".to_owned()),
    ]);
    for name in PASSED_ON {
        if let Some(value) = source.get(name) {
            result.insert(name.to_owned(), value.clone());
        }
    }
    result
}

/// This process's environment, as `ssh_environment` and `wsl_environment` read it.
pub fn process_environment() -> HashMap<String, String> {
    let given = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    match cfg!(windows) {
        true => given.map(|(name, value)| (named(name), value)).collect(),
        false => given.collect(),
    }
}

/// A variable's name as it is read by here. Windows tells no case apart, and gives a name as whoever set it wrote it:
/// `Path` from the system, `SYSTEMROOT` from a Unix shell, without which Node, among others, doesn't start.
fn named(name: String) -> String {
    let known = |one: &&str| one.eq_ignore_ascii_case(&name);
    PASSED_ON
        .into_iter()
        .find(known)
        .map_or_else(|| name.clone(), str::to_owned)
}

/// The ssh a workspace is reached by: one given (a build from source's own tools), the Flatpak's way out to the device's
/// own ssh, with its config, agent and known hosts, or the system's. Anything else that runs ssh against a workspace
/// the window reaches, such as its update, runs this same one.
pub fn ssh_program(executable: Option<&Path>, environment: &HashMap<String, String>) -> PathBuf {
    if let Some(executable) = executable {
        return executable.to_path_buf();
    }
    if environment.contains_key("FLATPAK_ID") {
        return PathBuf::from("/app/bin/althar-host-ssh");
    }
    if cfg!(windows) {
        let root = environment
            .get("SystemRoot")
            .cloned()
            .unwrap_or_else(|| "C:\\Windows".to_owned());
        return Path::new(&root)
            .join("System32")
            .join("OpenSSH")
            .join("ssh.exe");
    }
    PathBuf::from("/usr/bin/ssh")
}

/// A connection opened over OpenSSH's stdio: the connection, its driver (which the caller runs), who the workspace took
/// it for, and OpenSSH itself, killed as this goes, which ends the connection from this end.
pub struct Bridged {
    pub connection: super::Connection,
    pub driver: super::Driver,
    pub identity: crate::generated::ClientIdentity,
    pub child: async_process::Child,
}

/// The most of what a program says on its stderr that is kept: enough for its own failure, the last of it.
const DIAGNOSTICS: usize = 64 * 1024;
/// How long a program that failed has to end and say the last of why.
const LAST_WORDS: std::time::Duration = std::time::Duration::from_secs(5);

/// What a program said on its stderr: read to tell its failures apart, and never shown or logged, as it names hosts and
/// accounts.
pub(crate) struct Diagnostics(async_channel::Receiver<Vec<u8>>);

impl Diagnostics {
    fn of(mut stderr: async_process::ChildStderr) -> std::io::Result<Diagnostics> {
        use futures_lite::AsyncReadExt as _;
        let (say, said) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("althar-ssh-diagnostics".into())
            .spawn(move || {
                let kept = async_io::block_on(async {
                    let (mut kept, mut piece) = (Vec::new(), [0; 4096]);
                    while let Ok(read @ 1..) = stderr.read(&mut piece).await {
                        kept.extend_from_slice(&piece[..read]);
                        let over = kept.len().saturating_sub(DIAGNOSTICS);
                        kept.drain(..over);
                    }
                    kept
                });
                let _ = say.try_send(kept);
            })?;
        Ok(Diagnostics(said))
    }

    /// Why a connection didn't open: `error`, unless the program ended without the workspace answering, which what it
    /// said tells apart. The program is stopped first, so a connection tried again leaves none of the first behind.
    pub(crate) async fn explain(
        &self,
        mut child: async_process::Child,
        error: Box<ApiError>,
        read: impl Fn(&[u8]) -> Option<Box<ApiError>>,
    ) -> Box<ApiError> {
        use futures_lite::FutureExt as _;
        let unanswered = error.reason == "HostUnavailable"
            || error.code_name().as_deref() == Some("ConnectionClosed");
        if !unanswered {
            return error;
        }
        let _ = child.kill();
        let said = async { self.0.recv().await.ok() }
            .or(async {
                async_io::Timer::after(LAST_WORDS).await;
                None
            })
            .await;
        said.and_then(|said| read(&said)).unwrap_or(error)
    }
}

/// What OpenSSH's own failure says: the server's host key refused, or the account not signed in; none for anything else
/// (`sshFailure`).
pub fn ssh_failure(diagnostics: &[u8]) -> Option<Box<ApiError>> {
    let said = String::from_utf8_lossy(diagnostics).to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|words| said.contains(words));
    let no_known_key = said
        .lines()
        .any(|line| line.contains("no ") && line.contains("host key is known"));
    if no_known_key
        || says(&[
            "host identification has changed",
            "host key verification failed",
        ])
    {
        return Some(ApiError::new(
            "SshHostKeyRejected",
            "SSH refused this server’s host key. Verify it independently and update your known hosts before \
             reconnecting.",
        ));
    }
    says(&[
        "permission denied",
        "authentication failed",
        "no supported authentication methods",
    ])
    .then(|| {
        ApiError::new(
            "SshAuthenticationFailed",
            "SSH could not authenticate. Check your configured key or agent in a terminal, then reconnect.",
        )
    })
}

/// OpenSSH isn't there, or the host can't be reached with it.
pub fn ssh_unavailable() -> Box<ApiError> {
    ApiError::new(
        "SshUnavailable",
        "Althar could not run OpenSSH. Check that it is installed and the host can be reached with your SSH configuration.",
    )
}

/// Why the owner's way in didn't open: as `ssh_failure`, and a workspace of a release from before owners, which refuses
/// the device as an option it doesn't know: the window isn't its owner.
fn owner_failure(diagnostics: &[u8]) -> Option<Box<ApiError>> {
    if String::from_utf8_lossy(diagnostics).contains("--device-id requires revoke-device") {
        return Some(super::handshake::owner_refused());
    }
    ssh_failure(diagnostics)
}

/// A program a workspace is reached through, its stdio piped, and what it says on its stderr.
pub(crate) struct Spawned {
    pub(crate) child: async_process::Child,
    pub(crate) stdin: async_process::ChildStdin,
    pub(crate) stdout: async_process::ChildStdout,
    pub(crate) diagnostics: Diagnostics,
}

/// OpenSSH (or wsl.exe) started with these arguments, with no console of its own on Windows; `unavailable` is what is
/// said where it can't be.
pub(crate) fn spawn(
    program: &Path,
    environment: &HashMap<String, String>,
    arguments: &[String],
    unavailable: impl Fn() -> Box<ApiError>,
) -> Result<Spawned, Box<ApiError>> {
    #[cfg_attr(not(unix), expect(unused_mut, reason = "its process group is Unix's"))]
    let mut command = std::process::Command::new(program);
    // A group of its own: Ctrl-C in a terminal is its client's to hear, which lets go of the workspace itself.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut command = async_process::Command::from(command);
    command
        .args(arguments)
        .env_clear()
        .envs(environment)
        .stdin(async_process::Stdio::piped())
        .stdout(async_process::Stdio::piped())
        .stderr(async_process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        use async_process::windows::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let failed = |error: std::io::Error| unavailable().with_detail(error.to_string());
    let mut child = command.spawn().map_err(failed)?;
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(unavailable());
    };
    Ok(Spawned {
        child,
        stdin,
        stdout,
        diagnostics: Diagnostics::of(stderr).map_err(failed)?,
    })
}

/// The bridge on a program that runs `connect-stdio`, as the workspace's socket; `read` tells its failures apart.
pub(crate) async fn bridged(
    spawned: Spawned,
    workspace_id: &str,
    read: impl Fn(&[u8]) -> Option<Box<ApiError>>,
) -> Result<Bridged, Box<ApiError>> {
    let Spawned {
        child,
        stdin,
        stdout,
        diagnostics,
    } = spawned;
    let handshake = super::Handshake::Bridged {
        workspace_id: workspace_id.to_owned(),
    };
    match super::Connection::open(stdout, stdin, handshake).await {
        Ok((connection, driver, Some(identity))) => Ok(Bridged {
            connection,
            driver,
            identity,
            child,
        }),
        Ok(_) => Err(ApiError::authentication_failed()),
        Err(error) => Err(diagnostics.explain(child, error, read).await),
    }
}

/// Connects to a server's workspace over SSH (`@althar/transport-node`'s `ssh/ssh.ts`): OpenSSH runs the workspace's
/// `althar-host connect-stdio` there, whose stdio is the bridge to its socket, with the SSH account's socket authority.
pub async fn open(
    program: &Path,
    environment: &HashMap<String, String>,
    target: &SshTarget,
    workspace_id: &str,
) -> Result<Bridged, Box<ApiError>> {
    let arguments = ssh_arguments(target, Some(workspace_id), None)?;
    let spawned = spawn(program, environment, &arguments, ssh_unavailable)?;
    bridged(spawned, workspace_id, ssh_failure).await
}

/// Connects to a server's workspace over SSH as its owner, the person (`receiveOwnerIdentity`): the bridge opens the way
/// to the workspace's socket and says nothing for it (`connect-stdio --device-id`), and the window signs in through it
/// itself, answering the workspace's challenge with its key. Any identity but that device's, a socket's too, is refused
/// as the workspace not taking the key, within 30 seconds.
pub async fn open_as_owner(
    program: &Path,
    environment: &HashMap<String, String>,
    target: &SshTarget,
    workspace_id: &str,
    device_id: &str,
    signer: &dyn super::device::Sign,
) -> Result<Bridged, Box<ApiError>> {
    use futures_lite::FutureExt as _;
    let arguments = ssh_arguments(target, Some(workspace_id), Some(device_id))?;
    let Spawned {
        child,
        mut stdin,
        mut stdout,
        diagnostics,
    } = spawn(program, environment, &arguments, ssh_unavailable)?;
    let signing = async {
        let opened = read_value(&mut stdout).await?;
        match opened.get("type").and_then(serde_json::Value::as_str) {
            Some("BridgeOpened") => {}
            Some("BridgeRejected") => return Err(super::handshake::bridge_refusal(&opened)),
            _ => return Err(super::handshake::owner_refused()),
        }
        write_value(
            &mut stdin,
            &serde_json::json!({
                "type": "Hello",
                "protocol": 1,
                "workspaceId": workspace_id,
                "apiVersion": API_VERSION,
                "auth": { "kind": "device", "deviceId": device_id },
            }),
        )
        .await?;
        let challenge = super::device::ClientChallenge::read(read_value(&mut stdout).await?)
            .filter(|challenge| {
                challenge.workspace_id == workspace_id
                    && challenge.device_id == device_id
                    && challenge.api_version == API_VERSION
            })
            .ok_or_else(super::handshake::owner_refused)?;
        let signature = signer
            .sign(&challenge.message())
            .map_err(|_| super::handshake::owner_refused())?;
        write_value(
            &mut stdin,
            &serde_json::json!({ "type": "Proof", "challenge": challenge, "signature": signature }),
        )
        .await
    };
    let signed = signing
        .or(async {
            async_io::Timer::after(std::time::Duration::from_secs(30)).await;
            Err(ApiError::new(
                "HostUnavailable",
                "The SSH host did not become ready. Check its service and SSH connection.",
            ))
        })
        .await;
    if let Err(error) = signed {
        return Err(diagnostics.explain(child, error, owner_failure).await);
    }
    let handshake = super::Handshake::Signed {
        workspace_id: workspace_id.to_owned(),
        device_id: device_id.to_owned(),
    };
    let (connection, driver, identity) = super::Connection::open(stdout, stdin, handshake).await?;
    let identity = identity.ok_or_else(super::handshake::owner_refused)?;
    Ok(Bridged {
        connection,
        driver,
        identity,
        child,
    })
}

/// Connects as the owner where one is given, and where the workspace doesn't take the owner (another owner now, its
/// store restored, a release from before owners) as the SSH account's socket, as before (`openSshConnection`): the
/// identity says which.
pub async fn connect(
    program: &Path,
    environment: &HashMap<String, String>,
    target: &SshTarget,
    workspace_id: &str,
    owner: Option<(&str, &dyn super::device::Sign)>,
) -> Result<Bridged, Box<ApiError>> {
    if let Some((device_id, signer)) = owner {
        match open_as_owner(
            program,
            environment,
            target,
            workspace_id,
            device_id,
            signer,
        )
        .await
        {
            Err(error) if error.reason == "AuthenticationFailed" => {}
            opened => return opened,
        }
    }
    open(program, environment, target, workspace_id).await
}

async fn read_value<R: futures_lite::AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<serde_json::Value, Box<ApiError>> {
    let ready = || {
        ApiError::new(
            "HostUnavailable",
            "The SSH host did not become ready. Check its service and SSH connection.",
        )
    };
    let body = super::frames::read_frame(reader, super::frames::AUTH_FRAME_LIMIT)
        .await
        .ok()
        .flatten()
        .ok_or_else(ready)?;
    crate::wire::decode_json(&body).map_err(|_| super::handshake::owner_refused())
}

async fn write_value<W: futures_lite::AsyncWrite + Unpin>(
    writer: &mut W,
    value: &serde_json::Value,
) -> Result<(), Box<ApiError>> {
    let body = crate::wire::encode_json(value)
        .map_err(|error| ApiError::request_failed(error.to_string()))?;
    super::frames::write_frame(writer, &body)
        .await
        .map_err(|_| super::handshake::owner_refused())
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_variable_is_read_by_its_name_in_any_case() {
        assert_eq!(named("SYSTEMROOT".to_owned()), "SystemRoot");
        assert_eq!(named("Path".to_owned()), "PATH");
        assert_eq!(named("Mine".to_owned()), "Mine");
    }
}
