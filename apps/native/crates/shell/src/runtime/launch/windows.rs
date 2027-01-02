//! Starting the runtime on Windows, its end of the control channel as the C runtime's fd 3: what libuv does when Node
//! spawns a child with a fourth stdio pipe, so the runtime's `pipeOn` (apps/desktop/src/runtime/parent/pipeParent.ts)
//! opens it with `new Socket({ fd: 3 })`, and `pipeHere` finds a pipe there (`isFIFO`).
//!
//! - **The channel** is a named pipe, duplex and overlapped on both ends, made for this launch alone: one instance
//!   (`FILE_FLAG_FIRST_PIPE_INSTANCE`), local clients only, its client end opened at once by this process, inheritable,
//!   for the runtime. The app's end reads and writes it with overlapped I/O, so a read waiting on one thread never holds
//!   up a write on another, as a synchronous pipe handle would.
//! - **fd 3**: the C runtime builds its descriptors from `STARTUPINFO`'s `lpReserved2`, a table of a count, a flag byte
//!   per descriptor and a handle per descriptor, as libuv writes it (`uv__stdio_create`): stdin `NUL` (`FOPEN|FDEV`),
//!   stdout and stderr the pipes runtime.log is read from, and fd 3 the channel (`FOPEN|FPIPE`).
//! - **Nothing else crosses**: the handles are inherited through `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, which names those
//!   four, so a handle of the app's left inheritable by a library never reaches the runtime.
//!
//! Unverified but by the Windows runner's test (below): there is no Windows here.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle, RawHandle};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA,
    ERROR_OPERATION_ABORTED, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, FALSE, GENERIC_READ,
    GENERIC_WRITE, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    SetHandleInformation, TRUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, CreatePipe, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::Launching;

/// The C runtime's flags for a descriptor in `lpReserved2`'s table (the CRT's `FOPEN`, `FPIPE` and `FDEV`).
const FOPEN: u8 = 0x01;
const FPIPE: u8 = 0x08;
const FDEV: u8 = 0x40;
/// How much each end of the channel buffers.
const PIPE_BUFFER: u32 = 64 * 1024;

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    // SAFETY: a handle this module just opened, owned by nothing else.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle as RawHandle) })
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    handle.as_raw_handle() as HANDLE
}

/// Inheritable, for what the runtime is given.
fn inheritable() -> SECURITY_ATTRIBUTES {
    SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: TRUE,
    }
}

/// Whether an error says the pipe is over: the runtime's end closed, or the app cut it ([`PipeEnd::shutdown`]), which
/// a read or a write that was waiting hears as the pipe no longer connected, or as itself called off.
fn over(error: u32) -> bool {
    matches!(
        error,
        ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA | ERROR_OPERATION_ABORTED
    )
}

/// The app's end of the control channel: overlapped reads and writes on a duplex named pipe, each waited for.
pub struct PipeEnd(OwnedHandle);

impl PipeEnd {
    /// Cuts the channel, for every handle on this end, as shutting a socket down does both ways, whichever way is
    /// asked: a read waiting on another thread ends, and the runtime finds its end broken, which it takes for the app
    /// gone (channels.ts ends on the pipe's error as on its end).
    pub fn shutdown(&self, _how: std::net::Shutdown) -> io::Result<()> {
        // SAFETY: the server end of the pipe, which this owns.
        let disconnected = unsafe { DisconnectNamedPipe(raw(&self.0)) } != 0;
        let error = last_error();
        // What still waits on this end is called off, on whichever thread and handle it was started: the handles are
        // one file. Nothing waiting is no failure.
        // SAFETY: the same handle; no OVERLAPPED names every operation on its file.
        unsafe { CancelIoEx(raw(&self.0), std::ptr::null()) };
        if disconnected { Ok(()) } else { Err(error) }
    }

    /// Another handle on the same end, for a reader and a writer on threads of their own.
    pub fn try_clone(&self) -> io::Result<PipeEnd> {
        let mut copy: HANDLE = std::ptr::null_mut();
        // SAFETY: duplicating a handle this process owns, into this process.
        let duplicated = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                raw(&self.0),
                GetCurrentProcess(),
                &mut copy,
                0,
                FALSE,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if duplicated == 0 {
            return Err(last_error());
        }
        owned(copy).map(PipeEnd)
    }

