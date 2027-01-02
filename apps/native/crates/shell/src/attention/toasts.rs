//! Attention's notifications on Windows, as toasts, as Electron shows them there: a title and a line, with the system's
//! sound or none, replaced and closed by Althar's own ids, and what became of each: shown, turned away, clicked or
//! gone. Windows' calls wait on another process, so they are made on a thread of their own.
//!
//! A toast is shown under the app's id ([`APP_ID`]), which the installer's Start menu entry carries, so Windows names
//! and pictures Althar by that entry. A build from source has no entry, and is named by its registry class instead.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    ToastDismissalReason, ToastDismissedEventArgs, ToastFailedEventArgs, ToastNotification,
    ToastNotificationManager, ToastNotifier,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{HSTRING, IInspectable, h};

use super::notify::Sound;
use super::{Desktop, Notice, NoticeEvent};
use crate::APP_ID;

type Heard = Arc<dyn Fn(NoticeEvent) + Send + Sync>;

enum Command {
    Show(u64, Notice),
    Close(u64),
}

/// Windows' toasts, through a thread of their own.
pub struct Toasts {
    commands: Mutex<Sender<Command>>,
}

impl Toasts {
    /// Starts the thread; `heard` hears what becomes of each notification, from Windows' threads.
    pub fn start(heard: Heard) -> Toasts {
        let (commands, taken) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("althar-toasts".into())
            .spawn(move || serve(taken, heard));
        Toasts {
            commands: Mutex::new(commands),
        }
    }

    fn send(&self, command: Command) {
        if let Ok(commands) = self.commands.lock() {
            let _ = commands.send(command);
        }
    }
}

impl Desktop for Toasts {
    fn supported(&self) -> bool {
        true
    }
    fn show(&self, id: u64, notice: Notice) {
        self.send(Command::Show(id, notice));
    }
    fn close(&self, id: u64) {
        self.send(Command::Close(id));
    }
    /// The taskbar shows no count, as Electron's `setBadgeCount` shows none on Windows.
    fn count(&self, _count: u64) {}
}

fn serve(taken: Receiver<Command>, heard: Heard) {
    // SAFETY: this thread's own, made once, for as long as it lives.
    if let Err(error) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        for command in taken {
            if let Command::Show(id, _) = command {
                heard(NoticeEvent::Failed(id, error.message()));
            }
        }
        return;
    }
    let mut notifier: Option<ToastNotifier> = None;
    let mut shown: HashMap<u64, ToastNotification> = HashMap::new();
    for command in taken {
        match command {
            Command::Show(id, notice) => {
                let showing = (|| {
                    let with = match &notifier {
                        Some(notifier) => notifier.clone(),
                        None => notifier.insert(make_notifier()?).clone(),
                    };
                    let toast = toast(id, &notice, &heard)?;
                    with.Show(&toast)?;
                    windows::core::Result::Ok(toast)
                })();
                match showing {
                    Ok(toast) => {
                        shown.insert(id, toast);
                        heard(NoticeEvent::Shown(id));
                    }
                    Err(error) => heard(NoticeEvent::Failed(id, error.message())),
                }
            }
            Command::Close(id) => {
                if let (Some(toast), Some(notifier)) = (shown.remove(&id), &notifier) {
                    let _ = notifier.Hide(&toast);
                }
            }
        }
    }
}

fn make_notifier() -> windows::core::Result<ToastNotifier> {
    // Named for a build with no Start menu entry; one that has it is named by the entry.
    if let Ok(key) =
        windows_registry::CURRENT_USER.create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
    {
        let _ = key.set_string("DisplayName", "Althar");
    }
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
}

