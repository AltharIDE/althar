//! What a lead showed of its change working, as the kit's Evidence draws it (the lead's `finish_step`): a screenshot by
//! its digest, as a picture an agent hands back is shown; a command, a test run, a response or a log as what it printed,
//! its end first; a note as it was said (the renderer's `shared/thread/evidence.ts`).

use althar_contract::{Evidence, EvidenceKind as Wire, PictureUnkept, ShownPicture};
use althar_words::words;

use crate::shared::items::handed::{Shot, ShotStatus, bytes_text, lines_of};
use crate::shared::items::images::picture_url;

/// What kind of evidence a piece is.
// kit: foundations/EvidenceKind once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceKind {
    Screenshot,
    Recording,
    Command,
    TestRun,
    Response,
    Log,
    Note,
}

fn kind_of(kind: Wire) -> EvidenceKind {
    match kind {
        Wire::Screenshot => EvidenceKind::Screenshot,
        Wire::Recording => EvidenceKind::Recording,
        Wire::Command => EvidenceKind::Command,
        Wire::TestRun => EvidenceKind::TestRun,
        Wire::Response => EvidenceKind::Response,
        Wire::Log => EvidenceKind::Log,
        Wire::Note => EvidenceKind::Note,
    }
}

/// A screenshot as the evidence draws it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EvidenceShot {
    pub name: String,
    pub alt: String,
    pub animated: bool,
    pub shot: Shot,
}

/// What a piece shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Picture {
        shot: EvidenceShot,
    },
    Output {
        lines: Vec<String>,
        earlier: Option<Vec<String>>,
        omitted: Option<f64>,
        command: Option<String>,
        exit: Option<f64>,
    },
    Note {
        text: Option<String>,
    },
}

/// One piece, as the kit draws it.
// kit: thread/EvidencePiece once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct EvidencePiece {
    pub id: String,
    pub kind: EvidenceKind,
    pub caption: String,
    pub form: Form,
}

/// One piece, as the kit draws it, by an id of its item and place.
pub fn piece_of(evidence: &Evidence, id: &str) -> EvidencePiece {
    let kind = kind_of(evidence.kind);
    let base = |form| EvidencePiece {
        id: id.to_owned(),
        kind,
        caption: evidence.caption.clone(),
        form,
    };
    let handed = &words().app.conversation.handed;
    if let Some(picture) = &evidence.picture {
        let mut facts = Vec::new();
        if let (Some(width), Some(height)) = (picture.width, picture.height) {
            facts.push(handed.size(width.get(), height.get()));
        }
        facts.push(bytes_text(picture.bytes.get()));
        let mut shot = Shot {
            id: id.to_owned(),
            name: picture
                .name
                .clone()
                .unwrap_or_else(|| evidence.caption.clone()),
            width: picture.width.map(|width| width.get()),
            height: picture.height.map(|height| height.get()),
            ..Default::default()
        };
        match &picture.digest {
            None => {
                shot.status = Some(ShotStatus::Failed);
                shot.meta = Some(
                    match picture.unkept.unwrap_or(PictureUnkept::Unkept) {
                        PictureUnkept::TooLarge => handed.unkept.too_large,
                        PictureUnkept::Unsupported => handed.unkept.unsupported,
                        PictureUnkept::Unkept => handed.unkept.unkept,
                    }
                    .to_owned(),
                );
            }
            Some(digest) => {
                shot.src = Some(picture_url(digest, false));
                shot.thumb = Some(picture_url(digest, true));
                shot.meta = Some(facts.join(" · "));
            }
        }
        return base(Form::Picture {
            shot: EvidenceShot {
                name: shot.name.clone(),
                alt: evidence.caption.clone(),
                animated: picture.media_type == "image/gif",
                shot,
            },
        });
    }
    // What ran, or what was printed or answered, opens to it; a note is said as it is.
    if evidence.command.is_some() || (evidence.kind != Wire::Note && evidence.text.is_some()) {
        let (lines, earlier) = lines_of(evidence.text.as_deref().unwrap_or_default());
        return base(Form::Output {
            lines: lines.into_iter().map(str::to_owned).collect(),
            earlier: (!earlier.is_empty())
                .then(|| earlier.into_iter().map(str::to_owned).collect()),
            omitted: (evidence.dropped.get() != 0.0).then(|| evidence.dropped.get()),
            command: evidence.command.clone(),
            exit: evidence.exit.map(|exit| exit.get()),
        });
    }
    base(Form::Note {
        text: evidence.text.clone(),
    })
}

/// A step result's evidence, as the kit draws it.
pub fn pieces_of(item_id: &str, evidence: &[Evidence]) -> Vec<EvidencePiece> {
    evidence
        .iter()
        .enumerate()
        .map(|(index, piece)| piece_of(piece, &format!("{item_id}:{index}")))
        .collect()
}

/// A picture the lead showed, as the kit's Gallery draws it.
// kit: thread/GalleryShot once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct GalleryShot {
    pub shot: EvidenceShot,
    pub id: String,
    pub caption: String,
}

/// Pictures an agent showed the person (`show_pictures`), as the kit's Gallery draws them: as a step's screenshots are.
pub fn shots_of(item_id: &str, pictures: &[ShownPicture]) -> Vec<GalleryShot> {
    pictures
        .iter()
        .enumerate()
        .filter_map(|(index, shown)| {
            let evidence = Evidence {
                kind: Wire::Screenshot,
                caption: shown.caption.clone(),
                picture: Some(shown.picture.clone()),
                command: None,
                exit: None,
                text: None,
                dropped: 0.0.into(),
                before: None,
                option: None,
                view: None,
                extra: Default::default(),
            };
            let piece = piece_of(&evidence, &format!("{item_id}:{index}"));
            match piece.form {
                Form::Picture { shot } => Some(GalleryShot {
                    shot,
                    id: piece.id,
                    caption: piece.caption,
                }),
                _ => None,
            }
        })
        .collect()
}
