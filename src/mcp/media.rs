//! The tool that lists images and PDFs.
use serde::Deserialize;
use serde_json::{Value, json};

use super::{MAX_RESULTS, input};
use crate::{AppState, Result, agents::Caller, media};

#[derive(Deserialize)]
struct MediaQuery {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    kind: Option<MediaKind>,
}

/// The kind of field that accepts a file.
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum MediaKind {
    Media,
    File,
}

pub(super) async fn list_media(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let input: MediaQuery = input(arguments)?;
    let media = state
        .read_as(caller.editor.clone(), |db, _| media::list(db))
        .await?;
    let query = input.query.unwrap_or_default().trim().to_lowercase();
    let mut found: Vec<Value> = media
        .iter()
        .filter(|item| {
            input
                .kind
                .as_ref()
                .is_none_or(|kind| (*kind == MediaKind::Media) == item.media.is_image())
        })
        .filter(|item| {
            format!(
                "{}\n{}\n{}",
                item.media.filename, item.media.alt, item.folder
            )
            .to_lowercase()
            .contains(&query)
        })
        .map(|item| {
            json!({
                "id": item.media.id,
                "filename": item.media.filename,
                "alt": item.media.alt,
                "folder": item.folder,
                "content_type": item.media.content_type,
                "path": item.media.path(),
                "audience": item.media.audience,
            })
        })
        .collect();
    let total = found.len();
    found.truncate(MAX_RESULTS);
    Ok(json!({"total": total, "media": found}))
}