    /// One overlapped operation, waited for: what it moved, or 0 where the runtime's end has closed.
    fn overlapped(&self, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> io::Result<usize> {
        // SAFETY: an unnamed manual-reset event, closed as `event` drops.
        let event =
            owned(unsafe { CreateEventW(std::ptr::null(), TRUE, FALSE, std::ptr::null()) })?;
        // SAFETY: zeroed is a valid OVERLAPPED; it outlives the operation, which is waited for below.
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = raw(&event);
        let handle = raw(&self.0);
        if start(handle, &mut overlapped) == 0 {
            // SAFETY: reads this thread's last error.
            match unsafe { GetLastError() } {
                ERROR_IO_PENDING => {}
                error if over(error) => return Ok(0),
                _ => return Err(last_error()),
            }
        }
        let mut moved = 0u32;
        // SAFETY: waits for the operation started on `overlapped`, which is still alive.
        if unsafe { GetOverlappedResult(handle, &overlapped, &mut moved, TRUE) } == 0 {
            // SAFETY: reads this thread's last error.
            if over(unsafe { GetLastError() }) {
                return Ok(0);
            }
            return Err(last_error());
        }
        Ok(moved as usize)
    }
}

impl Read for PipeEnd {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = buffer.len().min(u32::MAX as usize) as u32;
        let at = buffer.as_mut_ptr();
        // SAFETY: `buffer` outlives the read, which `overlapped` waits for.
        self.overlapped(|handle, overlapped| unsafe {
            ReadFile(handle, at, length, std::ptr::null_mut(), overlapped)
        })
    }
}

impl Write for PipeEnd {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let length = buffer.len().min(u32::MAX as usize) as u32;
        let at = buffer.as_ptr();
        // SAFETY: `buffer` outlives the write, which `overlapped` waits for.
        let written = self.overlapped(|handle, overlapped| unsafe {
            WriteFile(handle, at, length, std::ptr::null_mut(), overlapped)
        })?;
        if written == 0 && !buffer.is_empty() {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The control channel for one launch: the app's end, and the runtime's, an inheritable handle for [`spawn`].
pub fn control_pipe() -> io::Result<(PipeEnd, OwnedHandle)> {
    static LAUNCHES: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        r"\\.\pipe\althar-control-{}-{}-{:x}",
        std::process::id(),
        LAUNCHES.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_nanos())
            .unwrap_or_default()
    );
    let name = wide(OsStr::new(&name));
    // SAFETY: a new pipe, its name this launch's; the handle is owned at once.
    let server = owned(unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            PIPE_BUFFER,
            PIPE_BUFFER,
            0,
            std::ptr::null(),
        )
    })?;
    let attributes = inheritable();
    // SAFETY: opens the client end of the pipe just made, inheritable for the runtime.
    let client = owned(unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            &attributes,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            std::ptr::null_mut(),
        )
    })?;
    // The client is connected already: ConnectNamedPipe says so and queues nothing to wait for, and the one
    // instance is taken. Were it to pend, it is waited for.
    // SAFETY: zeroed is a valid OVERLAPPED, alive until the connection is known.
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    // SAFETY: an unnamed manual-reset event, closed as `event` drops.
    let event = owned(unsafe { CreateEventW(std::ptr::null(), TRUE, FALSE, std::ptr::null()) })?;
    overlapped.hEvent = raw(&event);
    // SAFETY: the server end this function owns, and an OVERLAPPED that outlives the call and any wait.
    if unsafe { ConnectNamedPipe(raw(&server), &mut overlapped) } == 0 {
        // SAFETY: reads this thread's last error.
        match unsafe { GetLastError() } {
            ERROR_PIPE_CONNECTED => {}
            ERROR_IO_PENDING => {
                let mut moved = 0u32;
                // SAFETY: waits for the connection started on `overlapped`.
                if unsafe { GetOverlappedResult(raw(&server), &overlapped, &mut moved, TRUE) } == 0
                {
                    return Err(last_error());
                }
            }
            _ => return Err(last_error()),
        }
    }
    let server = PipeEnd(server);
    Ok((server, client))
}

/// The runtime's process, started by [`spawn`]: its stdout and stderr, for runtime.log.
pub struct Spawned {
    process: OwnedHandle,
    pub pid: u32,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}

impl Spawned {
    /// Waits for it to end: its exit code.
    #[cfg(test)]
    pub fn wait(&self) -> io::Result<u32> {
        use windows_sys::Win32::System::Threading::INFINITE;

        // SAFETY: the process handle this owns.
        if unsafe { WaitForSingleObject(raw(&self.process), INFINITE) } != WAIT_OBJECT_0 {
            return Err(last_error());
        }
        let mut code = 0u32;
        // SAFETY: the process handle this owns, ended.
        if unsafe { GetExitCodeProcess(raw(&self.process), &mut code) } == 0 {
            return Err(last_error());
        }
        Ok(code)
    }

