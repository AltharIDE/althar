//! What was said on a task's pull request since it was looked at last (`pollThrough`'s reviews and comments, packages/
//! runtime/src/workflow/changes/listening.ts): whose words each is, shown in its thread once, and which of them its lead
//! hears, as asked of it or with its next turn.

use althar_connectors::model::{Activity, Comment, Person, Review, Verdict};
use althar_kit::js::trim;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::said_words::{
    ANSWER_HINT, Said, bot_findings_for_lead, comment_for_lead, review_for_lead,
};
use althar_rt_place::policy::bots::{bot_login, reviewer_bot, trusts};
use althar_rt_store::items::Content;
use althar_rt_store::{ActError, content};

use super::checks::Part;
use super::heard::{Heard, News, hear, hear_anew};
use super::look::Look;
use super::others::{Agent, agent_of, asked_in, asks_kept, spoken_bots};
use super::records::{Link, json_of};
use super::voices::{Spoke, Voice, replies_of, voice_of};
use crate::failed::Failed;

/// Something said, as its host gave it.
#[derive(Clone, Debug)]
enum Word {
    Review(Review),
    Comment(Comment),
}

impl Word {
    fn said(&self) -> Said<'_> {
        match self {
            Self::Review(review) => Said::Review(review),
            Self::Comment(comment) => Said::Comment(comment),
        }
    }

    fn author(&self) -> &Person {
        match self {
            Self::Review(review) => &review.author,
            Self::Comment(comment) => &comment.author,
        }
    }

    fn body(&self) -> &str {
        match self {
            Self::Review(review) => &review.body,
            Self::Comment(comment) => &comment.body,
        }
    }

    fn spoke(&self) -> Spoke<'_> {
        let (id, member) = match self {
            Self::Review(review) => (&review.id, review.member),
            Self::Comment(comment) => (&comment.id, comment.member),
        };
        Spoke {
            id,
            author: self.author(),
            member,
            body: self.body(),
        }
    }

    /// What says which it is, as it is kept.
    fn key(&self) -> String {
        match self {
            Self::Review(review) => format!("review:{}", review.id),
            Self::Comment(comment) => format!("comment:{}", comment.id),
        }
    }

    fn approves(&self) -> bool {
        matches!(self, Self::Review(review) if review.verdict == Verdict::Approved)
    }

    /// As its lead is told it.
    fn for_lead(&self, name: &str) -> String {
        match self {
            Self::Review(review) => review_for_lead(review, name),
            Self::Comment(comment) => comment_for_lead(comment, name),
        }
    }
}

/// One thing said, with whose words it is and the bot it asks, where it asks one.
#[derive(Clone, Debug)]
struct Spoken {
    word: Word,
    voice: Voice,
    asks: Option<Agent>,
}

/// All that was said since the last look.
pub(super) struct Speaking {
    pub said: AllSaid,
    /// The bots just asked, of what no look had heard yet.
    pub asked_now: Vec<Agent>,
}

/// What was said, in the order it is heard: its reviews, then its comments.
#[derive(Clone, Debug, Default)]
pub(super) struct AllSaid(Vec<Spoken>);

/// What a lead is told of a look, and how.
#[derive(Clone, Debug, Default)]
pub(super) struct ForLead {
    /// Told now, in a turn of its own.
    pub parts: Vec<Part>,
    /// Told with its next turn, rather than starting one: what needs nothing of it now.
    pub notes: Vec<String>,
    /// Only new words from the person, members or a trusted bot, or a queue return, wake a stopped lead. Approvals, other
    /// bots, outsiders and state or check updates alone leave a merged task asleep.
    pub addressed: bool,
    pub happened: bool,
}

impl ForLead {
    pub fn tell(&mut self, text: String) {
        self.parts.push(Part::said(text));
    }
}

/// How a bot that spoke is heard (code-hosts § Review and triage bots).
struct Bot {
    login: String,
    name: String,
    /// Its words go to the lead as findings.
    trusted: bool,
    /// The first an agent Althar recognises as a reviewer said here, untrusted: the thread says once that it spoke, with a
    /// way to trust it, where it is suggested in the project's settings too. Any other bot stays quiet.
    first: bool,
}

