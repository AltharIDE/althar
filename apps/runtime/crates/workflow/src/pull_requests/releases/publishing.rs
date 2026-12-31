//! `publish_release` (`publishRelease`, packages/runtime/src/workflow/pullRequests/coordinatorReleases.ts): a tag's release
//! published as its host does, on the person's word: GitHub's draft made public; GitLab's release made; on Bitbucket Cloud, its
//! files put in Downloads. Read first: one out already is done.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_connectors::code_hosts::releases::{
    Publishing, ReleaseState, ReleaseUpload, ReleaseWay,
};
use althar_connectors::model::{CodeHost, Repository};
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_store::Lane;
use althar_rt_store::reads::rows;
use futures_util::future::BoxFuture;

use super::super::acting::refused;
use super::super::places::{Projects, says};
use super::asked::{Wanted, done, fresh, half_done, told, waiting};
use super::tag_name;
use crate::errands::taking::{Answer, Fresh, NotTaken, Now, Sending, Takes};
use crate::failed::Failed;

/// The biggest file put in Downloads from this computer.
const FILE_CAP: u64 = 512 * 1024 * 1024;

fn media_type(name: &str) -> &'static str {
    let extension = Path::new(name).extension();
    match extension.and_then(|extension| extension.to_str()) {
        Some("dmg") => "application/x-apple-diskimage",
        Some("zip") => "application/zip",
        Some("gz") => "application/gzip",
        Some("exe") => "application/vnd.microsoft.portable-executable",
        Some("yml") => "text/yaml",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

/// What a file is called in Downloads: as it was asked for, so the next read finds it there. The TypeScript names one asked for
/// by a link after what the link goes to, and then never finds it.
fn name_of(path: &str) -> String {
    let last = Path::new(path).file_name();
    last.map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The files to put in Downloads, read from the project's repositories on this computer: each a path inside one of them, never
/// a link out of it, nor anything elsewhere on the computer. Else why not, in words.
fn read_files(roots: &[PathBuf], paths: &[String]) -> Result<Vec<ReleaseUpload>, String> {
    let read = |path: &String| {
        let unread = |_| format!("Althar couldn't read {path}.");
        for root in roots {
            let base = fs::canonicalize(root).map_err(unread)?;
            let Ok(real) = fs::canonicalize(base.join(path)) else {
                continue;
            };
            if !real.starts_with(&base) {
                continue;
            }
            let there = fs::symlink_metadata(&real).map_err(unread)?;
            if !there.is_file() {
                continue;
            }
            if there.len() > FILE_CAP {
                return Err(format!(
                    "{path} is over 512 MiB: put it in Downloads on Bitbucket instead."
                ));
            }
            let name = name_of(path);
            return Ok(ReleaseUpload {
                media_type: media_type(&name).to_owned(),
                bytes: fs::read(&real).map_err(unread)?,
                name,
            });
        }
        Err(format!(
            "{path} isn't a file in one of the project's repositories on this computer, so it isn't put in Downloads."
        ))
    };
    paths.iter().map(read).collect()
}

struct Putting {
    projects: Projects,
    project_id: String,
    host: Arc<dyn CodeHost>,
    repository: Repository,
    tag: String,
    name: Option<String>,
    notes: Option<String>,
    paths: Vec<String>,
}

impl Putting {
    fn no_tag(&self) -> String {
        format!(
            "There is no tag {} on {} yet: push_tag makes it first.",
            self.tag,
            self.repository.path.join("/")
        )
    }

    async fn look(&self) -> Result<Fresh, Failed> {
        let (host, repository, tag) = (&self.host, &self.repository, &self.tag);
        let release = host.release(repository, tag).await.map_err(says)?;
        let url = release.as_ref().and_then(|release| release.url.as_ref());
        let at = url.map_or_else(String::new, |url| format!(": {url}"));
        match (host.releasing(), release) {
            (ReleaseWay::Draft, None) => Ok(waiting(format!(
                "There is no draft release of {tag} yet: its run makes it."
            ))),
            (ReleaseWay::Draft, Some(release)) => Ok(match release.state {
                ReleaseState::Published => done(format!("{tag} is published already{at}.")),
                _ => fresh(Now::Absent),
            }),
            (ReleaseWay::Made, Some(_)) => Ok(done(format!("{tag} is released already{at}."))),
            (ReleaseWay::Made, None) => match host.tag(repository, tag).await.map_err(says)? {
                None => refused(self.no_tag()),
                Some(_) => Ok(fresh(Now::Absent)),
            },
            (_, None) => refused(self.no_tag()),
            (_, Some(release)) => {
                let there: BTreeSet<&str> = release
                    .files
                    .iter()
                    .map(|file| file.name.as_str())
                    .collect();
                let names: Vec<String> = self.paths.iter().map(|path| name_of(path)).collect();
                let missing = names.iter().filter(|name| !there.contains(name.as_str()));
                let missing: Vec<&str> = missing.map(String::as_str).collect();
                // Some there and some not, as after a refusal half way, is the rest to put there: publishing skips what
                // Downloads holds.
                Ok(match missing.is_empty() {
                    true => done(format!("Downloads holds {} already.", names.join(", "))),
                    false => Fresh {
                        reason: Some(format!("Downloads lacks {}.", missing.join(", "))),
                        ..fresh(Now::Absent)
                    },
                })
            }
        }
    }

    /// Its files, read before the host is asked for anything: one that can't be is refused, with nothing sent.
    async fn files(&self) -> Result<Vec<ReleaseUpload>, NotTaken> {
        if self.paths.is_empty() {
            return Ok(Vec::new());
        }
        let (project, device) = (
            self.project_id.clone(),
            self.projects.instance.device_id.clone(),
        );
        let read = move |connection: &Connection| {
            rows(
                connection,
                "SELECT l.path FROM repository_locations l JOIN repository_bindings b ON b.id = l.binding_id
                  WHERE b.project_id = ?1 AND b.detached_at IS NULL AND l.device_id = ?2",
                [&project, &device],
                |row| row.get::<_, String>(0),
            )
        };
        let roots = self.projects.reads.run(Lane::Background, read).await;
        let roots = roots.map_err(|error| NotTaken::from(Failed::from(error)))?;
        let roots: Vec<PathBuf> = roots.into_iter().map(PathBuf::from).collect();
        let paths = self.paths.clone();
        let reading = tokio::task::spawn_blocking(move || read_files(&roots, &paths)).await;
        let broke = |_| Err("Althar couldn't read those files.".to_owned());
        reading.unwrap_or_else(broke).map_err(NotTaken::Refused)
    }
}

impl Takes for Putting {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(self.look())
    }

    fn act<'a>(
        &'a mut self,
        _: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async {
            let files = self.files().await?;
            let names: Vec<_> = files.iter().map(|file| file.name.clone()).collect();
            let (tag, is_put) = (&self.tag, self.host.releasing() == ReleaseWay::Downloads);
            let publishing = Publishing {
                name: self.name.clone(),
                notes: self.notes.clone(),
                files: (!files.is_empty()).then_some(files),
            };
            let calling = async {
                let out = self
                    .host
                    .publish_release(&self.repository, tag, &publishing);
                // Files put in Downloads one by one: refused half way, some may be there, and are read back.
                let out = out.await;
                let out = out.map_err(if names.len() > 1 { half_done } else { told })?;
                let at = out.url.map_or_else(String::new, |url| format!(": {url}"));
                Ok(Answer::Done(match is_put {
                    true => format!(
                        "Put {} in {}'s Downloads, for {tag}{at}.",
                        names.join(", "),
                        self.repository.path.join("/")
                    ),
                    false => format!(
                        "Published {tag}{at}. Everyone who can see the repository has it now, and its updaters find it."
                    ),
                }))
            };
            sending.send(Box::new(|_| Ok(())), calling).await
        })
    }
}

