//! Windows: a pseudo-console (ConPTY), its shell started in it, and the pipes that are its two ways.
//!
//! Its pipes are read and waited on by threads of their own, as nothing else can wait for them. What it prints is read to its
//! end whoever takes it: Windows holds a console's closing until all it printed has been read.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, PipeReader, PipeWriter, Read as _};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::pin::Pin;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, ready};

use futures_util::future::BoxFuture;
use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::{mpsc, watch};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, UpdateProcThreadAttribute,
    WaitForSingleObject,
};

use super::{Exit, Screen, Shell, Starts, Terminal};
use crate::machine::os::windows::{size_of_u32, terminate};

/// How much of what it prints is read at once.
const PIECE: usize = 64 * 1024;

fn size(cols: u16, rows: u16) -> COORD {
    let side = |side: u16| i16::try_from(side).unwrap_or(i16::MAX);
    COORD {
        X: side(cols),
        Y: side(rows),
    }
}

/// A pseudo-console, closed as it is let go of: what runs in it is told, and stopped.
struct Console(HPCON);

impl Console {
    fn new(size: COORD, input: &PipeReader, output: &PipeWriter) -> io::Result<Self> {
        let mut console = HPCON::default();
        // SAFETY: both pipes are open for the call, which takes its own handles to them, and `console` lives across it.
        let made = unsafe {
            CreatePseudoConsole(
                size,
                input.as_raw_handle(),
                output.as_raw_handle(),
                0,
                &raw mut console,
            )
        };
        if made < 0 {
            return Err(io::Error::from_raw_os_error(made));
        }
        Ok(Self(console))
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: the console is ours, open, and closed only here.
        unsafe { ClosePseudoConsole(self.0) };
    }
}

/// The console, held until it is closed.
type Held = Arc<Mutex<Option<Console>>>;

/// Closes the console, which waits until what it printed is read.
fn close(held: &Held) {
    let console = held.lock().unwrap_or_else(PoisonError::into_inner).take();
    drop(console);
}

/// What a process is given as it starts beyond the usual: its console.
struct Given(Vec<usize>);