impl Look<'_> {
    /// Whose words each is, and which of them ask a bot, mentioning it: those are for that bot, not Althar's lead. Each bot
    /// that spoke is kept, so a mention of it in a later look is heard as asking it too.
    pub(super) async fn speaking(
        &self,
        activity: Activity,
        account_id: &str,
    ) -> Result<Speaking, Failed> {
        let id = self.link.id.clone();
        let replies = self
            .read(move |connection| replies_of(connection, &id))
            .await?;
        let reviews = activity.reviews.into_iter().map(Word::Review);
        let comments = activity.comments.into_iter().map(Word::Comment);
        let mut said: Vec<Spoken> = Vec::new();
        for word in reviews.chain(comments) {
            said.push(Spoken {
                voice: voice_of(word.spoke(), account_id, &replies),
                word,
                asks: None,
            });
        }
        // The last one said by each, in the order they first spoke.
        let mut bots: Vec<(String, Agent)> = Vec::new();
        for author in said
            .iter()
            .map(|one| one.word.author())
            .filter(|one| one.bot)
        {
            let (login, agent) = (
                bot_login(&author.login),
                agent_of(&author.login, author.name.as_deref()),
            );
            match bots.iter_mut().find(|(known, _)| *known == login) {
                Some((_, known)) => *known = agent,
                None => bots.push((login, agent)),
            }
        }
        for (login, agent) in bots {
            let payload = fields! { "login" => agent.login, "name" => agent.name };
            self.hear("bot_heard", format!("heard:{login}"), payload, None)
                .await?;
        }
        let may_ask = |one: &Spoken| matches!(one.voice, Voice::Person | Voice::Member);
        let mut asked_now = Vec::new();
        if said.iter().any(may_ask) {
            let id = self.link.id.clone();
            let mut bots = self
                .read(move |connection| spoken_bots(connection, &id))
                .await?;
            bots.extend(self.pushers().await?);
            let id = self.link.id.clone();
            let known = self
                .read(move |connection| asks_kept(connection, &id))
                .await?;
            for one in said.iter_mut().filter(|one| may_ask(one)) {
                one.asks = asked_in(self.host.hosting(), one.word.body(), &bots);
                if let Some(ask) = &one.asks
                    && !known.contains(&format!("asked:{}", one.word.key()))
                {
                    asked_now.push(ask.clone());
                }
            }
        }
        Ok(Speaking {
            said: AllSaid(said),
            asked_now,
        })
    }
}

/// Where what was said is kept and shown.
pub(super) struct Hearing<'a, 'w> {
    pub writing: &'a Writing<'w>,
    pub system_id: &'a str,
    pub link: &'a Link,
    /// The pull request, as a line names it, and its head.
    pub name: &'a str,
    pub head: Option<&'a str>,
    /// The bots the project trusts.
    pub trusted: &'a [String],
    /// Whether it is open still.
    pub open: bool,
}

impl Hearing<'_, '_> {
    fn bot_of(&self, author: &Person) -> Result<Bot, ActError> {
        let login = trim(&author.login).to_lowercase();
        let recognised = reviewer_bot(&login);
        let first = match &recognised {
            Some(name) => {
                let payload = fields! { "login" => login.as_str(), "name" => name.as_str() };
                let spoke = Heard::new("bot_spoke", format!("bot:{login}"), payload);
                hear(self.writing, self.system_id, self.link, &spoke, None)?
            }
            None => false,
        };
        Ok(Bot {
            trusted: trusts(self.trusted, &login),
            name: recognised.unwrap_or_else(|| author.login.clone()),
            login,
            first,
        })
    }

