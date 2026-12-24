//! The speech process, and what is asked of it (`main/system/dictation.ts`): the desktop's own bundle, on Node, which
//! brings the model down and turns speech into text on this machine. It starts with the first thing asked, goes once it
//! has sat idle, and the model's memory with it. It is spoken to over its input and output, a line of JSON a message
//! (`apps/desktop/src/speech/pipe.ts`).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use althar_client::dictation::{Going, Presence, Stopped};
use althar_words::words;
use base64::Engine;
use serde_json::{Value, json};

use crate::diagnostics::processes;

/// The speech process goes after this long with nothing to do.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// How long Remove waits for the speech process to go before it deletes the model anyway.
const EXIT_WAIT: Duration = Duration::from_secs(5);
/// The model's id and name, its size, and its files: the bundle's own `PARAKEET` (`speech/model.ts`), which downloads
/// and checks them. A test holds the two to each other.
pub const MODEL: Model = Model {
    id: "parakeet-tdt-0.6b-v3-int8",
    name: "Parakeet TDT 0.6B v3",
    files: &[
        ("tokens.txt", 93_939),
        ("joiner.int8.onnx", 6_355_277),
        ("decoder.int8.onnx", 11_845_275),
        ("encoder.int8.onnx", 652_184_281),
    ],
};

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub files: &'static [(&'static str, u64)],
}

impl Model {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|(_, size)| size).sum()
    }
}

/// Reads how much of the model is in `folder`, which never starts the speech process.
pub fn presence(folder: &Path) -> Presence {
    let size = MODEL.size();
    let mark = std::fs::read(folder.join("ready.json")).ok();
    let mark = mark.and_then(|mark| serde_json::from_slice::<Value>(&mark).ok());
    if mark.is_some_and(|mark| mark["id"] == MODEL.id) {
        return Presence {
            ready: true,
            got: size,
            size,
        };
    }
    let size_at = |name: &str| std::fs::metadata(folder.join(name)).map_or(0, |file| file.len());
    let got = (MODEL.files.iter())
        .map(|(name, size)| match size_at(name) {
            0 => size_at(&format!("{name}.part")).min(*size),
            here => here.min(*size),
        })
        .sum();
    Presence {
        ready: false,
        got,
        size,
    }
}

fn going_of(said: &Value) -> Option<Going> {
    let (got, size) = (
        said["got"].as_u64().unwrap_or(0),
        said["size"].as_u64().unwrap_or_else(|| MODEL.size()),
    );
    Some(match said["type"].as_str()? {
        "progress" => Going::Progress { got, size },
        "downloaded" => Going::Downloaded,
        "stopped" => {
            let stop = &said["stop"];
            let why = match stop["reason"].as_str() {
                Some("space") => Stopped::Space {
                    need: stop["need"].as_u64().unwrap_or(size),
                    free: stop["free"].as_u64().unwrap_or(0),
                },
                Some("corrupt") => Stopped::Damaged,
                _ => Stopped::Network,
            };
            Going::Stopped { why, got, size }
        }
        _ => return None,
    })
}

/// How the speech process is started.
#[derive(Clone, Debug)]
pub struct SpeechOptions {
    pub node: PathBuf,
    /// `speech/speech.js`.
    pub script: PathBuf,
    /// The folder models are kept in.
    pub models: PathBuf,
    /// The end-to-end tests' stand-in model.
    pub fake: bool,
}

type Told = Arc<dyn Fn(Going) + Send + Sync>;
type Answered = Result<Value, String>;

struct Waiting {
    kind: &'static str,
    process: u64,
    answer: Sender<Answered>,
}

struct Process {
    number: u64,
    child: Child,
    input: ChildStdin,
}

#[derive(Default)]
struct State {
    process: Option<Process>,
    /// Told to go, and not gone yet, each with whether a download went with it: no more work is handed to one.
    going: Vec<(Process, bool)>,
    started: u64,
    next: u64,
    waiting: HashMap<String, Waiting>,
    downloading: bool,
    /// How far the download had come, last it said: what a speech process that stopped on the way leaves.
    got: u64,
    /// The model is being removed: nothing starts a speech process or reads the model until it's done.
    removing: bool,
    /// When something was last asked or answered.
    rested: Option<Instant>,
}