impl Projects {
    pub(super) async fn publish_release(
        &self,
        project_id: &str,
        given: &Json,
    ) -> Result<Wanted, Failed> {
        let tag = tag_name(given.text_of("tag").unwrap_or_default())?;
        let named = given.text_of("repository");
        let (host, repository) = self.repository_of(project_id, named).await?;
        let paths = match given.get("files") {
            Some(Json::List(files)) => files.as_slice(),
            _ => &[],
        };
        let paths = paths.iter().filter_map(|path| match path {
            Json::Text(path) => Some(path.clone()),
            _ => None,
        });
        let paths: Vec<String> = paths.collect();
        match (host.releasing(), paths.is_empty()) {
            (ReleaseWay::Tag, _) => {
                return refused("Bitbucket Data Center has no releases: the tag is the release, and the repository’s own CI does the rest. There is nothing to publish.".to_owned());
            }
            (ReleaseWay::Downloads, true) => {
                return refused("Bitbucket Cloud has no releases: publishing puts the release’s files in Downloads, so name them (files), as paths in the project’s repository.".to_owned());
            }
            (ReleaseWay::Draft | ReleaseWay::Made, false) => {
                return refused(format!(
                    "On {}, a release's files are its run's, not Althar's: publish without files.",
                    host_name(host.as_ref())
                ));
            }
            _ => {}
        }
        let text = |name: &str| given.text_of(name).map(str::to_owned);
        let (name, notes) = (text("name"), text("notes"));
        let files = paths.iter().map(|path| path.as_str().into()).collect();
        let request = fields! {
            "tag" => tag.as_str(),
            "name" if name.as_deref(),
            "notes" if notes.as_deref(),
            "files" if (!paths.is_empty()).then_some(Json::List(files)),
        };
        Ok(Wanted {
            target: format!("{} release {tag}", repository.path.join("/")),
            branch: None,
            request,
            recurs: true,
            by: Box::new(Putting {
                projects: self.clone(),
                project_id: project_id.to_owned(),
                host,
                repository,
                tag,
                name,
                notes,
                paths,
            }),
        })
    }
}
