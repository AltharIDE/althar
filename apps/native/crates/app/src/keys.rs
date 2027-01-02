//! A workspace's keys, as the app keeps them (`althar_shell::workspaces::credentials`): sealed with the system's
//! keyring, which may ask the person to unlock it, so every ask is answered on a thread of its own, in order, never the
//! window's. What signs comes back as the key itself, to sign on whichever thread connects; a key forgotten a moment
//! ago is put back by the thread that holds what it had (Undo).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use althar_client::elsewhere::ports::{Keys, OwnerKey, PendingKey, Restore, Signer};
use althar_contract::transport::device::DeviceKey;
use althar_shell::system::sealing::{Failure, Keyring, system_keyring};
use althar_shell::workspaces::credentials::{ConnectionKeys, OwnerOffer, Protect};
use althar_shell::workspaces::owner::OwnerKeys;
use althar_words::words;
use futures_lite::future::BoxedLocal;

/// The keyring, as the keys seal with it.
struct KeyringProtect(RefCell<Box<dyn Keyring>>);

fn said(failure: Failure) -> String {
    let keyring = words().main.app.keyring;
    match failure {
        Failure::NoKeyring(_) => keyring.unlock_to_pair.to_owned(),
        Failure::NoPortalKey(_) => keyring.no_portal_key.to_owned(),
        Failure::Unreadable => keyring.key_unopened.to_owned(),
    }
}

impl Protect for KeyringProtect {
    fn seal(&self, plain: &str) -> Result<Vec<u8>, String> {
        self.0.borrow_mut().seal(plain).map_err(said)
    }

    fn open(&self, sealed: &[u8]) -> Result<String, String> {
        self.0.borrow_mut().open(sealed).map_err(said)
    }

    fn available(&self) -> bool {
        true
    }
}

type Reply<T> = async_channel::Sender<T>;

/// What the thread is asked.
enum Ask {
    Pending {
        hash: String,
        expires_at: i64,
        used: Vec<String>,
        reply: Reply<Result<(String, DeviceKey), String>>,
    },
    Device {
        id: String,
        reply: Reply<Result<DeviceKey, String>>,
    },
    Forget {
        id: String,
        reply: Reply<Result<bool, String>>,
    },
    Restore {
        id: String,
        reply: Reply<Result<(), String>>,
    },
    Owner {
        workspace_id: String,
        reply: Reply<Option<(String, DeviceKey)>>,
    },
    OwnerKey {
        workspace_id: String,
        reply: Reply<Result<OwnerOffer, String>>,
    },
    OwnerTaken {
        workspace_id: String,
        public_key: String,
        device_id: String,
        reply: Reply<Result<(), String>>,
    },
}

/// The owner's keys, asked of the same thread from the one that claims a workspace, which waits.
pub struct OwnerAsks(std::sync::mpsc::Sender<Ask>);

impl OwnerAsks {
    fn ask<T>(&self, make: impl FnOnce(Reply<Result<T, String>>) -> Ask) -> Result<T, String> {
        let (reply, answer) = async_channel::bounded(1);
        self.0.send(make(reply)).map_err(|_| gone())?;
        answer.recv_blocking().unwrap_or_else(|_| Err(gone()))
    }
}

impl OwnerKeys for OwnerAsks {
    fn owner_key(&self, workspace_id: &str) -> Result<OwnerOffer, String> {
        let workspace_id = workspace_id.to_owned();
        self.ask(|reply| Ask::OwnerKey {
            workspace_id,
            reply,
        })
    }

    fn owner_taken(
        &self,
        workspace_id: &str,
        public_key: &str,
        device_id: &str,
    ) -> Result<(), String> {
        self.ask(|reply| Ask::OwnerTaken {
            workspace_id: workspace_id.to_owned(),
            public_key: public_key.to_owned(),
            device_id: device_id.to_owned(),
            reply,
        })
    }
}

/// The keys, kept on a thread of their own.
pub struct ThreadedKeys {
    asks: std::sync::mpsc::Sender<Ask>,
}

fn gone() -> String {
    words()
        .main
        .app
        .workspace_connections
        .could_not_start
        .to_owned()
}