struct Inner {
    options: SpeechOptions,
    told: Told,
    state: Mutex<State>,
    /// The model was removed, or a process went.
    changed: Condvar,
}

/// The speech process, started and stopped as it is needed. Clones are the same.
#[derive(Clone)]
pub struct Speech(Arc<Inner>);

impl Speech {
    /// `told` hears how a download goes, on a thread of this module's.
    pub fn new(options: SpeechOptions, told: impl Fn(Going) + Send + Sync + 'static) -> Speech {
        Speech(Arc::new(Inner {
            options,
            told: Arc::new(told),
            state: Mutex::default(),
            changed: Condvar::new(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// The state once the model isn't being removed.
    fn settled(&self) -> MutexGuard<'_, State> {
        let mut state = self.state();
        while state.removing {
            state = (self.0.changed)
                .wait(state)
                .unwrap_or_else(|poison| poison.into_inner());
        }
        state
    }

    fn folder(&self) -> PathBuf {
        self.0.options.models.join(MODEL.id)
    }

    /// How much of the model is here, and whether it is coming down now.
    pub fn standing(&self) -> (Presence, bool) {
        let (downloading, got) = {
            let state = self.settled();
            (state.downloading, state.got)
        };
        let mut here = presence(&self.folder());
        if downloading {
            here.got = here.got.max(got);
        }
        (here, downloading)
    }

    /// Asks the speech process, started where it isn't running: what answers it.
    fn ask(&self, kind: &'static str, extra: Value) -> Result<Receiver<Answered>, String> {
        let mut state = self.settled();
        if state.process.is_none() {
            self.start(&mut state)
                .map_err(|why| format!("{} ({why})", stopped_words()))?;
        }
        state.next += 1;
        let id = state.next.to_string();
        let mut asked = json!({ "id": id, "type": kind });
        if let (Some(asked), Value::Object(extra)) = (asked.as_object_mut(), extra) {
            asked.extend(extra);
        }
        let (answer, answered) = mpsc::channel();
        let Some(process) = state.process.as_mut() else {
            return Err(stopped_words());
        };
        let number = process.number;
        let sent = process
            .input
            .write_all(format!("{asked}\n").as_bytes())
            .and_then(|()| process.input.flush());
        sent.map_err(|_| stopped_words())?;
        state.waiting.insert(
            id,
            Waiting {
                kind,
                process: number,
                answer,
            },
        );
        state.rested = Some(Instant::now());
        Ok(answered)
    }

    fn start(&self, state: &mut State) -> std::io::Result<()> {
        let options = &self.0.options;
        let mut command = Command::new(&options.node);
        command
            .arg(&options.script)
            .env("ALTHAR_SPEECH", &options.models)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if options.fake {
            command.env("ALTHAR_FAKE_SPEECH", "1");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // No console of its own.
            command.creation_flags(0x0800_0000);
        }
        let started = command.spawn();
        if let Err(error) = &started {
            processes::not_started(processes::SPEECH, error);
        }
        let mut child = started?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(std::io::Error::other("no pipes"));
        };
        state.started += 1;
        let number = state.started;
        state.process = Some(Process {
            number,
            child,
            input,
        });
        let hearing = self.clone();
        thread::Builder::new()
            .name("althar-speech".into())
            .spawn(move || {
                // By bytes, as what the native addon prints may be no UTF-8, and isn't a message.
                for line in (BufReader::new(output).split(b'\n')).map_while(Result::ok) {
                    if let Ok(said) = serde_json::from_slice::<Value>(&line) {
                        hearing.heard(number, &said);
                    }
                }
                hearing.went(number);
            })?;
        let resting = self.clone();
        thread::spawn(move || resting.rest(number, IDLE));
        Ok(())
    }

    fn heard(&self, number: u64, said: &Value) {
        let mut state = self.state();
        if said["type"] == "answer" {
            let id = said["id"].as_str().unwrap_or_default();
            if state
                .waiting
                .get(id)
                .is_some_and(|waiting| waiting.process == number)
                && let Some(waiting) = state.waiting.remove(id)
            {
                state.rested = Some(Instant::now());
                let _ = waiting.answer.send(match said["error"].as_str() {
                    Some(why) => Err(why.to_owned()),
                    None => Ok(said["value"].clone()),
                });
            }
            return;
        }
        if state.process.as_ref().map(|process| process.number) != Some(number) {
            return;
        }
        let Some(going) = going_of(said) else { return };
        match &going {
            Going::Progress { got, .. } => state.got = *got,
            Going::Downloaded | Going::Stopped { .. } => {
                state.downloading = false;
                // A download outlasts the idle wait: it starts again from when the download ends.
                state.rested = Some(Instant::now());
            }
            Going::Cancelled | Going::Removed => {}
        }
        drop(state);
        (self.0.told)(going);
    }

    /// The process went: what waited on it hears so, and a download under way stopped with it.
    fn went(&self, number: u64) {
        let mut state = self.state();
        if (state.process.as_ref()).is_some_and(|process| process.number == number) {
            leave(&mut state);
        }
        let mut stopped = None;
        if let Some(at) = (state.going.iter()).position(|(process, _)| process.number == number) {
            let (process, downloading) = state.going.remove(at);
            let Process {
                mut child, input, ..
            } = process;
            // It ends as its input does; one that closed its output and stays is ended, as nothing hears it.
            drop(input);
            let by = Instant::now() + Duration::from_secs(1);
            while Instant::now() < by && matches!(child.try_wait(), Ok(None)) {
                thread::sleep(Duration::from_millis(10));
            }
            let _ = child.kill();
            if let Ok(status) = child.wait() {
                processes::stopped(processes::SPEECH, status);
            }
            stopped = downloading.then(|| Going::Stopped {
                why: Stopped::Network,
                got: state.got,
                size: MODEL.size(),
            });
        }
        let left: Vec<String> = (state.waiting.iter())
            .filter(|(_, waiting)| waiting.process == number)
            .map(|(id, _)| id.clone())
            .collect();
        for id in left {
            if let Some(waiting) = state.waiting.remove(&id) {
                let _ = waiting.answer.send(Err(stopped_words()));
            }
        }
        self.0.changed.notify_all();
        drop(state);
        if let Some(stopped) = stopped {
            (self.0.told)(stopped);
        }
    }

    /// Stops a process once it has had nothing to do for a while.
    fn rest(&self, number: u64, idle: Duration) {
        let mut wait = idle;
        loop {
            thread::sleep(wait);
            let mut state = self.state();
            if state.process.as_ref().map(|process| process.number) != Some(number) {
                return;
            }
            let rested = state.rested.map_or(idle, |since| since.elapsed());
            if rested >= idle && !state.downloading && state.waiting.is_empty() {
                kill(&mut state);
                return;
            }
            wait = idle
                .saturating_sub(rested)
                .max(Duration::from_millis(10).max(idle / 20));
        }
    }

    /// Brings the model down; how it goes is told.
    pub fn download(&self) -> Result<(), String> {
        {
            let mut state = self.settled();
            state.downloading = true;
            state.got = 0;
        }
        let asked = wait_for(self.ask("download", json!({}))).map(|_| ());
        if asked.is_err() {
            self.state().downloading = false;
        }
        asked
    }

    /// Calls the download off, keeping nothing of it.
    pub fn cancel(&self) -> Result<(), String> {
        self.settled().downloading = false;
        wait_for(self.ask("cancel", json!({})))?;
        (self.0.told)(Going::Cancelled);
        Ok(())
    }

    /// Has the model in memory by when it is wanted.
    pub fn prepare(&self) -> Result<(), String> {
        wait_for(self.ask("prepare", json!({}))).map(|_| ())
    }

    /// Turns speech into text.
    pub fn transcribe(&self, samples: &[f32], sample_rate: u32) -> Result<String, String> {
        if samples.is_empty() {
            return Err(words().main.processes.dictation.nothing.to_owned());
        }
        let bytes: Vec<u8> = samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        let samples = base64::engine::general_purpose::STANDARD.encode(bytes);
        let said = wait_for(self.ask(
            "transcribe",
            json!({ "samples": samples, "sampleRate": sample_rate }),
        ))?;
        Ok(said.as_str().unwrap_or_default().to_owned())
    }

    /// Frees the model's space. The speech process goes first, since it holds the model open; refused while speech is
    /// being written down, whose words would be lost.
    pub fn remove(&self) -> Result<(), String> {
        {
            let mut state = self.settled();
            if (state.waiting.values())
                .any(|waiting| matches!(waiting.kind, "transcribe" | "prepare"))
            {
                return Err(words().main.processes.dictation.busy.to_owned());
            }
            state.removing = true;
            state.downloading = false;
            state.got = 0;
            // Windows can't delete files the process still has open: it is waited for, but not for ever.
            kill(&mut state);
            let by = Instant::now() + EXIT_WAIT;
            while !state.going.is_empty() {
                let left = by.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    state.going.clear();
                    break;
                }
                state = (self.0.changed.wait_timeout(state, left))
                    .unwrap_or_else(|poison| poison.into_inner())
                    .0;
            }
        }
        let removed = match std::fs::remove_dir_all(self.folder()) {
            Err(why) if why.kind() != std::io::ErrorKind::NotFound => Err(why.to_string()),
            _ => Ok(()),
        };
        self.state().removing = false;
        self.0.changed.notify_all();
        removed?;
        (self.0.told)(Going::Removed);
        Ok(())
    }

    /// Stops the speech process, as the app quits.
    pub fn stop(&self) {
        kill(&mut self.state());
    }
}

/// Has the process go, and hands it nothing more; its own thread sees it off.
fn kill(state: &mut State) {
    leave(state);
    for (process, _) in &mut state.going {
        let _ = process.child.kill();
    }
}

fn leave(state: &mut State) {
    if let Some(process) = state.process.take() {
        let downloading = std::mem::take(&mut state.downloading);
        state.going.push((process, downloading));
    }
}

pub(super) fn stopped_words() -> String {
    words().main.processes.dictation.process_stopped.to_owned()
}

fn wait_for(asked: Result<Receiver<Answered>, String>) -> Answered {
    asked?.recv().unwrap_or_else(|_| Err(stopped_words()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the bundle: answers as it does, and goes when told to.
    const SCRIPT: &str = r#"
const say = (m) => process.stdout.write(JSON.stringify(m) + '\n')
process.stdout.write(Buffer.from([0xff, 0x0a]))
console.log('loaded, says the addon')
require('node:readline').createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, type, samples, sampleRate } = JSON.parse(line)
  if (type === 'transcribe') {
    const bytes = Buffer.from(samples, 'base64')
    if (sampleRate === 1) return process.exit(3)
    if (sampleRate === 2) return
    say({ type: 'answer', id, value: `${bytes.length / 4} at ${sampleRate}, the last ${bytes.readFloatLE(bytes.length - 4)}, by ${process.pid}` })
  } else if (type === 'prepare') say({ type: 'answer', id, error: 'no model' })
  else say({ type: 'answer', id })
  if (type === 'download') {
    say({ type: 'progress', got: 5, size: 10 })
    if (process.env.ALTHAR_FAKE_SPEECH === '1') say({ type: 'stopped', stop: { reason: 'space', need: 7, free: 1 }, got: 5, size: 10 })
  }
}).on('close', () => process.exit(0))
"#;

    struct Given {
        speech: Speech,
        told: Receiver<Going>,
        folder: tempfile::TempDir,
    }

    fn given(fake: bool) -> Given {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("speech.cjs");
        std::fs::write(&script, SCRIPT).unwrap();
        let (tell, told) = mpsc::channel();
        let options = SpeechOptions {
            node: crate::runtime::find_node(None).expect("Node"),
            script,
            models: folder.path().join("models"),
            fake,
        };
        Given {
            speech: Speech::new(options, move |going| {
                let _ = tell.send(going);
            }),
            told,
            folder,
        }
    }

    const WAIT: Duration = Duration::from_secs(20);

    #[test]
    fn the_model_is_the_bundles_own() {
        let bundle = include_str!("../../../../../desktop/src/speech/model.ts");
        assert!(bundle.contains(&format!("id: '{}'", MODEL.id)));
        assert!(bundle.contains(&format!("name: '{}'", MODEL.name)));
        for (name, size) in MODEL.files {
            let digits = size.to_string();
            let grouped: Vec<&str> = (digits.as_bytes())
                .rchunks(3)
                .rev()
                .map(|three| std::str::from_utf8(three).unwrap())
                .collect();
            let line = format!("name: '{name}', size: {}", grouped.join("_"));
            assert!(bundle.contains(&line), "{line}");
        }
        assert_eq!(bundle.matches("sha256: '").count(), MODEL.files.len());
    }

    #[test]
    fn writes_speech_down_and_passes_on_what_the_process_says_went_wrong() {
        let given = given(false);
        let said = given.speech.transcribe(&[0., 0.5, -0.25], 16_000).unwrap();
        assert!(
            said.starts_with("3 at 16000, the last -0.25, by "),
            "{said}"
        );
        assert_eq!(given.speech.prepare(), Err("no model".into()));
        assert_eq!(
            given.speech.transcribe(&[], 16_000),
            Err(words().main.processes.dictation.nothing.into())
        );
    }

    #[test]
    fn says_so_where_the_process_goes_and_starts_another_for_the_next() {
        let given = given(false);
        assert_eq!(given.speech.transcribe(&[0.], 1), Err(stopped_words()));
        assert!(given.speech.transcribe(&[0.], 16_000).is_ok());
        given.speech.stop();
        assert!(given.speech.transcribe(&[0.], 16_000).is_ok());
    }

    #[test]
    fn says_how_a_download_goes_and_that_it_stopped_with_the_process() {
        let given = given(false);
        assert_eq!(given.speech.standing().0.got, 0);
        given.speech.download().unwrap();
        let progress = Going::Progress { got: 5, size: 10 };
        assert_eq!(given.told.recv_timeout(WAIT).unwrap(), progress);
        let (here, downloading) = given.speech.standing();
        assert_eq!((here.ready, here.got, downloading), (false, 5, true));
        given.speech.stop();
        assert_eq!(
            given.told.recv_timeout(WAIT).unwrap(),
            Going::Stopped {
                why: Stopped::Network,
                got: 5,
                size: MODEL.size()
            }
        );
        assert!(!given.speech.standing().1);
        given.speech.cancel().unwrap();
        assert_eq!(given.told.recv_timeout(WAIT).unwrap(), Going::Cancelled);
    }

    #[test]
    fn a_download_without_room_says_how_much_it_needs() {
        let given = given(true);
        given.speech.download().unwrap();
        given.told.recv_timeout(WAIT).unwrap();
        assert_eq!(
            given.told.recv_timeout(WAIT).unwrap(),
            Going::Stopped {
                why: Stopped::Space { need: 7, free: 1 },
                got: 5,
                size: 10
            }
        );
    }

    #[test]
    fn removes_the_model_once_its_process_has_gone_and_never_while_speech_is_written_down() {
        let given = given(false);
        let model = given.folder.path().join("models").join(MODEL.id);
        std::fs::create_dir_all(&model).unwrap();
        std::fs::write(model.join("tokens.txt.part"), "abc").unwrap();
        assert_eq!(given.speech.standing().0.got, 3);
        std::fs::write(
            model.join("ready.json"),
            format!("{{\"id\":\"{}\"}}\n", MODEL.id),
        )
        .unwrap();
        assert!(given.speech.standing().0.ready);

        let writing = given.speech.clone();
        let held = thread::spawn(move || writing.transcribe(&[0.], 2));
        let by = Instant::now() + WAIT;
        while given.speech.state().waiting.is_empty() {
            assert!(Instant::now() < by);
            thread::sleep(Duration::from_millis(10));
        }
        let busy = words().main.processes.dictation.busy;
        assert_eq!(given.speech.remove(), Err(busy.into()));
        assert!(model.exists());
        given.speech.stop();
        assert_eq!(held.join().unwrap(), Err(stopped_words()));

        given.speech.remove().unwrap();
        assert!(!model.exists());
        assert_eq!(given.told.recv_timeout(WAIT).unwrap(), Going::Removed);
        assert!(!given.speech.standing().0.ready);
        given.speech.remove().expect("nothing to remove is removed");
    }

    #[test]
    fn a_process_with_nothing_to_do_goes() {
        let given = given(false);
        let first = given.speech.transcribe(&[0.], 16_000).unwrap();
        let number = given.speech.state().started;
        given.speech.rest(number, Duration::from_millis(50));
        let by = Instant::now() + WAIT;
        while given.speech.state().process.is_some() {
            assert!(Instant::now() < by, "it never went");
            thread::sleep(Duration::from_millis(10));
        }
        let second = given.speech.transcribe(&[0.], 16_000).unwrap();
        assert_ne!(first, second, "another process");
    }
}
