//! An issue's fields as agents name them, read against its tracker (packages/runtime/src/connections/issues/fields.ts): what a
//! change to an issue sets, and what one is filed with. Each field is read on its own, so a name the tracker hasn't leaves
//! that field off and says why, and the rest still goes ahead: a change is never all or nothing. What is so already is left
//! off too, and said so. A field the tracker hasn't is said in words of that tracker's.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use althar_connectors::json::Num;
use althar_connectors::model::{
    AddRemove, Assignees, Choice, ChosenField, Issue, IssueChange, IssueField, ParentIssue,
    Priority, Product, StatusCategory, Tracker,
};
use althar_connectors::products::{LinkRef, info_of, parse_link};
use althar_kit::js::{patterns, trim};
use althar_record::json::Json;

patterns! {
    ME = any_case(r"^(me|myself|the person|the user|you)$");
    A_DAY = new(r"^\d{4}-\d{2}-\d{2}$");
    A_NUMBER = new(r"^#?\d+$");
    ITS_PRIORITY = new(r"\s+priority$");
}

/// What an agent asks of an issue's fields, in the tracker's names for things: each left out stays as it is, and none within
/// one takes it off.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub status: Option<String>,
    pub close: bool,
    pub priority: Option<Priority>,
    /// Someone to put on it, by name, login or email, or `me` for the person; none takes everyone off.
    pub assignee: Option<Option<String>>,
    /// People to take off it.
    pub unassign: Vec<String>,
    pub add_labels: Vec<String>,
    pub remove_labels: Vec<String>,
    pub project: Option<Option<String>>,
    pub milestone: Option<Option<String>>,
    pub cycle: Option<Option<String>>,
    /// Another issue on the same tracker, by its key or link.
    pub parent: Option<Option<String>>,
    pub estimate: Option<Option<f64>>,
    pub kind: Option<String>,
    /// The components it is in after, by name, in place of those it had.
    pub components: Option<Vec<String>>,
    /// A day, 2026-11-30.
    pub due: Option<Option<String>>,
    pub title: Option<String>,
    pub description: Option<String>,
}

/// The texts of a field that lists some.
pub fn texts(given: &Json, name: &str) -> Vec<String> {
    let Some(Json::List(all)) = given.get(name) else {
        return Vec::new();
    };
    let text = |one: &Json| match one {
        Json::Text(text) => Some(text.clone()),
        _ => None,
    };
    all.iter().filter_map(text).collect()
}

impl Wanted {
    /// What a tool was asked of an issue's fields; a priority that isn't one is refused, in words.
    pub fn asked(given: &Json) -> Result<Self, String> {
        let text = |name: &str| given.text_of(name).map(str::to_owned);
        let or_none = |name: &str| match given.get(name)? {
            Json::Text(text) => Some(Some(text.clone())),
            Json::Null => Some(None),
            _ => None,
        };
        let priority = match given.text_of("priority") {
            None => None,
            Some(said) => Some(priority_of(said).ok_or_else(|| {
                format!("A priority is one of urgent, high, medium, low or none, not “{said}”.")
            })?),
        };
        Ok(Self {
            status: text("status"),
            close: given.get("close") == Some(&Json::Bool(true)),
            priority,
            assignee: or_none("assignee"),
            unassign: texts(given, "unassign"),
            add_labels: texts(given, "add_labels"),
            remove_labels: texts(given, "remove_labels"),
            project: or_none("project"),
            milestone: or_none("milestone"),
            cycle: or_none("cycle"),
            parent: or_none("parent"),
            estimate: match given.get("estimate") {
                Some(Json::Number(number)) => Some(Some(*number)),
                Some(Json::Null) => Some(None),
                _ => None,
            },
            kind: text("type"),
            components: given.get("components").map(|_| texts(given, "components")),
            due: or_none("due"),
            title: text("title"),
            description: text("description"),
        })
    }
}

/// A priority as an agent may say it: Low, low, "no priority", none.
fn priority_of(said: &str) -> Option<Priority> {
    let word = ITS_PRIORITY.without_first(&trim(said).to_lowercase());
    match word.as_str() {
        "no" => Some(Priority::None),
        word => Priority::from_text(word),
    }
}

/// What a field is called, said to an agent.
const fn words_of(field: IssueField) -> &'static str {
    match field {
        IssueField::Close => "closing it",
        IssueField::Parent => "parent issue",
        IssueField::Due => "due date",
        field => field.as_str(),
    }
}