impl Given {
    fn console(console: &Console) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: with no list, it only says how much room one needs.
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &raw mut bytes) };
        let mut given = vec![0; bytes.div_ceil(size_of::<usize>())];
        let list = given.as_mut_ptr().cast();
        // SAFETY: the list has the room asked for, aligned as a pointer is.
        if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &raw mut bytes) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut given = Self(given);
        let attribute = PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize;
        // SAFETY: the list was begun above with room for one; this attribute's value is the console itself, not a pointer
        // to it, and the console outlives the start it is given to.
        let set = unsafe {
            UpdateProcThreadAttribute(
                given.list(),
                0,
                attribute,
                console.0 as *const _,
                size_of::<HPCON>(),
                null_mut(),
                null(),
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(given)
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for Given {
    fn drop(&mut self) {
        // SAFETY: the list was begun as this was made, and ends only here.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// Text as Windows' wide functions take it, ending in NUL; refused where a NUL within would end it sooner.
fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    wide.push(0);
    Ok(wide)
}

/// An argument in a command line, as the programs Windows starts read theirs.
fn quoted(argument: &OsStr) -> OsString {
    let text = argument.to_string_lossy();
    if !text.is_empty() && !text.contains([' ', '\t', '"']) {
        return argument.to_owned();
    }
    let mut quoted = String::from('"');
    let mut slashes = 0;
    for letter in text.chars() {
        match letter {
            '\\' => slashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        quoted.push(letter);
    }
    quoted.push_str(&"\\".repeat(slashes));
    quoted.push('"');
    quoted.into()
}

/// An environment as Windows takes one: each variable and its value, by name whatever its case, a NUL after each and one
/// at the end.
fn block(env: &BTreeMap<OsString, OsString>) -> io::Result<Vec<u16>> {
    let mut variables: Vec<_> = env.iter().collect();
    variables.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    let mut block = Vec::new();
    for (name, value) in variables {
        let mut variable = name.clone();
        variable.push("=");
        variable.push(value);
        block.extend(wide(&variable)?);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

/// The shell started in the console: its process, and its pid.
fn start(starts: &Starts, console: &Console) -> io::Result<(OwnedHandle, u32)> {
    let mut line = quoted(&starts.program);
    for argument in &starts.args {
        line.push(" ");
        line.push(quoted(argument));
    }
    let (mut line, cwd) = (wide(&line)?, wide(starts.cwd.as_os_str())?);
    let env = block(&starts.env)?;
    let mut given = Given::console(console)?;
    let start = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of_u32::<STARTUPINFOEXW>(),
            // Said to have none of its own, else it takes Althar's, which are pipes, over its console's.
            dwFlags: STARTF_USESTDHANDLES,
            ..Default::default()
        },
        lpAttributeList: given.list(),
    };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: the command line, the folder and the environment end in NUL as each is read, the start's structure says its
    // size and its list is begun, and all of them live across the call.
    let made = unsafe {
        CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            env.as_ptr().cast(),
            cwd.as_ptr(),
            (&raw const start).cast(),
            &raw mut started,
        )
    };
    if made == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both handles were just opened for us, and nothing else owns them.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(started.hProcess),
            OwnedHandle::from_raw_handle(started.hThread),
        )
    };
    drop(thread);
    Ok((process, started.dwProcessId))
}

/// Work that waits, on a thread of its own.
fn beside(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let thread = std::thread::Builder::new().name(name.to_owned());
    thread.spawn(work).map(drop)
}

/// Reads all a console prints, to its end, giving it to who takes it while there is one.
fn read(mut output: PipeReader, taken: &mpsc::Sender<Vec<u8>>) {
    let mut piece = vec![0; PIECE];
    while let Ok(read) = output.read(&mut piece) {
        if read == 0 {
            break;
        }
        // Nobody takes it any more: read all the same, so the console closes.
        let _ = taken.blocking_send(piece[..read].to_vec());
    }
}

/// Waits for a process to end, and how it did.
fn waited(process: &OwnedHandle) -> Exit {
    let mut code = 1;
    // SAFETY: the process's handle is open while it is held, and `code` lives across the call.
    unsafe {
        WaitForSingleObject(process.as_raw_handle(), INFINITE);
        GetExitCodeProcess(process.as_raw_handle(), &raw mut code);
    }
    Exit {
        code: code.into(),
        signalled: false,
    }
}

pub(super) fn open(starts: &Starts) -> io::Result<Terminal> {
    let (typed, input) = io::pipe()?;
    let (output, printed) = io::pipe()?;
    let console = Console::new(size(starts.cols, starts.rows), &typed, &printed)?;
    let (process, pid) = start(starts, &console)?;
    // The console has its own: these held open, its output would never end.
    drop((typed, printed));

    let held: Held = Arc::new(Mutex::new(Some(console)));
    let (taken, pieces) = mpsc::channel(1);
    beside("terminal-output", move || read(output, &taken))?;
    let process = Arc::new(process);
    let (ending, ended) = watch::channel(None);
    let (its, over) = (process.clone(), held.clone());
    beside("terminal-shell", move || {
        ending.send_replace(Some(waited(&its)));
        // Its output ends as its console closes.
        close(&over);
    })?;
    let input = std::fs::File::from(OwnedHandle::from(input));
    Ok(Terminal {
        pid,
        output: Box::new(Printed {
            pieces,
            left: Vec::new(),
            from: 0,
        }),
        input: Box::new(tokio::fs::File::from_std(input)),
        screen: Box::new(Front(held.clone())),
        shell: Box::new(Started {
            process,
            ended,
            held,
        }),
    })
}

/// What the console prints, as its thread reads it.
struct Printed {
    pieces: mpsc::Receiver<Vec<u8>>,
    left: Vec<u8>,
    /// How much of `left` is taken.
    from: usize,
}

impl AsyncRead for Printed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.from == self.left.len() {
            let Some(piece) = ready!(self.pieces.poll_recv(context)) else {
                return Poll::Ready(Ok(()));
            };
            (self.left, self.from) = (piece, 0);
        }
        let until = self.left.len().min(self.from + into.remaining());
        into.put_slice(&self.left[self.from..until]);
        self.from = until;
        Poll::Ready(Ok(()))
    }
}

struct Front(Held);

impl Screen for Front {
    fn resize(&self, cols: u16, rows: u16) {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(console) = held.as_ref() {
            // SAFETY: the console is open while it is held.
            unsafe { ResizePseudoConsole(console.0, size(cols, rows)) };
        }
    }

    fn front(&self) -> Option<String> {
        None
    }
}

struct Started {
    process: Arc<OwnedHandle>,
    ended: watch::Receiver<Option<Exit>>,
    held: Held,
}

impl Started {
    /// Closes the console on a thread that may wait.
    fn close(&self) {
        let held = self.held.clone();
        if beside("terminal-close", move || close(&held)).is_err() {
            terminate(self.process.as_raw_handle());
        }
    }
}

impl Shell for Started {
    fn ended(&mut self) -> BoxFuture<'_, Exit> {
        Box::pin(async {
            let ended = self.ended.wait_for(Option::is_some).await;
            ended.ok().and_then(|ended| *ended).unwrap_or(Exit {
                code: 1,
                signalled: false,
            })
        })
    }

    fn hang_up(&mut self) {
        self.close();
    }

    fn kill(&mut self) {
        terminate(self.process.as_raw_handle());
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_an_argument_as_programs_read_theirs() {
        for (argument, line) in [
            ("-NoLogo", "-NoLogo"),
            ("", r#""""#),
            ("two words", r#""two words""#),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"say "hi\""#, r#""say \"hi\\\"""#),
        ] {
            assert_eq!(quoted(OsStr::new(argument)), OsStr::new(line));
        }
    }

    #[test]
    fn an_environment_is_by_name_and_ends_twice() {
        let env = [("path", "C:\\"), ("A", "1"), ("b", "")];
        let env = env.map(|(name, value)| (name.into(), value.into()));
        let block = block(&env.into()).unwrap();
        let block = String::from_utf16(&block).unwrap();
        assert_eq!(block, "A=1\0b=\0path=C:\\\0\0");
        assert_eq!(super::block(&BTreeMap::new()).unwrap(), [0, 0]);
    }
}