    /// Its exit code, once it has ended; none while it runs. Never waits.
    pub fn exited(&self) -> io::Result<Option<u32>> {
        // SAFETY: the process handle this owns.
        match unsafe { WaitForSingleObject(raw(&self.process), 0) } {
            WAIT_OBJECT_0 => {}
            WAIT_TIMEOUT => return Ok(None),
            _ => return Err(last_error()),
        }
        let mut code = 0u32;
        // SAFETY: the process handle this owns, ended.
        if unsafe { GetExitCodeProcess(raw(&self.process), &mut code) } == 0 {
            return Err(last_error());
        }
        Ok(Some(code))
    }

    /// Ends it at once, as `Child::kill` does.
    pub fn kill(&self) -> io::Result<()> {
        // SAFETY: the process handle this owns.
        if unsafe { TerminateProcess(raw(&self.process), 1) } == 0 {
            return Err(last_error());
        }
        Ok(())
    }
}

/// An anonymous pipe for one of the runtime's outputs: the end it writes, inheritable, and the end the app reads.
fn output_pipe() -> io::Result<(OwnedHandle, File)> {
    let attributes = inheritable();
    let mut read: HANDLE = std::ptr::null_mut();
    let mut write: HANDLE = std::ptr::null_mut();
    // SAFETY: a new pipe, both ends owned at once.
    if unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) } == 0 {
        return Err(last_error());
    }
    let (read, write) = (owned(read)?, owned(write)?);
    // The app's end stays with the app.
    // SAFETY: a handle this process owns.
    if unsafe { SetHandleInformation(raw(&read), HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err(last_error());
    }
    Ok((write, File::from(read)))
}

/// An argument as the C runtime reads it back from a command line (MSVCRT's rules, as std's `Command` quotes).
fn quote(argument: &OsStr, line: &mut Vec<u16>) {
    let units: Vec<u16> = argument.encode_wide().collect();
    let plain = !units.is_empty()
        && !units
            .iter()
            .any(|&unit| unit == ' ' as u16 || unit == '\t' as u16 || unit == '"' as u16);
    if !line.is_empty() {
        line.push(' ' as u16);
    }
    if plain {
        line.extend(units);
        return;
    }
    line.push('"' as u16);
    let mut backslashes = 0;
    for unit in units {
        if unit == '\\' as u16 {
            backslashes += 1;
            continue;
        }
        if unit == '"' as u16 {
            line.extend(std::iter::repeat_n('\\' as u16, backslashes * 2 + 1));
        } else {
            line.extend(std::iter::repeat_n('\\' as u16, backslashes));
        }
        backslashes = 0;
        line.push(unit);
    }
    line.extend(std::iter::repeat_n('\\' as u16, backslashes * 2));
    line.push('"' as u16);
}

/// The command line: Node, then its arguments.
pub fn command_line(node: &Path, args: &[OsString]) -> Vec<u16> {
    let mut line = Vec::new();
    quote(node.as_os_str(), &mut line);
    for argument in args {
        quote(argument, &mut line);
    }
    line.push(0);
    line
}