/// The toast a notice asks for, saying what becomes of it.
fn toast(id: u64, notice: &Notice, heard: &Heard) -> windows::core::Result<ToastNotification> {
    let toast = ToastNotification::CreateToastNotification(&document(notice)?)?;
    let clicked = heard.clone();
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            clicked(NoticeEvent::Clicked(id));
            Ok(())
        },
    ))?;
    let closed = heard.clone();
    toast.Dismissed(&TypedEventHandler::<
        ToastNotification,
        ToastDismissedEventArgs,
    >::new(move |_, why| {
        let waits = (why.as_ref())
            .and_then(|why| why.Reason().ok())
            .is_some_and(waits);
        if !waits {
            closed(NoticeEvent::Closed(id));
        }
        Ok(())
    }))?;
    let failed = heard.clone();
    toast.Failed(
        &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(move |_, why| {
            let why = why
                .as_ref()
                .and_then(|why| why.ErrorCode().ok())
                .map_or_else(String::new, |code| code.message());
            failed(NoticeEvent::Failed(id, why));
            Ok(())
        }),
    )?;
    Ok(toast)
}

/// Whether a toast gone for `why` still waits in the notification centre, where a press opens what it is of: its banner went
/// by itself, not by the person or the app.
fn waits(why: ToastDismissalReason) -> bool {
    why == ToastDismissalReason::TimedOut
}

/// The toast's XML, built by its nodes, so what an agent wrote is text and never markup.
fn document(notice: &Notice) -> windows::core::Result<XmlDocument> {
    let document = XmlDocument::new()?;
    let toast = document.CreateElement(h!("toast"))?;
    document.AppendChild(&toast)?;
    let visual = document.CreateElement(h!("visual"))?;
    toast.AppendChild(&visual)?;
    let binding = document.CreateElement(h!("binding"))?;
    binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
    visual.AppendChild(&binding)?;
    for said in [&notice.title, &notice.body] {
        let text = document.CreateElement(h!("text"))?;
        text.SetInnerText(&HSTRING::from(said.as_str()))?;
        binding.AppendChild(&text)?;
    }
    if notice.sound == Sound::Silent {
        let audio = document.CreateElement(h!("audio"))?;
        audio.SetAttribute(h!("silent"), h!("true"))?;
        toast.AppendChild(&audio)?;
    }
    Ok(document)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn notice(sound: Sound) -> Notice {
        Notice {
            title: "Kestrel <needs> you".into(),
            body: "Claude & Codex".into(),
            sound,
        }
    }

    #[test]
    fn a_toast_waits_in_the_notification_centre_only_once_its_banner_went_by_itself() {
        assert!(waits(ToastDismissalReason::TimedOut));
        assert!(!waits(ToastDismissalReason::UserCanceled));
        assert!(!waits(ToastDismissalReason::ApplicationHidden));
    }

    #[test]
    fn writes_what_it_says_as_text_and_is_silent_only_where_no_sound_is_chosen() {
        let said = document(&notice(Sound::Silent))
            .unwrap()
            .GetXml()
            .unwrap()
            .to_string();
        assert!(said.contains("Kestrel &lt;needs&gt; you"), "{said}");
        assert!(said.contains("Claude &amp; Codex"), "{said}");
        assert!(said.contains("silent=\"true\""), "{said}");
        let said = document(&notice(Sound::System))
            .unwrap()
            .GetXml()
            .unwrap()
            .to_string();
        assert!(!said.contains("audio"), "{said}");
    }

    /// Windows itself takes a toast, and says what became of it.
    #[test]
    #[ignore = "shows a notification on this computer"]
    fn shows_a_toast_and_hears_what_became_of_it() {
        let (said, hearing) = mpsc::channel();
        let said = Mutex::new(said);
        let toasts = Toasts::start(Arc::new(move |event| {
            let _ = said.lock().unwrap().send(event);
        }));
        toasts.show(7, notice(Sound::Silent));
        let first = hearing.recv_timeout(Duration::from_secs(30)).unwrap();
        println!("Windows said {first:?}");
        assert_eq!(first, NoticeEvent::Shown(7));
        toasts.close(7);
        while let Ok(event) = hearing.recv_timeout(Duration::from_secs(3)) {
            println!("then {event:?}");
        }
    }
}
