//! KWallet by its own D-Bus calls, where the person starts Althar with `--password-store=kwallet` (or `kwallet5`,
//! `kwallet6`), as Chromium's `KeyStorageKWallet` keeps the app's password there. Otherwise KWallet is asked as the Secret
//! Service it also is ([`SecretService`](super::sealing::SecretService)), which is another place in it.

use zbus::{Connection, Proxy, block_on};

use super::sealing::{APP_NAME, Failure, Passwords, new_password};

const FOLDER: &str = "Chromium Keys";
const ENTRY: &str = "Chromium Safe Storage";
const INTERFACE: &str = "org.kde.KWallet";

/// The wallet's program, which is named by KDE's version.
pub struct KWallet {
    daemon: String,
}

impl KWallet {
    /// The wallet a launch asks for, if it does. The last said counts, as Chromium takes it.
    pub fn asked(args: impl Iterator<Item = String>) -> Option<KWallet> {
        let store = args
            .filter_map(|arg| arg.strip_prefix("--password-store=").map(str::to_owned))
            .last()?;
        let version = store.strip_prefix("kwallet")?;
        matches!(version, "" | "5" | "6").then(|| KWallet {
            daemon: format!("kwalletd{version}"),
        })
    }

    async fn find(&self, bus: &Connection, make: bool) -> Result<Option<String>, Failure> {
        let refused = |error: zbus::Error| Failure::NoKeyring(error.to_string());
        let (name, path) = (
            format!("org.kde.{}", self.daemon),
            format!("/modules/{}", self.daemon),
        );
        let wallet = Proxy::new(bus, name, path, INTERFACE)
            .await
            .map_err(refused)?;
        if !wallet.call("isEnabled", &()).await.map_err(refused)? {
            return Err(Failure::NoKeyring("KWallet is turned off".into()));
        }
        let network: String = wallet.call("networkWallet", &()).await.map_err(refused)?;
        // Asks the person for the wallet's password where it is closed.
        let handle: i32 = wallet
            .call("open", &(network, 0i64, APP_NAME))
            .await
            .map_err(refused)?;
        if handle < 0 {
            return Err(Failure::NoKeyring("KWallet stayed closed".into()));
        }
        let kept = Self::entry(&wallet, handle, make).await.map_err(refused);
        // Chromium lets it go too: the key is kept for the app's life.
        let _ = wallet
            .call_method("close", &(handle, false, APP_NAME))
            .await;
        kept
    }

    async fn entry(wallet: &Proxy<'_>, handle: i32, make: bool) -> zbus::Result<Option<String>> {
        let folder = (handle, FOLDER, APP_NAME);
        let entry = (handle, FOLDER, ENTRY, APP_NAME);
        let has_folder: bool = wallet.call("hasFolder", &folder).await?;
        if has_folder && wallet.call("hasEntry", &entry).await? {
            let password: String = wallet.call("readPassword", &entry).await?;
            if !password.is_empty() {
                return Ok(Some(password));
            }
        }
        if !make {
            return Ok(None);
        }
        let refused = |what: &str| Err(zbus::Error::Failure(format!("KWallet didn't {what}")));
        if !has_folder && !wallet.call("createFolder", &folder).await? {
            return refused("make a folder");
        }
        let password = new_password();
        let kept: i32 = wallet
            .call(
                "writePassword",
                &(handle, FOLDER, ENTRY, &password, APP_NAME),
            )
            .await?;
        if kept != 0 {
            return refused("keep the password");
        }
        Ok(Some(password))
    }
}