impl ThreadedKeys {
    /// The keys of the profile, sealed with the keyring of the window's folder.
    pub fn start(profile: PathBuf, window: PathBuf) -> ThreadedKeys {
        let (asks, heard) = std::sync::mpsc::channel::<Ask>();
        let started = std::thread::Builder::new()
            .name("althar-workspace-keys".into())
            .spawn(move || {
                let protect = Rc::new(KeyringProtect(RefCell::new(system_keyring(&window))));
                let keys = ConnectionKeys::new(&profile, protect);
                let mut forgotten: HashMap<String, Restore> = HashMap::new();
                while let Ok(ask) = heard.recv() {
                    match ask {
                        Ask::Pending {
                            hash,
                            expires_at,
                            used,
                            reply,
                        } => {
                            let _ = reply.try_send(keys.pending_key(&hash, expires_at, &used));
                        }
                        Ask::Device { id, reply } => {
                            let _ = reply.try_send(keys.load(&id));
                        }
                        Ask::Forget { id, reply } => {
                            let answer = keys.forget_key(&id).map(|restore| match restore {
                                Some(restore) => {
                                    forgotten.insert(id, restore);
                                    true
                                }
                                None => false,
                            });
                            let _ = reply.try_send(answer);
                        }
                        Ask::Restore { id, reply } => {
                            let answer = match forgotten.remove(&id) {
                                Some(restore) => futures_lite::future::block_on(restore()),
                                None => Ok(()),
                            };
                            let _ = reply.try_send(answer);
                        }
                        Ask::Owner {
                            workspace_id,
                            reply,
                        } => {
                            let _ =
                                reply.try_send(keys.signing_owner(&workspace_id).ok().flatten());
                        }
                        Ask::OwnerKey {
                            workspace_id,
                            reply,
                        } => {
                            let _ = reply.try_send(keys.owner_key(&workspace_id));
                        }
                        Ask::OwnerTaken {
                            workspace_id,
                            public_key,
                            device_id,
                            reply,
                        } => {
                            let taken = keys.owner_taken(&workspace_id, &public_key, &device_id);
                            let _ = reply.try_send(taken);
                        }
                    }
                }
            });
        if let Err(error) = started {
            eprintln!("the workspaces' keys have no thread: {error}");
        }
        ThreadedKeys { asks }
    }

    /// The owner's keys, for claiming a workspace from another thread.
    pub fn owners(&self) -> OwnerAsks {
        OwnerAsks(self.asks.clone())
    }

    /// Asks the thread, and waits for its answer without holding the thread that asks.
    fn ask<T: 'static>(&self, make: impl FnOnce(Reply<T>) -> Ask, otherwise: T) -> BoxedLocal<T> {
        let (reply, answer) = async_channel::bounded(1);
        let sent = self.asks.send(make(reply)).is_ok();
        Box::pin(async move {
            if !sent {
                return otherwise;
            }
            answer.recv().await.unwrap_or(otherwise)
        })
    }
}

impl Keys for ThreadedKeys {
    fn pending(
        &self,
        hash: &str,
        expires_at: i64,
        used: Vec<String>,
    ) -> BoxedLocal<Result<PendingKey, String>> {
        let hash = hash.to_owned();
        let asked = self.ask(
            |reply| Ask::Pending {
                hash,
                expires_at,
                used,
                reply,
            },
            Err(gone()),
        );
        Box::pin(async move {
            let (id, key) = asked.await?;
            Ok(PendingKey {
                id,
                public_key: key.public_key.clone(),
                signer: Rc::new(key) as Signer,
            })
        })
    }

    fn device(&self, id: &str) -> BoxedLocal<Result<Signer, String>> {
        let id = id.to_owned();
        let asked = self.ask(|reply| Ask::Device { id, reply }, Err(gone()));
        Box::pin(async move { asked.await.map(|key| Rc::new(key) as Signer) })
    }

    fn forget(&self, id: &str) -> BoxedLocal<Result<Option<Restore>, String>> {
        let owned = id.to_owned();
        let asked = self.ask(
            |reply| Ask::Forget {
                id: owned.clone(),
                reply,
            },
            Err(gone()),
        );
        let asks = self.asks.clone();
        Box::pin(async move {
            if !asked.await? {
                return Ok(None);
            }
            let restore: Restore = Box::new(move || {
                let (reply, answer) = async_channel::bounded(1);
                let sent = asks.send(Ask::Restore { id: owned, reply }).is_ok();
                Box::pin(async move {
                    if !sent {
                        return Err(gone());
                    }
                    answer.recv().await.unwrap_or_else(|_| Err(gone()))
                })
            });
            Ok(Some(restore))
        })
    }

    fn owner(&self, workspace_id: &str) -> BoxedLocal<Option<OwnerKey>> {
        let workspace_id = workspace_id.to_owned();
        let asked = self.ask(
            |reply| Ask::Owner {
                workspace_id,
                reply,
            },
            None,
        );
        Box::pin(async move {
            asked.await.map(|(device_id, key)| OwnerKey {
                device_id,
                signer: Rc::new(key) as Signer,
            })
        })
    }
}