/// The environment block: `NAME=value` each ended by a nul, and a nul after the last.
fn environment(env: &[(OsString, OsString)]) -> Vec<u16> {
    let mut block = Vec::new();
    for (name, value) in env {
        block.extend(name.encode_wide());
        block.push('=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

/// `lpReserved2`'s table: the descriptors' count, a flag byte each, then a handle each, packed.
pub fn crt_table(descriptors: &[(u8, HANDLE)]) -> Vec<u8> {
    let mut table = Vec::new();
    table.extend((descriptors.len() as u32).to_ne_bytes());
    table.extend(descriptors.iter().map(|(flags, _)| *flags));
    for (_, handle) in descriptors {
        table.extend((*handle as usize).to_ne_bytes());
    }
    table
}

/// Starts the runtime as [`Launching`] says: stdin `NUL`, stdout and stderr piped for runtime.log, `control` as fd 3,
/// and nothing else the app has open.
pub fn spawn(launching: Launching, control: OwnedHandle) -> io::Result<Spawned> {
    let attributes = inheritable();
    let null = wide(OsStr::new("NUL"));
    // SAFETY: opens NUL for the runtime's stdin, inheritable.
    let stdin = owned(unsafe {
        CreateFileW(
            null.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &attributes,
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    })?;
    let (stdout_end, stdout) = output_pipe()?;
    let (stderr_end, stderr) = output_pipe()?;
    let handles = [
        raw(&stdin),
        raw(&stdout_end),
        raw(&stderr_end),
        raw(&control),
    ];
    let table = crt_table(&[
        (FOPEN | FDEV, handles[0]),
        (FOPEN | FPIPE, handles[1]),
        (FOPEN | FPIPE, handles[2]),
        (FOPEN | FPIPE, handles[3]),
    ]);

    // The list of what is inherited: those four alone.
    let mut size = 0usize;
    // SAFETY: asks the size a one-attribute list needs; failing with that size is how it answers.
    unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
    let mut list = vec![0u8; size];
    let list_at = list.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    // SAFETY: a buffer of the size asked for.
    if unsafe { InitializeProcThreadAttributeList(list_at, 1, 0, &mut size) } == 0 {
        return Err(last_error());
    }
    struct List(LPPROC_THREAD_ATTRIBUTE_LIST);
    impl Drop for List {
        fn drop(&mut self) {
            // SAFETY: a list initialised above, deleted once.
            unsafe { DeleteProcThreadAttributeList(self.0) };
        }
    }
    let _list = List(list_at);
    // SAFETY: `handles` outlives CreateProcessW below, as the list's attribute must.
    if unsafe {
        UpdateProcThreadAttribute(
            list_at,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr().cast(),
            size_of_val(&handles),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(last_error());
    }

    // SAFETY: zeroed is a valid STARTUPINFOEXW, filled in below.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = handles[0];
    startup.StartupInfo.hStdOutput = handles[1];
    startup.StartupInfo.hStdError = handles[2];
    startup.StartupInfo.cbReserved2 = table.len() as u16;
    startup.StartupInfo.lpReserved2 = table.as_ptr().cast_mut();
    startup.lpAttributeList = list_at;

    let mut line = command_line(&launching.program, &launching.args);
    let block = environment(&launching.env);
    let application = wide(launching.program.as_os_str());
    // SAFETY: zeroed is a valid PROCESS_INFORMATION, filled in by CreateProcessW.
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: every pointer is to a buffer alive for the call; the handles in the list are inheritable.
    let created = unsafe {
        CreateProcessW(
            application.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            TRUE,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            block.as_ptr().cast(),
            std::ptr::null(),
            &startup.StartupInfo,
            &mut process,
        )
    };
    if created == 0 {
        return Err(last_error());
    }
    drop(owned(process.hThread));
    // The runtime's copies are its own now: the app's go, so the channel and the outputs end when the runtime does.
    drop((stdin, stdout_end, stderr_end, control));
    Ok(Spawned {
        process: owned(process.hProcess)?,
        pid: process.dwProcessId,
        stdout: Some(stdout),
        stderr: Some(stderr),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::frames::{read_channel, write_channel};

    #[test]
    fn lays_out_the_c_runtimes_table_as_libuv_does() {
        let table = crt_table(&[(FOPEN | FDEV, 1 as HANDLE), (FOPEN | FPIPE, 2 as HANDLE)]);
        let word = size_of::<usize>();
        assert_eq!(table.len(), 4 + 2 + 2 * word);
        assert_eq!(&table[..4], &2u32.to_ne_bytes());
        assert_eq!(&table[4..6], &[FOPEN | FDEV, FOPEN | FPIPE]);
        assert_eq!(&table[6..6 + word], &1usize.to_ne_bytes());
    }

    #[test]
    fn quotes_arguments_as_the_c_runtime_reads_them_back() {
        let line = command_line(
            Path::new(r"C:\Program Files\nodejs\node.exe"),
            &[
                "plain".into(),
                "two words".into(),
                r#"say "hi""#.into(),
                r"ends\".into(),
            ],
        );
        let line = String::from_utf16_lossy(&line[..line.len() - 1]);
        assert_eq!(
            line,
            r#""C:\Program Files\nodejs\node.exe" plain "two words" "say \"hi\"" ends\"#
        );
    }

    /// The app's end as the host holds it: a thread waits to hear the runtime while another tells it something, which
    /// a pipe handle that isn't overlapped would hold up until the runtime spoke; and cutting the channel ends the
    /// read that waits, and breaks the runtime's end.
    #[test]
    fn writes_while_a_read_waits_and_ends_that_read_as_the_channel_is_cut() {
        use std::time::Duration;

        let (done, finished) = std::sync::mpsc::channel();
        // On a thread of its own, so a channel that stalls fails the test rather than hanging it.
        std::thread::spawn(move || {
            let (mut end, theirs) = control_pipe().unwrap();
            // The runtime's end, read and written here as the app's is: both are overlapped.
            let mut theirs = PipeEnd(theirs);
            let mut reader = end.try_clone().unwrap();
            let (heard, hearing) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut byte = [0u8; 1];
                let read = reader.read(&mut byte);
                let _ = heard.send(read.map(|read| (read, byte[0])));
                let _ = heard.send(reader.read(&mut byte).map(|read| (read, 0)));
            });
            // The read waits by now.
            std::thread::sleep(Duration::from_millis(100));
            end.write_all(b"to the runtime").unwrap();
            let mut told = [0u8; 14];
            theirs.read_exact(&mut told).unwrap();
            assert_eq!(&told, b"to the runtime");
            theirs.write_all(b"!").unwrap();
            assert_eq!(hearing.recv().unwrap().unwrap(), (1, b'!'));
            // The next read waits by now; cut through another handle, it ends as the pipe's end reads.
            std::thread::sleep(Duration::from_millis(100));
            end.shutdown(std::net::Shutdown::Both).unwrap();
            assert_eq!(hearing.recv().unwrap().unwrap(), (0, 0));
            assert!(end.write_all(b"after").is_err());
            assert!(theirs.write_all(b"from the runtime").is_err());
            let _ = done.send(());
        });
        finished.recv_timeout(Duration::from_secs(30)).expect(
            "the channel carried what it was given, and ended as it was cut, within half a minute",
        );
    }

    /// Real Node, given the channel as fd 3 as the runtime is: it finds a pipe there, and a frame goes each way.
    #[test]
    fn hands_node_its_end_of_the_control_channel_as_fd_3() {
        let node = super::super::find_node(None).expect("Node on the PATH");
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("echo.js");
        std::fs::write(
            &script,
            r#"
const { Socket } = require('net')
const stat = require('fs').fstatSync(3)
const fifo = stat.isFIFO()
// What libuv says fd 3 is: a pipe (POSIX's S_IFIFO, 0o010000), as Node's Windows build has no fs.constants.S_IFIFO
// for isFIFO to compare with (it reads false there whatever the handle).
const piped = (stat.mode & 0o170000) === 0o010000
const node = `Node ${process.version}, fd 3's mode ${stat.mode.toString(8)}`
const socket = new Socket({ fd: 3, readable: true, writable: true, allowHalfOpen: false })
let held = Buffer.alloc(0)
socket.on('data', (data) => {
  held = Buffer.concat([held, data])
  if (held.length < 8 || held.length < 8 + held.readUInt32BE(4)) return
  const body = held.subarray(8, 8 + held.readUInt32BE(4)).toString()
  const reply = Buffer.from(JSON.stringify({ fifo, piped, node, got: body }))
  const head = Buffer.alloc(8)
  head.writeUInt32BE(0, 0)
  head.writeUInt32BE(reply.length, 4)
  socket.end(Buffer.concat([head, reply]))
})
"#,
        )
        .unwrap();
        let (mut end, theirs) = control_pipe().unwrap();
        let env: Vec<_> = std::env::vars_os().collect();
        let mut spawned = spawn(
            Launching {
                program: node,
                args: vec![script.into_os_string()],
                env,
            },
            theirs,
        )
        .unwrap();
        assert!(spawned.pid > 0);
        // On a thread of its own, so a channel that stalls fails the test in a minute rather than hanging it.
        let mut reader = end.try_clone().unwrap();
        let (heard, hearing) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            write_channel(&mut end, 0, br#"{"hello":"runtime"}"#).unwrap();
            let _ = heard.send(read_channel(&mut reader));
        });
        let Ok(said) = hearing.recv_timeout(std::time::Duration::from_secs(60)) else {
            let _ = spawned.kill();
            let mut said = String::new();
            if let Some(mut stderr) = spawned.stderr.take() {
                let _ = stderr.read_to_string(&mut said);
            }
            panic!("Node said nothing back on fd 3 within a minute; its stderr: {said}");
        };
        let (connection, body) = said.unwrap().expect("a frame back");
        assert_eq!(connection, 0);
        let said: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(said["got"], r#"{"hello":"runtime"}"#, "{}", said["node"]);
        // libuv sees a pipe on fd 3. `stat.isFIFO()`, which pipeParent.ts's `pipeHere` asks on Windows, reads false
        // there whatever the handle (Node v24.24.0 on the runner: mode 0o10000, isFIFO false), so pipeHere must read
        // the mode as here.
        assert_eq!(
            said["piped"], true,
            "fd 3 is a pipe as libuv sees it: {}",
            said["node"]
        );
        assert_eq!(said["got"], r#"{"hello":"runtime"}"#);
        assert_eq!(spawned.wait().unwrap(), 0);
        // Its stdout, for runtime.log: it ends as the runtime does.
        let mut printed = String::new();
        spawned
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut printed)
            .unwrap();
        assert_eq!(printed, "");
    }
}