    /// Keeps and shows what was said, each thing once, and gives what of it the lead hears.
    pub fn hear_all(&self, said: &AllSaid, lead: &mut ForLead) -> Result<(), ActError> {
        // What each bot the project trusts said that its lead hears, by its account, as findings framed as data.
        let mut findings: Vec<(Bot, Vec<Said<'_>>)> = Vec::new();
        for one in &said.0 {
            if one.voice == Voice::Althar {
                continue;
            }
            let bot = match one.voice {
                Voice::Bot => Some(self.bot_of(one.word.author())?),
                _ => None,
            };
            let trusted = bot.as_ref().is_some_and(|bot| bot.trusted);
            let spoke = bot.as_ref().is_none_or(|bot| bot.trusted || bot.first);
            // A bot the project doesn't trust stays quiet; one Althar recognises as a reviewer is shown once, to be trusted.
            if matches!(one.word, Word::Comment(_)) && !spoke {
                continue;
            }
            // A trusted bot's bare approval asks nothing: it isn't passed on, and its card doesn't say it was.
            let passes = trusted && !(one.word.approves() && trim(one.word.body()).is_empty());
            let shown = bot
                .as_ref()
                .filter(|bot| passes || (!bot.trusted && bot.first));
            let known = hear_anew(
                self.writing,
                self.system_id,
                self.link,
                &self.kept(&one.word),
                Some(self.arrival(one, shown)),
            )?;
            if known == News::Old {
                continue;
            }
            lead.happened = true;
            self.for_lead(one, lead)?;
            if let Some(bot) = bot.filter(|_| passes) {
                match findings
                    .iter_mut()
                    .find(|(known, _)| known.login == bot.login)
                {
                    Some((_, said)) => said.push(one.word.said()),
                    None => findings.push((bot, vec![one.word.said()])),
                }
            }
        }
        if lead.parts.iter().any(|part| !part.of_checks) {
            lead.tell(ANSWER_HINT.to_owned());
        }
        // A trusted bot's findings come after the hint for what people said: they are weighed, not answered as asked.
        for (bot, said) in findings {
            lead.addressed |= self.open;
            lead.tell(bot_findings_for_lead(&bot.name, self.name, &said));
        }
        Ok(())
    }

    /// What asks a bot is kept as heard, in order after the checks, so a failure since sees someone asked another agent; the
    /// lead reads it with its next turn, and it starts none.
    fn for_lead(&self, one: &Spoken, lead: &mut ForLead) -> Result<(), ActError> {
        let asked = one.asks.as_ref();
        if let Some(ask) = asked {
            let payload = fields! { "login" => ask.login.as_str(), "name" => ask.name.as_str() };
            let asks = Heard::new("bot_asked", format!("asked:{}", one.word.key()), payload);
            hear(self.writing, self.system_id, self.link, &asks, None)?;
        }
        if one.word.approves() {
            return Ok(());
        }
        if asked.is_some() {
            lead.notes.push(one.word.for_lead(self.name));
        } else if matches!(one.voice, Voice::Person | Voice::Member) {
            lead.addressed = true;
            lead.tell(one.word.for_lead(self.name));
        }
        Ok(())
    }

    fn kept(&self, word: &Word) -> Heard {
        let author = word.author().login.as_str();
        match word {
            Word::Review(review) => {
                let payload = fields! {
                    "author" => author,
                    "verdict" => json_of(&review.verdict),
                    "sha" => self.head,
                };
                Heard::new("review", word.key(), payload)
            }
            Word::Comment(_) => Heard::new("comment", word.key(), fields! { "author" => author }),
        }
    }

    fn arrival(&self, one: &Spoken, bot: Option<&Bot>) -> Content {
        let source = self.link.product.as_str();
        let outsider = one.voice == Voice::Outsider;
        let bot = bot.map(|bot| {
            fields! {
                "login" => bot.login.as_str(),
                "name" => bot.name.as_str(),
                "trusted" => bot.trusted,
            }
        });
        match &one.word {
            Word::Review(review) => content!(Arrival;
                "source" => source,
                "kind" => "review",
                "from" => review.author.login.as_str(),
                "verdict" => json_of(&review.verdict),
                "where" => self.name,
                "text" => review.body.as_str(),
                "url" => json_of(&review.url),
                "outsider" => outsider,
                "bot" if bot,
            ),
            Word::Comment(comment) => content!(Arrival;
                "source" => source,
                "kind" => "comment",
                "from" => comment.author.login.as_str(),
                "where" => self.name,
                "text" => comment.body.as_str(),
                "path" => comment.path.clone(),
                "line" => json_of(&comment.line),
                "url" => json_of(&comment.url),
                "outsider" => outsider,
                "bot" if bot,
            ),
        }
    }
}