/// Why a tracker can't set a field, said to an agent in its own terms: in its adapter's words where it says more, else that
/// its issues have none.
fn gap_of(tracker: &dyn Tracker, field: IssueField) -> String {
    if let Some(own) = tracker.capabilities().gaps.get(&field) {
        return own.clone();
    }
    let name = info_of(tracker.product()).name;
    match field {
        IssueField::Priority => format!("{name}'s issues have no priority"),
        IssueField::Project => format!("{name} has no project for an issue"),
        IssueField::Milestone => format!("{name} has no milestone for an issue"),
        IssueField::Cycle => "only Linear has cycles".to_owned(),
        IssueField::Parent => format!("{name}'s issues have no parent"),
        IssueField::Estimate => format!("{name}'s issues have no estimate"),
        IssueField::Type => format!("{name}'s issues have no type"),
        IssueField::Components => "only Jira has components".to_owned(),
        IssueField::Due => format!("{name}'s issues have no due date"),
        _ => format!("Althar can’t change that on {name} yet"),
    }
}

/// Two names alike, in any case, their spaces trimmed.
pub fn same(a: &str, b: &str) -> bool {
    trim(a).to_lowercase() == trim(b).to_lowercase()
}

/// How many choices are said to an agent at most.
const CHOICES: usize = 25;

/// Names in a line, cut short past a few dozen.
fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.into_iter().collect();
    match names.len() {
        0 => "none".to_owned(),
        all if all > CHOICES => {
            let more = all - CHOICES;
            format!("{} and {more} more", names[..CHOICES].join(", "))
        }
        _ => names.join(", "),
    }
}

fn names(choices: &[Choice]) -> String {
    listed(choices.iter().map(|choice| choice.name.as_str()))
}

fn also(choice: &Choice) -> impl Iterator<Item = &String> {
    choice.also.iter().flatten()
}

/// A choice by what was typed for it: its id, its name or another word it answers to, in any case; or the one name it begins.
fn choice_named<'a>(choices: &'a [Choice], typed: &str) -> Option<&'a Choice> {
    let is_it = |choice: &&Choice| {
        same(&choice.id, typed)
            || same(&choice.name, typed)
            || also(choice).any(|word| same(word, typed))
    };
    choices.iter().find(is_it).or_else(|| {
        let begins = trim(typed).to_lowercase();
        let mut starting = choices
            .iter()
            .filter(|choice| choice.name.to_lowercase().starts_with(&begins));
        let one = starting.next();
        one.filter(|_| starting.next().is_none())
    })
}

/// Where the fields are read: the tracker, and its issue where there is one already.
pub struct At<'a> {
    pub tracker: &'a dyn Tracker,
    /// The issue as its tracker has it now, for a change; none for one still to file.
    pub issue: Option<&'a Issue>,
    /// Where one still to file goes, by its `Container.id`.
    pub container: &'a str,
    /// Its repository's path, for a code host's `#12`.
    pub repository: Option<String>,
    /// What fields can be in the places a batch has read already.
    pub read: &'a Choices,
    pub connection_id: &'a str,
}

/// What fields can be set to, as a batch read them: once for issues in the same place (a team, board, project or repository),
/// but for Jira's statuses and labels, which are each issue's own.
#[derive(Default)]
pub struct Choices(Mutex<HashMap<String, Vec<Choice>>>);

/// What came of reading what was asked: the change, by the tracker's own ids; what was left off, and why; and what was so
/// already.
#[derive(Default)]
pub struct Read {
    pub change: IssueChange,
    pub left: Vec<String>,
    pub already: Vec<String>,
}

/// A field read: what to set it to, or what is so already; it fails with why it is left off.
enum Field<T> {
    To(T),
    Already(String),
}

type One<T> = Result<Field<T>, String>;

/// Takes what came of a field into the change, or says it.
fn keep<T>(read: &mut Read, field: One<T>, set: impl FnOnce(&mut IssueChange, T)) {
    match field {
        Ok(Field::To(to)) => set(&mut read.change, to),
        Ok(Field::Already(what)) => read.already.push(what),
        Err(why) => read.left.push(why),
    }
}

