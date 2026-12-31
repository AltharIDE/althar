//! The account itself, signed in: who the person is, the ways they sign in, where they are signed in, and deleting it; each a
//! call to the cloud on this computer's session.

use althar_kit::js::encode_uri_component;
use althar_wire::generated::{
    CloudAccount as Shown, CloudEnded, CloudEndedWhy, CloudPasskey, CloudPerson,
    CloudPersonDeletion, CloudPlace, CloudPlaceVia, CloudProvider, CloudSignInMethod,
    CloudSignInWays, CloudSignInWaysProvider, CloudSignInWaysProviderProvider,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use reqwest::Method;
use serde_json::{Value, json};

use super::asking::{Answer, Body, NotDone, Sent};
use super::said::{Avatar, ConfirmOptions, Deletion, EndedWhy, Me, Methods, Place, read, read_all};
use super::{Call, CloudAccount, CloudRefusal, Done, ENDED, Held, SESSION, Why};

/// The cloud's reasons for refusing a change to the account, as the window says them.
fn refused(reason: &str) -> Why {
    match reason {
        "malformed_name" => Why::NameMalformed,
        "malformed_handle" => Why::HandleMalformed,
        "handle_taken" => Why::HandleTaken,
        "not_an_image" => Why::PictureUnreadable,
        "image_too_large" | "status_413" => Why::PictureTooLarge,
        "confirm_it_is_you" => Why::Confirm,
        // With no passkey to confirm by, a sign-in from the last ten minutes is the proof.
        "sign_in_again" | "add_a_passkey" => Why::SignInAgain,
        "sole_owner" => Why::SoleOwner,
        "not_found" => Why::Gone,
        _ => Why::Refused,
    }
}

fn provider(named: &str) -> Option<CloudSignInWaysProviderProvider> {
    use CloudSignInWaysProviderProvider as Provider;
    match named {
        "github" => Some(Provider::Github),
        "google" => Some(Provider::Google),
        "apple" => Some(Provider::Apple),
        _ => None,
    }
}

fn method(named: &str) -> Option<CloudSignInMethod> {
    match named {
        "passkey" => Some(CloudSignInMethod::Passkey),
        "email_code" => Some(CloudSignInMethod::EmailCode),
        "github" => Some(CloudSignInMethod::Github),
        "google" => Some(CloudSignInMethod::Google),
        "apple" => Some(CloudSignInMethod::Apple),
        _ => None,
    }
}

/// What the cloud took a call with, as its shape: as good as unreached where it isn't one.
fn decoded<T>(read: Option<T>) -> Done<T> {
    read.ok_or_else(|| Why::Unreachable.into())
}

impl CloudAccount {
    /// Refused as signed out while accounts are off: nobody is signed in here as far as the window can tell.
    fn allowed(&self) -> Done<()> {
        match self.is_on() {
            true => Ok(()),
            false => Err(Why::SignedOut.into()),
        }
    }

    pub(super) fn person_of(&self, me: &Me) -> CloudPerson {
        let avatar = me.avatar.as_ref().and_then(Option::as_ref);
        let standing = self.standing();
        let picture = standing.picture.as_ref();
        let picture = picture.filter(|(id, _)| Some(id) == avatar);
        let deletion = me.deletion.clone().flatten();
        CloudPerson {
            id: me.id.clone(),
            name: me.name.clone(),
            email: me.email.clone().flatten().unwrap_or_default(),
            handle: me.handle.clone().flatten(),
            picture: picture.map(|(_, picture)| picture.clone()),
            deletion: deletion.map(|deletion| CloudPersonDeletion {
                due_at: deletion.due_at,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The picture behind an id, fetched once: the cloud serves it to anyone, as it is the person's public face. Whether it is new.
    pub(super) async fn fetch_picture(&self, avatar: Option<&Option<String>>) -> bool {
        let Some(avatar) = avatar.and_then(Option::as_ref) else {
            return false;
        };
        let had = |(id, _): &(String, String)| id == avatar;
        if self.standing().picture.as_ref().is_some_and(had) || !self.is_on() {
            return false;
        }
        let sent = Sent {
            method: Method::GET,
            url: format!(
                "{}/api/avatars/{}",
                self.0.origin,
                encode_uri_component(avatar)
            ),
            accepts: "*/*",
            body: Body::None,
            token: None,
        };
        let Some(got) = (self.0.parts.asks)(sent).await else {
            return false;
        };
        let kind = got
            .content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        if !(200..300).contains(&got.status) || !kind.starts_with("image/") {
            return false;
        }
        let picture = format!("data:{kind};base64,{}", STANDARD.encode(&got.body));
        self.standing().picture = Some((avatar.clone(), picture));
        true
    }

    /// Who is signed in, as kept: no call to the cloud. Signed out without choosing to, why.
    pub async fn account(&self) -> Shown {
        if !self.is_on() {
            return Shown::default();
        }
        let session = self.kept().await;
        let ended = match session {
            Some(_) => None,
            None => self.kept_ended().await,
        };
        Shown {
            person: session.map(|session| self.person_of(&session.person)),
            ended: ended.map(|ended| CloudEnded {
                why: match ended.why {
                    EndedWhy::Elsewhere => CloudEndedWhy::Elsewhere,
                    EndedWhy::RanOut => CloudEndedWhy::RanOut,
                },
                person: self.person_of(&ended.person),
                at: ended.at,
                aside: ended.aside,
                extra: Default::default(),
            }),
            ..Default::default()
        }
    }

    /// Puts the window's line about a sign-in that ended aside.
    pub async fn put_ending_aside(&self) {
        if !self.is_on() {
            return;
        }
        {
            let _one = self.0.keeping.lock().await;
            if let Some(mut ended) = self.kept_ended().await
                && !ended.aside
            {
                ended.aside = true;
                // Not kept, the line is there again as the window next asks.
                drop(self.keep(ENDED, &ended).await);
            }
        }
        self.tell();
    }

    /// A call on the session (`at`, where the caller holds one already), as the cloud answered it, and the session it answered on.
    /// Turned down, the token is renewed and it is asked again; a session that ended meanwhile signs this computer out, where it
    /// is still the one kept. It fails only where nobody is signed in any more, another account is, or the session couldn't be
    /// renewed.
    async fn on_session(&self, path: &str, call: Call, at: Option<Held>) -> Done<(Answer, Held)> {
        let mut held = self.fresh(false, at).await?;
        let token = |held: &Held| held.session.access_token.clone();
        let mut answer = self.ask(path, call.clone(), Some(&token(&held))).await;
        let turned_down = |answer: &Answer| {
            let refused = answer.as_ref().err();
            refused.is_some_and(|refused| refused.status == Some(401))
        };
        // Turned down: the session may have ended meanwhile, which renewing it says.
        if turned_down(&answer) {
            held = self.fresh(true, Some(held)).await?;
            answer = self.ask(path, call, Some(&token(&held))).await;
        }
        let has_ended = |refused: &NotDone| refused.reason.as_deref() == Some("session_ended");
        if turned_down(&answer) || answer.as_ref().is_err_and(has_ended) {
            self.ended_elsewhere(&held).await;
            return Err(Why::SignedOut.into());
        }
        Ok((answer, held))
    }

    /// A call about the person's account, on the session: what the cloud answered and the session it answered on, or why it
    /// refused, as the window says it.
    async fn authed(&self, path: &str, call: Call, at: Option<Held>) -> Done<(Value, Held)> {
        let (answer, held) = self.on_session(path, call, at).await?;
        match answer {
            Ok(body) => Ok((body, held)),
            Err(NotDone { status, .. }) if status.is_none_or(|status| status >= 500) => {
                Err(Why::Unreachable.into())
            }
            Err(NotDone { reason, .. }) => {
                // A picture the cloud can't read, where it gives no reason of its own.
                let unread = path == "/me/avatar" && reason.as_deref() == Some("status_422");
                Err(match unread {
                    true => Why::PictureUnreadable,
                    false => refused(&reason.unwrap_or_default()),
                }
                .into())
            }
        }
    }

    /// For the rest of the runtime, as the relay's keys and passes: a call to the cloud's API on this computer's session, its token
    /// renewed as these calls' are. `signed_out` where nobody is signed in or the session ended, which signs this computer out;
    /// no reason where the cloud couldn't be reached.
    pub async fn authorized(&self, path: &str, method: Method, body: Option<Value>) -> Answer {
        let signed_out = || NotDone {
            reason: Some("signed_out".to_owned()),
            status: None,
        };
        if !self.is_on() {
            return Err(signed_out());
        }
        let call = Call {
            method,
            body: body.map_or(Body::None, Body::Json),
        };
        match self.on_session(path, call, None).await {
            Ok((answer, _)) => answer,
            // Signed out, or signed in to another account since it was asked: the session it was asked on ended.
            Err(refusal) if matches!(refusal.why, Why::SignedOut | Why::AnotherAccount) => {
                Err(signed_out())
            }
            Err(_) => Err(NotDone::default()),
        }
    }

    /// The session kept now, for a change that can't be taken back: none, where it isn't the account it was asked of.
    async fn holding(&self, account: Option<&str>) -> Done<Held> {
        let held = self.fresh(false, None).await?;
        if account.is_some() && held.session.person.id.as_deref() != account {
            return Err(Why::AnotherAccount.into());
        }
        Ok(held)
    }

    /// Who is signed in, changed as the cloud now says on the session it answered on (`on`), and kept: who is kept now. Another
    /// session kept since, or, for a read begun at `since`, a change written since, and what is kept stays.
    async fn keep_person(
        &self,
        on: &Held,
        since: Option<u64>,
        change: impl FnOnce(&Me) -> Me,
    ) -> Done<Me> {
        let _one = self.0.keeping.lock().await;
        let mut session = self.kept().await.ok_or(Why::SignedOut)?;
        let stays = {
            let standing = self.standing();
            // Accounts turned off while the cloud answered: what it said isn't kept.
            !self.is_on()
                || on.era != standing.era
                || since.is_some_and(|since| since != standing.changes)
        };
        if stays {
            return Ok(session.person);
        }
        session.person = change(&session.person);
        let kept = self.keep(SESSION, &session).await;
        kept.map_err(|_| CloudRefusal::from(Why::Refused))?;
        self.standing().changes += 1;
        Ok(session.person)
    }

    /// Who is signed in, read again where anyone is, with their picture: the window told where anything changed.
    pub(super) async fn refresh(&self) {
        if self.is_on() && self.kept().await.is_some() {
            // Unreached, it is read again in a quarter of an hour; ended, it was said as it was found.
            drop(self.read_me().await);
        }
    }

    async fn read_me(&self) -> Done<()> {
        let since = self.standing().changes;
        let (body, held) = self.authed("/me", Call::of(Method::GET), None).await?;
        let me: Me = decoded(read(&body))?;
        let person = self.keep_person(&held, Some(since), |_| me).await?;
        let new_picture = self.fetch_picture(person.avatar.as_ref()).await;
        if new_picture || held.session.person != person {
            self.tell();
        }
        Ok(())
    }

    /// Changes the person's name, handle or both.
    pub async fn change_profile(
        &self,
        name: Option<&str>,
        handle: Option<&str>,
    ) -> Done<CloudPerson> {
        self.allowed()?;
        let given = [("name", name), ("handle", handle)];
        let given = given
            .into_iter()
            .filter_map(|(of, to)| Some((of.to_owned(), json!(to?))));
        let call = Call::json(Method::PATCH, Value::Object(given.collect()));
        let (body, held) =
            (self.authed("/me", call, None).await).map_err(|refusal| CloudRefusal {
                handle: handle
                    .filter(|_| refusal.why == Why::HandleTaken)
                    .map(|handle| althar_kit::js::trim(handle).to_lowercase()),
                ..refusal
            })?;
        let me: Me = decoded(read(&body))?;
        // The cloud's answer is the profile alone: a deletion asked for stays as kept.
        let changed = |was: &Me| Me {
            deletion: Some(was.deletion.clone().flatten()),
            ..me
        };
        let person = self.keep_person(&held, None, changed).await?;
        self.tell();
        Ok(self.person_of(&person))
    }

    /// Makes a picture the person's.
    pub async fn set_picture(&self, bytes: Vec<u8>) -> Done<CloudPerson> {
        self.allowed()?;
        let call = Call {
            method: Method::PUT,
            body: Body::Bytes(bytes),
        };
        let (body, held) = self.authed("/me/avatar", call, None).await?;
        let Avatar { avatar } = decoded(read(&body))?;
        let avatar = Some(Some(avatar));
        self.fetch_picture(avatar.as_ref()).await;
        self.pictured(&held, avatar).await
    }

    /// Takes the person's picture away.
    pub async fn remove_picture(&self) -> Done<CloudPerson> {
        self.allowed()?;
        let call = Call::of(Method::DELETE);
        let (_, held) = self.authed("/me/avatar", call, None).await?;
        self.pictured(&held, Some(None)).await
    }

    async fn pictured(&self, held: &Held, avatar: super::said::Maybe<String>) -> Done<CloudPerson> {
        let changed = |was: &Me| Me {
            avatar,
            ..was.clone()
        };
        let person = self.keep_person(held, None, changed).await?;
        self.tell();
        Ok(self.person_of(&person))
    }

    /// The ways the person signs in.
    pub async fn ways(&self) -> Done<CloudSignInWays> {
        self.allowed()?;
        let call = Call::of(Method::GET);
        let (body, _) = self.authed("/me/sign-in-methods", call, None).await?;
        let methods: Methods = decoded(read(&body))?;
        let passkeys = methods.passkeys.into_iter().map(|passkey| CloudPasskey {
            id: passkey.credential_id,
            name: passkey.name,
            added_at: passkey.created_at,
            last_used_at: passkey.last_used_at,
            ..Default::default()
        });
        // An account elsewhere this release has no name for isn't listed: it can't be unlinked from here.
        let providers = methods.providers.into_iter().filter_map(|linked| {
            Some(CloudSignInWaysProvider {
                provider: provider(&linked.provider)?,
                linked_at: linked.linked_at,
                extra: Default::default(),
            })
        });
        Ok(CloudSignInWays {
            email: methods.email,
            passkeys: passkeys.collect(),
            providers: providers.collect(),
            add_passkey: format!("{}/passkeys/new", self.0.origin),
            ..Default::default()
        })
    }

    /// Takes a passkey away, of the account it was asked of.
    pub async fn remove_passkey(&self, passkey_id: &str, account: Option<&str>) -> Done<()> {
        let path = format!("/me/passkeys/{}", encode_uri_component(passkey_id));
        self.taken_away(&path, account).await
    }

    /// Unlinks a sign-in elsewhere, of the account it was asked of.
    pub async fn unlink_provider(
        &self,
        provider: CloudProvider,
        account: Option<&str>,
    ) -> Done<()> {
        let path = format!("/me/providers/{}", provider.as_str());
        self.taken_away(&path, account).await
    }

    async fn taken_away(&self, path: &str, account: Option<&str>) -> Done<()> {
        self.allowed()?;
        let held = self.holding(account).await?;
        let call = Call::of(Method::DELETE);
        self.authed(path, call, Some(held)).await.map(drop)
    }

    /// Where the person is signed in.
    pub async fn places(&self) -> Done<Vec<CloudPlace>> {
        self.allowed()?;
        let call = Call::of(Method::GET);
        let (body, _) = self.authed("/me/sessions", call, None).await?;
        let places: Vec<Place> = decoded(read_all(&body))?;
        let places = places.into_iter().map(|place| CloudPlace {
            id: place.id,
            via: match (place.via.as_str(), &place.device) {
                ("app", _) => CloudPlaceVia::App,
                ("browser", _) | (_, None) => CloudPlaceVia::Browser,
                (_, Some(_)) => CloudPlaceVia::App,
            },
            device: place.device,
            method: method(&place.method),
            signed_in_at: place.signed_in_at,
            last_seen_at: place.last_seen_at,
            here: place.current,
            extra: Default::default(),
        });
        Ok(places.collect())
    }

    /// Ends a sign-in elsewhere, or this computer's.
    pub async fn end_place(&self, place_id: &str) -> Done<()> {
        self.allowed()?;
        let here = self.kept().await.and_then(|session| session.session_id);
        if here.as_deref() == Some(place_id) {
            self.sign_out().await;
            return Ok(());
        }
        let path = format!("/me/sessions/{}", encode_uri_component(place_id));
        match self.authed(&path, Call::of(Method::DELETE), None).await {
            // One already ended is as asked.
            Err(refusal) if refusal.why == Why::Gone => Ok(()),
            ended => ended.map(drop),
        }
    }

    /// Opens the page where the person proves it is them with a passkey: the page.
    pub async fn confirm(&self) -> Done<String> {
        self.allowed()?;
        let call = Call::of(Method::POST);
        let (body, _) = self.authed("/me/confirm/options", call, None).await?;
        let ConfirmOptions { url } = decoded(read(&body))?;
        if let Some(open) = &self.0.parts.open_page {
            open(&url);
        }
        Ok(url)
    }

    /// Has the account the person asked it of deleted: when it is.
    pub async fn schedule_deletion(&self, account: Option<&str>) -> Done<String> {
        self.allowed()?;
        let held = self.holding(account).await?;
        let call = Call::of(Method::POST);
        let (body, held) = self.authed("/me/deletion", call, Some(held)).await?;
        let deletion: Deletion = decoded(read(&body))?;
        let due_at = deletion.due_at.clone();
        self.deleting(&held, Some(deletion)).await?;
        Ok(due_at)
    }

    /// Has it kept after all.
    pub async fn cancel_deletion(&self) -> Done<()> {
        self.allowed()?;
        let held = self.fresh(false, None).await?;
        let call = Call::of(Method::DELETE);
        let answered = match self.authed("/me/deletion", call, Some(held.clone())).await {
            Ok((_, on)) => on,
            // Nothing to cancel any more is as asked.
            Err(refusal) if refusal.why == Why::Gone => held,
            Err(refusal) => return Err(refusal),
        };
        self.deleting(&answered, None).await
    }

    async fn deleting(&self, held: &Held, deletion: Option<Deletion>) -> Done<()> {
        let changed = |was: &Me| Me {
            deletion: Some(deletion),
            ..was.clone()
        };
        self.keep_person(held, None, changed).await?;
        self.tell();
        Ok(())
    }
}