impl Passwords for KWallet {
    fn password(&mut self, make: bool) -> Result<Option<String>, Failure> {
        block_on(async {
            let bus = Connection::session()
                .await
                .map_err(|error| Failure::NoKeyring(error.to_string()))?;
            self.find(&bus, make).await
        })
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use zbus::connection::Builder;

    use super::*;
    use crate::system::oscrypt::{LINUX_ROUNDS, key_from, open};

    /// A wallet as kwalletd answers, with what it holds, for `Althar` alone.
    struct Wallet {
        enabled: bool,
        opens: bool,
        folder: bool,
        password: Option<String>,
    }

    #[zbus::interface(name = "org.kde.KWallet")]
    impl Wallet {
        #[zbus(name = "isEnabled")]
        fn is_enabled(&self) -> bool {
            self.enabled
        }
        #[zbus(name = "networkWallet")]
        fn network_wallet(&self) -> &str {
            "kdewallet"
        }
        #[zbus(name = "open")]
        fn open(&self, wallet: &str, _window: i64, app: &str) -> i32 {
            assert_eq!((wallet, app), ("kdewallet", "Althar"));
            if self.opens { 7 } else { -1 }
        }
        #[zbus(name = "hasFolder")]
        fn has_folder(&self, _handle: i32, folder: &str, _app: &str) -> bool {
            assert_eq!(folder, "Chromium Keys");
            self.folder
        }
        #[zbus(name = "createFolder")]
        fn create_folder(&mut self, _handle: i32, _folder: &str, _app: &str) -> bool {
            self.folder = true;
            true
        }
        #[zbus(name = "hasEntry")]
        fn has_entry(&self, _handle: i32, _folder: &str, entry: &str, _app: &str) -> bool {
            assert_eq!(entry, "Chromium Safe Storage");
            self.password.is_some()
        }
        #[zbus(name = "readPassword")]
        fn read_password(&self, _handle: i32, _folder: &str, _entry: &str, _app: &str) -> String {
            self.password.clone().unwrap_or_default()
        }
        #[zbus(name = "writePassword")]
        fn write_password(
            &mut self,
            _handle: i32,
            _folder: &str,
            _entry: &str,
            password: &str,
            _app: &str,
        ) -> i32 {
            assert!(self.folder);
            self.password = Some(password.to_owned());
            0
        }
        #[zbus(name = "close")]
        fn close(&self, _handle: i32, _force: bool, _app: &str) -> i32 {
            0
        }
    }

    /// What is found in it, asked twice: without making one, then making it, then without again.
    fn found(wallet: Wallet) -> [Result<Option<String>, Failure>; 3] {
        let (here, there) = UnixStream::pair().unwrap();
        block_on(async {
            let serving = Builder::unix_stream(there)
                .server(zbus::Guid::generate())
                .p2p()
                .serve_at("/modules/kwalletd6", wallet)
                .build();
            let asking = Builder::unix_stream(here).p2p().build();
            let (_served, bus) = futures_lite::future::try_zip(serving, asking)
                .await
                .unwrap();
            let kwallet = KWallet {
                daemon: "kwalletd6".into(),
            };
            [
                kwallet.find(&bus, false).await,
                kwallet.find(&bus, true).await,
                kwallet.find(&bus, false).await,
            ]
        })
    }

    #[test]
    fn the_password_electron_kept_is_found_and_opens_what_it_sealed() {
        // Both from Electron 44 started with `--password-store=kwallet`.
        let password = "uIE6nwxz2JKK7fgrxquyNg==";
        let sealed = STANDARD.decode("djExIx+Kd2OpntJ925WZUT/ZAg==").unwrap();
        let [kept, again, _] = found(Wallet {
            enabled: true,
            opens: true,
            folder: true,
            password: Some(password.into()),
        });
        assert_eq!(kept, Ok(Some(password.into())));
        assert_eq!(again, kept);
        let key = key_from(password.as_bytes(), LINUX_ROUNDS);
        assert_eq!(open(&key, &sealed), Some(b"a token".to_vec()));
    }

    #[test]
    fn one_is_made_only_to_seal_with_and_a_closed_wallet_is_no_keyring() {
        let wallet = |enabled, opens| Wallet {
            enabled,
            opens,
            folder: false,
            password: None,
        };
        let [none, made, kept] = found(wallet(true, true));
        assert_eq!(none, Ok(None));
        assert!(made.as_ref().unwrap().is_some());
        assert_eq!(kept, made);
        for closed in [wallet(false, true), wallet(true, false)] {
            assert!(matches!(found(closed)[1], Err(Failure::NoKeyring(_))));
        }
    }

    #[test]
    fn it_is_asked_only_where_the_launch_says_so() {
        let asked = |args: &[&str]| {
            KWallet::asked(args.iter().map(|arg| (*arg).to_owned())).map(|one| one.daemon)
        };
        assert_eq!(
            asked(&["althar", "--password-store=kwallet"]),
            Some("kwalletd".into())
        );
        assert_eq!(
            asked(&["--password-store=kwallet5"]),
            Some("kwalletd5".into())
        );
        assert_eq!(asked(&["--password-store=gnome-libsecret"]), None);
        assert_eq!(asked(&["althar", "althar://open"]), None);
    }
}
