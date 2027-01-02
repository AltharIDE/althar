//! Attention's notifications on a Mac, through `UNUserNotificationCenter`, as Electron shows them there: a title and a
//! line, silent, with the system's sound or the alert sound the person chose by name, shown though Althar is in front
//! (whether to say it at all is attention's to decide), closed by Althar's own ids, and what became of each: shown,
//! turned away, or clicked. The Dock's count is the app's (crates/app/src/dock.rs).
//!
//! The centre is asked from a thread of its own, as its calls can wait on the system's service. The first notification
//! asks the person's leave, as Electron's does. A program outside an app bundle has no centre: the framework ends the
//! process that asks for it, so there a build from source shows none.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use super::notify::Sound;
use super::{Desktop, Notice, NoticeEvent};

type Heard = Arc<dyn Fn(NoticeEvent) + Send + Sync>;

/// What Althar's notifications are named by, before each one's id. Those of a launch before this one share the names,
/// so a click on one of them would be taken for this launch's: each launch names its own.
fn named(launch: u32, id: u64) -> String {
    format!("althar-{launch}-{id}")
}

/// The id a notification of this launch is named by.
fn id_in(launch: u32, name: &str) -> Option<u64> {
    name.strip_prefix(&format!("althar-{launch}-"))?
        .parse()
        .ok()
}

enum Command {
    Show(u64, Notice),
    Close(u64),
}

/// The Mac's notification centre, through a thread of its own.
pub struct Banners {
    commands: Option<Mutex<Sender<Command>>>,
}

impl Banners {
    /// Starts the thread, where this is an app; `heard` hears what becomes of each notification, from any thread.
    pub fn start(heard: Heard) -> Banners {
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Banners { commands: None };
        }
        let (commands, taken) = mpsc::channel();
        let started = thread::Builder::new()
            .name("althar-banners".into())
            .spawn(move || serve(taken, heard));
        Banners {
            commands: started.is_ok().then(|| Mutex::new(commands)),
        }
    }

    fn send(&self, command: Command) {
        if let Some(Ok(commands)) = self.commands.as_ref().map(Mutex::lock) {
            let _ = commands.send(command);
        }
    }
}

impl Desktop for Banners {
    fn supported(&self) -> bool {
        self.commands.is_some()
    }
    fn show(&self, id: u64, notice: Notice) {
        self.send(Command::Show(id, notice));
    }
    fn close(&self, id: u64) {
        self.send(Command::Close(id));
    }
    /// The Dock's, which only the main thread draws.
    fn count(&self, _count: u64) {}
}

fn serve(taken: Receiver<Command>, heard: Heard) {
    let launch = std::process::id();
    let center = UNUserNotificationCenter::currentNotificationCenter();
    // The centre holds its delegate weakly: it lives as long as this thread.
    let hears = Hears::new(launch, heard.clone());
    center.setDelegate(Some(ProtocolObject::from_ref(&*hears)));
    let mut asked = false;
    for command in taken {
        autoreleasepool(|_| match command {
            Command::Show(id, notice) => {
                if !asked {
                    asked = true;
                    // The centre turns away what comes before the person has answered: the first waits for it, and
                    // those after it in the channel.
                    let (answer, answered) = mpsc::channel();
                    let answers = RcBlock::new(move |_: Bool, _: *mut NSError| {
                        let _ = answer.send(());
                    });
                    center.requestAuthorizationWithOptions_completionHandler(
                        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                        &answers,
                    );
                    let _ = answered.recv();
                }
                show(&center, launch, id, &notice, heard.clone());
            }
            Command::Close(id) => {
                let names = NSArray::from_retained_slice(&[NSString::from_str(&named(launch, id))]);
                center.removePendingNotificationRequestsWithIdentifiers(&names);
                center.removeDeliveredNotificationsWithIdentifiers(&names);
            }
        });
    }
}

fn show(center: &UNUserNotificationCenter, launch: u32, id: u64, notice: &Notice, heard: Heard) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&notice.title));
    content.setBody(&NSString::from_str(&notice.body));
    let sound = match &notice.sound {
        Sound::Silent => None,
        Sound::System => Some(UNNotificationSound::defaultSound()),
        Sound::Named(name) => Some(UNNotificationSound::soundNamed(&NSString::from_str(name))),
    };
    content.setSound(sound.as_deref());
    // No trigger: shown now.
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&named(launch, id)),
        &content,
        None,
    );
    let became = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: an NSError while the block runs, or null.
        heard(match unsafe { error.as_ref() } {
            None => NoticeEvent::Shown(id),
            Some(error) => NoticeEvent::Failed(id, error.localizedDescription().to_string()),
        });
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&became));
}

struct Hearing {
    launch: u32,
    heard: Heard,
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Hearing]
    struct Hears;

    unsafe impl NSObjectProtocol for Hears {}

    unsafe impl UNUserNotificationCenterDelegate for Hears {
        /// A notification clicked, on whichever thread the centre says it.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            let name = response.notification().request().identifier().to_string();
            if let Some(id) = id_in(self.ivars().launch, &name) {
                (self.ivars().heard)(NoticeEvent::Clicked(id));
            }
            done.call(());
        }

        /// Shown though Althar is in front, with its sound.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn in_front(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            shown: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            shown.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }
    }
);

impl Hears {
    fn new(launch: u32, heard: Heard) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Hearing { launch, heard });
        // SAFETY: NSObject's own initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_own_launchs_notifications_and_shows_none_outside_an_app() {
        assert_eq!(id_in(41, &named(41, 7)), Some(7));
        assert_eq!(id_in(41, &named(4, 7)), None);
        assert_eq!(id_in(41, "another's"), None);
        assert!(!Banners::start(Arc::new(|_| {})).supported());
    }
}