impl At<'_> {
    fn name(&self) -> &'static str {
        info_of(self.tracker.product()).name
    }

    /// The field, where the tracker can set it; else why it can't.
    fn can(&self, field: IssueField) -> Result<(), String> {
        if self.tracker.capabilities().changes.contains(&field) {
            return Ok(());
        }
        let (what, name) = (words_of(field), self.name());
        let why = gap_of(self.tracker, field);
        Err(format!("Althar can’t set its {what} on {name}: {why}"))
    }

    async fn choices(
        &self,
        field: ChosenField,
        typed: Option<&str>,
    ) -> Result<Vec<Choice>, althar_connectors::errors::ConnectorFailed> {
        let Some(issue) = self.issue else {
            return self.tracker.choices_in(self.container, field, typed).await;
        };
        let jira = matches!(
            self.tracker.product(),
            Product::JiraCloud | Product::JiraDataCenter
        );
        let own = jira && matches!(field, ChosenField::Status | ChosenField::Labels);
        let Some(container) = issue.container.as_ref().filter(|_| !own) else {
            return self.tracker.choices(issue, field, typed).await;
        };
        let key = [
            self.connection_id,
            container,
            field.as_str(),
            typed.unwrap_or_default(),
        ]
        .join("\0");
        let kept = {
            let all = self.read.0.lock().unwrap_or_else(PoisonError::into_inner);
            all.get(&key).cloned()
        };
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let choices = self.tracker.choices(issue, field, typed).await?;
        let mut all = self.read.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(key, choices.clone());
        Ok(choices)
    }

    /// The choices for a field, or why the tracker couldn't give them.
    async fn ask(
        &self,
        (field, what): (ChosenField, &str),
        typed: Option<&str>,
    ) -> Result<Vec<Choice>, String> {
        self.choices(field, typed).await.map_err(|failed| {
            let (name, said) = (self.name(), failed.message);
            format!("{name} couldn’t say what its {what} can be: {said}")
        })
    }

    /// A name read against the tracker's choices, or why it isn't one.
    async fn pick(
        &self,
        of: (ChosenField, &str),
        typed: &str,
        called: &str,
    ) -> Result<Choice, String> {
        let choices = self.ask(of, Some(typed)).await?;
        choice_named(&choices, typed).cloned().ok_or_else(|| {
            let (typed, names) = (trim(typed), names(&choices));
            format!("no {called} called “{typed}”. It has: {names}")
        })
    }

    /// A choice, or none; so already where the issue has it. `has` is what the issue says it has, where it says.
    async fn chosen_or(
        &self,
        of: (IssueField, ChosenField),
        typed: Option<&str>,
        has: Option<Option<&str>>,
    ) -> One<Option<Choice>> {
        self.can(of.0)?;
        let what = words_of(of.0);
        let Some(typed) = typed else {
            return Ok(match has {
                Some(None) => Field::Already(format!("no {what}")),
                _ => Field::To(None),
            });
        };
        let chosen = self.pick((of.1, what), typed, what).await?;
        Ok(match has.flatten() {
            Some(has) if same(has, &chosen.name) => {
                Field::Already(format!("{what} {}", chosen.name))
            }
            _ => Field::To(Some(chosen)),
        })
    }

    async fn status(&self, typed: &str) -> One<Choice> {
        self.can(IssueField::Status)?;
        let chosen = self
            .pick((ChosenField::Status, "status"), typed, "status")
            .await?;
        Ok(match self.issue {
            Some(issue) if same(&chosen.name, &issue.status.name) => {
                Field::Already(format!("status {}", chosen.name))
            }
            _ => Field::To(chosen),
        })
    }

    fn close(&self) -> One<()> {
        self.can(IssueField::Close)?;
        let over = [StatusCategory::Done, StatusCategory::Cancelled];
        let ended = self
            .issue
            .filter(|issue| over.contains(&issue.status.category));
        Ok(match ended {
            Some(issue) => Field::Already(format!("closed ({})", issue.status.name)),
            None => Field::To(()),
        })
    }

    fn priority(&self, wanted: Priority) -> One<Priority> {
        self.can(IssueField::Priority)?;
        let Some(issue) = self.issue else {
            return Ok(Field::To(wanted));
        };
        let has = issue.priority.as_ref();
        if has.map_or(Priority::None, |has| has.level) != wanted {
            return Ok(Field::To(wanted));
        }
        let name = has.map_or("no", |has| &has.name);
        Ok(Field::Already(format!("{name} priority")))
    }

    /// Someone, by what was typed for them: the person, as the connection signs in, or one the tracker lists.
    async fn person(&self, typed: &str) -> Result<Choice, String> {
        let of = (ChosenField::Assignee, "assignee");
        if !ME.test(trim(typed)) {
            return self.pick(of, typed, "one to assign").await;
        }
        let account = self
            .tracker
            .account()
            .await
            .map_err(|failed| failed.message)?;
        let choices = self.ask(of, Some(&account.login)).await?;
        let is_them = |choice: &&Choice| {
            choice.id == account.id
                || same(&choice.name, &account.login)
                || also(choice).any(|word| same(word, &account.login))
        };
        choices.iter().find(is_them).cloned().ok_or_else(|| {
            let login = &account.login;
            format!("it can’t be assigned to the account Althar signs in as, {login}")
        })
    }

    async fn assignee(&self, wanted: &Wanted) -> One<Option<AddRemove>> {
        self.can(IssueField::Assignee)?;
        let on = self.issue.map_or(&[][..], |issue| &issue.assignees);
        let is_on = |choice: &Choice| {
            on.iter().any(|person| {
                let name = person.name.as_deref().unwrap_or_default();
                let is_them = |word: &String| same(word, &person.login) || same(word, name);
                person.id == choice.id || is_them(&choice.name) || also(choice).any(is_them)
            })
        };
        if wanted.assignee == Some(None) {
            return Ok(match on.is_empty() && self.issue.is_some() {
                true => Field::Already("unassigned".to_owned()),
                false => Field::To(None),
            });
        }
        let mut change = AddRemove::default();
        if let Some(Some(typed)) = &wanted.assignee {
            let one = self.tracker.capabilities().assignees == Assignees::One;
            let added = self.person(typed).await?;
            if !is_on(&added) || (one && on.len() > 1) {
                change.add.push(added);
            }
        }
        // One not on it is nothing to take off.
        for typed in &wanted.unassign {
            let taken = self.person(typed).await?;
            if is_on(&taken) {
                change.remove.push(taken);
            }
        }
        if !change.add.is_empty() || !change.remove.is_empty() {
            return Ok(Field::To(Some(change)));
        }
        Ok(Field::Already(if on.is_empty() {
            "unassigned".to_owned()
        } else {
            let who = on
                .iter()
                .map(|one| one.name.as_deref().unwrap_or(&one.login));
            format!("assigned to {}", who.collect::<Vec<_>>().join(", "))
        }))
    }

    /// A label. A tracker that makes any label it is given offers the one asked for when asked for it.
    async fn label(&self, all: &[Choice], typed: &str) -> Result<Choice, String> {
        if let Some(label) = choice_named(all, typed) {
            return Ok(label.clone());
        }
        let more = self
            .ask((ChosenField::Labels, "labels"), Some(typed))
            .await?;
        choice_named(&more, typed).cloned().ok_or_else(|| {
            let (typed, names) = (trim(typed), names(all));
            format!("no label called “{typed}”. It has: {names}")
        })
    }

    async fn labels(&self, wanted: &Wanted) -> One<AddRemove> {
        self.can(IssueField::Labels)?;
        let all = self.ask((ChosenField::Labels, "labels"), None).await?;
        let had = self.issue.map_or(&[][..], |issue| &issue.labels);
        let has = |name: &str| had.iter().any(|had| same(had, name));
        let mut change = AddRemove::default();
        for typed in &wanted.add_labels {
            let label = self.label(&all, typed).await?;
            if !has(&label.name) {
                change.add.push(label);
            }
        }
        // One it hasn't is nothing to take off.
        for typed in wanted.remove_labels.iter().filter(|typed| has(typed)) {
            let label = self.label(&all, typed).await?;
            if has(&label.name) {
                change.remove.push(label);
            }
        }
        Ok(match change.add.is_empty() && change.remove.is_empty() {
            true => Field::Already("labels as asked".to_owned()),
            false => Field::To(change),
        })
    }

    /// Its milestone, in the project of this id, where that is known: a Linear milestone is its project's, and never another's,
    /// which would move the issue there, or be refused beside the project named.
    async fn milestone(&self, typed: Option<&str>, project: Option<&str>) -> One<Option<Choice>> {
        self.can(IssueField::Milestone)?;
        let has = self.issue.and_then(|issue| issue.milestone.as_ref());
        let Some(typed) = typed else {
            return Ok(match has {
                Some(None) => Field::Already("no milestone".to_owned()),
                _ => Field::To(None),
            });
        };
        let mut choices = self
            .ask((ChosenField::Milestone, "milestone"), Some(typed))
            .await?;
        let all = choices.len();
        if let Some(project) = project {
            choices.retain(|choice| {
                choice
                    .within
                    .as_deref()
                    .is_none_or(|within| within == project)
            });
        }
        let chosen = choice_named(&choices, typed).cloned().ok_or_else(|| {
            let within = if choices.len() < all {
                " in its project"
            } else {
                ""
            };
            let (typed, names) = (trim(typed), names(&choices));
            format!("no milestone called “{typed}”{within}. It has: {names}")
        })?;
        Ok(match has {
            Some(Some(has)) if same(&has.name, &chosen.name) => {
                Field::Already(format!("milestone {}", chosen.name))
            }
            _ => Field::To(Some(chosen)),
        })
    }

    async fn parent(&self, typed: Option<&str>) -> One<Option<ParentIssue>> {
        self.can(IssueField::Parent)?;
        let has = self.issue.and_then(|issue| issue.parent.as_ref());
        let Some(typed) = typed.map(trim) else {
            return Ok(match has {
                Some(None) => Field::Already("no parent".to_owned()),
                _ => Field::To(None),
            });
        };
        // A link is read by its ref; a code host's #12 is in the issue's repository.
        let hosts = althar_connectors::products::hosted();
        let reference = match (parse_link(typed, &hosts), &self.repository) {
            (Some(LinkRef::Issue { reference, .. }), _) => reference,
            (_, Some(repository)) if A_NUMBER.test(typed) => {
                let number = typed.strip_prefix('#').unwrap_or(typed);
                format!("{repository}#{number}")
            }
            _ => typed.to_owned(),
        };
        let found = self.tracker.issue(&reference).await.map_err(|failed| {
            let (name, said) = (self.name(), failed.message);
            format!("{name} hasn’t an issue {typed} Althar can read: {said}")
        })?;
        if self.issue.is_some_and(|issue| issue.id == found.id) {
            return Err("an issue can’t be its own parent".to_owned());
        }
        Ok(match has {
            Some(Some(has)) if same(&has.key, &found.key) => {
                Field::Already(format!("part of {}", found.key))
            }
            _ => Field::To(Some(ParentIssue {
                id: found.id,
                reference: found.reference,
                key: found.key,
            })),
        })
    }

    fn estimate(&self, wanted: Option<f64>) -> One<Option<Num>> {
        self.can(IssueField::Estimate)?;
        let said = |number: f64| Num(number).to_string();
        if let Some(number) = wanted.filter(|number| !number.is_finite() || *number < 0.0) {
            let number = said(number);
            return Err(format!("an estimate is a number, 0 or more, not {number}"));
        }
        let has = self.issue.and_then(|issue| issue.estimate);
        Ok(match has {
            Some(has) if has.map(|has| has.0) == wanted => {
                let wanted = wanted.map_or("none".to_owned(), said);
                Field::Already(format!("estimate {wanted}"))
            }
            _ => Field::To(wanted.map(Num)),
        })
    }

    async fn components(&self, wanted: &[String]) -> One<Vec<Choice>> {
        self.can(IssueField::Components)?;
        let mut chosen = Vec::new();
        for typed in wanted {
            let of = (ChosenField::Components, "components");
            chosen.push(self.pick(of, typed, "component").await?);
        }
        let had = self.issue.and_then(|issue| issue.components.as_deref());
        let had = had.unwrap_or_default();
        let has = |choice: &Choice| had.iter().any(|had| same(had, &choice.name));
        Ok(if had.len() == chosen.len() && chosen.iter().all(has) {
            let had = listed(had.iter().map(String::as_str));
            Field::Already(format!("components {had}"))
        } else {
            Field::To(chosen)
        })
    }

    fn due(&self, wanted: Option<&str>) -> One<Option<String>> {
        self.can(IssueField::Due)?;
        if let Some(said) = wanted.filter(|said| !A_DAY.test(trim(said))) {
            return Err(format!("a due date is a day, as 2026-11-30, not “{said}”"));
        }
        let day = wanted.map(trim);
        let has = self
            .issue
            .map(|issue| issue.due.as_ref().and_then(Option::as_deref));
        Ok(match (has, wanted) {
            (Some(has), None) if has == day => Field::Already("no due date".to_owned()),
            (Some(has), Some(said)) if has == day => Field::Already(format!("due {said}")),
            _ => Field::To(day.map(str::to_owned)),
        })
    }

    fn title(&self, wanted: &str) -> One<String> {
        self.can(IssueField::Title)?;
        let title = trim(wanted);
        if title.is_empty() {
            return Err("give it a title, not an empty one".to_owned());
        }
        Ok(match self.issue {
            Some(issue) if issue.title == title => Field::Already("its title as asked".to_owned()),
            _ => Field::To(title.to_owned()),
        })
    }

    fn description(&self, wanted: &str) -> One<String> {
        self.can(IssueField::Description)?;
        let words = trim(wanted);
        Ok(match self.issue {
            Some(issue) if trim(&issue.body) == words => {
                Field::Already("its description as asked".to_owned())
            }
            _ => Field::To(words.to_owned()),
        })
    }

    /// What an agent asked, read against the tracker, field by field: each name to the tracker's own, what is so already left
    /// off and said, and a field the tracker can't set, or a name it hasn't, left off with why.
    pub async fn read(&self, wanted: &Wanted) -> Read {
        let mut read = Read::default();
        let issue = self.issue;
        if let Some(typed) = &wanted.status {
            let status = self.status(typed).await;
            keep(&mut read, status, |change, to| change.status = Some(to));
        }
        if wanted.close {
            keep(&mut read, self.close(), |change, ()| change.close = true);
        }
        if let Some(priority) = wanted.priority {
            let priority = self.priority(priority);
            keep(&mut read, priority, |change, to| change.priority = Some(to));
        }
        if wanted.assignee.is_some() || !wanted.unassign.is_empty() {
            let assignee = self.assignee(wanted).await;
            keep(&mut read, assignee, |change, to| change.assignee = Some(to));
        }
        if !wanted.add_labels.is_empty() || !wanted.remove_labels.is_empty() {
            let labels = self.labels(wanted).await;
            keep(&mut read, labels, |change, to| change.labels = Some(to));
        }
        let its_project = issue.and_then(|issue| issue.project.as_ref()?.as_ref());
        // The project it goes in, where that's known: the one named, or its own where none is.
        let mut goes_in = its_project.map(|project| project.id.clone());
        if let Some(typed) = &wanted.project {
            let of = (IssueField::Project, ChosenField::Project);
            // One the issue says it has none of isn't told from one it doesn't say.
            let has = its_project.map(|project| Some(project.name.as_str()));
            let project = self.chosen_or(of, typed.as_deref(), has).await;
            goes_in = match &project {
                Ok(Field::To(Some(to))) => Some(to.id.clone()),
                _ => None,
            };
            keep(&mut read, project, |change, to| change.project = Some(to));
        }
        if let Some(typed) = &wanted.milestone {
            let milestone = self.milestone(typed.as_deref(), goes_in.as_deref()).await;
            keep(&mut read, milestone, |change, to| {
                change.milestone = Some(to);
            });
        }
        if let Some(typed) = &wanted.cycle {
            let has = issue.and_then(|issue| issue.cycle.as_ref());
            let of = (IssueField::Cycle, ChosenField::Cycle);
            let has = has.map(Option::as_deref);
            let cycle = self.chosen_or(of, typed.as_deref(), has).await;
            keep(&mut read, cycle, |change, to| change.cycle = Some(to));
        }
        if let Some(typed) = &wanted.parent {
            let parent = self.parent(typed.as_deref()).await;
            keep(&mut read, parent, |change, to| change.parent = Some(to));
        }
        if let Some(estimate) = wanted.estimate {
            let estimate = self.estimate(estimate);
            keep(&mut read, estimate, |change, to| change.estimate = Some(to));
        }
        if let Some(typed) = &wanted.kind {
            let has = issue.and_then(|issue| issue.kind.as_ref());
            let of = (IssueField::Type, ChosenField::Type);
            let has = has.map(Option::as_deref);
            let kind = self.chosen_or(of, Some(typed), has).await;
            keep(&mut read, kind, |change, to| change.kind = to);
        }
        if let Some(wanted) = &wanted.components {
            let components = self.components(wanted).await;
            keep(&mut read, components, |change, to| {
                change.components = Some(to);
            });
        }
        if let Some(wanted) = &wanted.due {
            let due = self.due(wanted.as_deref());
            keep(&mut read, due, |change, to| change.due = Some(to));
        }
        if let Some(wanted) = &wanted.title {
            let title = self.title(wanted);
            keep(&mut read, title, |change, to| change.title = Some(to));
        }
        if let Some(wanted) = &wanted.description {
            let description = self.description(wanted);
            keep(&mut read, description, |change, to| {
                change.description = Some(to);
            });
        }
        // A status set closes it its own way: closing as well is nothing more.
        if read.change.status.is_some() {
            read.change.close = false;
        }
        read
    }
}
