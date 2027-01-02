//! Files from Sitecore's media library, put into the package when something uses them.

use std::io::{Seek, Write};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    media::{self, Media, MediaDraft, MediaId},
    package,
};

use super::{
    Converter,
    export::parse_id,
    layout,
    paths::{fold, is_within},
    report::shorten,
};

/// Where media ended up in the package.
#[derive(Clone)]
pub(super) struct Stored {
    pub(super) id: MediaId,
    pub(super) is_image: bool,
    pub(super) path: String,
}

impl<W: Write + Seek> Converter<'_, W> {
    /// The media that an image or file field shows.
    pub(super) fn field_media(&mut self, raw: &str, at: &str, what: &str) -> Option<Stored> {
        let (id, alt) = match layout::first_element(raw) {
            Some(element) => {
                let id = element("mediaid").as_deref().and_then(parse_id);
                let id = id.or_else(|| self.media_at(&element("src")?));
                let id = id.or_else(|| {
                    let path = element("mediapath")?;
                    self.library.get(&fold(&path)).copied()
                });
                (id, element("alt").unwrap_or_default())
            }
            None => (parse_id(raw), String::new()),
        };
        let Some(id) = id else {
            // An editor who clears an image leaves an empty element.
            if raw.contains("src=") || !raw.trim_start().starts_with('<') {
                self.lose(
                    format!("{what} without an ID"),
                    format!("{at}: {}", shorten(raw)),
                );
            }
            return None;
        };
        if !self.media.contains_key(&id) && self.export.get(id).is_none() {
            self.lose("media that the export does not hold", format!("{at}: {id}"));
            return None;
        }
        let stored = self.stored(id, alt.trim())?;
        let draft = self.drafts.get(&stored.id).map(|draft| draft.alt.clone());
        if let Some(kept) = draft.filter(|kept| !alt.trim().is_empty() && kept != alt.trim()) {
            self.change(
                "alt text of one use (the file has one alt text)",
                format!("{at}: \"{}\" is \"{kept}\"", alt.trim()),
            );
        }
        Some(stored)
    }

    /// The media item that an address such as `-/media/images/boat.ashx?w=300` names.
    pub(super) fn media_at(&self, address: &str) -> Option<Uuid> {
        let lower = address.to_ascii_lowercase();
        let start = ["-/media/", "~/media/", "-/jssmedia/", "~/jssmedia/"]
            .iter()
            .find_map(|prefix| Some(lower.find(prefix)? + prefix.len()))?;
        // An address on another site is not one of ours.
        let before = &lower[..start];
        if before.contains("://")
            && !self
                .mapping
                .hosts
                .iter()
                .any(|h| before.contains(&h.to_ascii_lowercase()))
        {
            return None;
        }
        let rest = &address[start..];
        let path = rest.split(['?', '#']).next()?;
        let path = path.rsplit_once('.').map_or(path, |(path, _)| path);
        parse_id(path).or_else(|| self.library.get(&fold(path)).copied())
    }

    /// Puts a media item into the package the first time something uses it.
    pub(super) fn stored(&mut self, id: Uuid, alt: &str) -> Option<Stored> {
        if !self.media.contains_key(&id) {
            let stored = match self.store(id) {
                Ok(stored) => Some(stored),
                Err(reason) => {
                    let item = self.export.get(id);
                    let path = item.map_or_else(|| id.to_string(), |item| item.path.clone());
                    self.lose("media file", format!("{path}: {reason}"));
                    None
                }
            };
            self.media.insert(id, stored);
        }
        let stored = self.media[&id].clone()?;
        // An image without an alt text of its own gets the first one a page gives it.
        if let Some(draft) = self.drafts.get_mut(&stored.id)
            && draft.alt.is_empty()
        {
            draft.alt = alt.to_owned();
        }
        Some(stored)
    }

    fn store(&mut self, id: Uuid) -> Result<Stored, String> {
        let item = self.export.get(id).ok_or("the export does not hold it")?;
        self.used.insert(id);
        if !item.has_blob() {
            return Err("its file is not in the export".into());
        }
        let bytes = self.export.blob(item).map_err(|e| e.0)?;
        if bytes.len() > media::MAX_BYTES {
            return Err(format!("larger than {} MB", media::MAX_BYTES >> 20));
        }
        let content_type =
            media::sniff(&bytes).ok_or("only PDFs and PNG, JPEG, GIF, WebP and AVIF images fit")?;
        // Browsers keep media forever, so a replaced file needs an ID of its own.
        let mut hash = Sha256::new();
        hash.update(id.as_bytes());
        hash.update(&bytes);
        let mut half = [0; 16];
        half.copy_from_slice(&hash.finalize()[..16]);
        let media_id = uuid::Builder::from_custom_bytes(half)
            .into_uuid()
            .to_string();
        let media_id = MediaId::parse(&media_id).ok_or("unusable ID")?;
        let extension = self.export.value(item, "Extension").unwrap_or_default();
        let filename = match extension.trim().trim_start_matches('.') {
            "" => item.name().to_owned(),
            extension => format!("{}.{extension}", item.name()),
        };
        let folder = library_path(&item.path)
            .and_then(|path| path.rsplit_once('/'))
            .map_or("", |(folder, _)| folder);
        let folder = match folder.chars().count() {
            0..=80 => folder,
            _ => folder.rsplit('/').next().unwrap_or(folder),
        };
        let mut draft = MediaDraft {
            id: media_id.clone(),
            filename: filename
                .chars()
                .rev()
                .take(200)
                .collect::<Vec<_>>()
                .iter()
                .rev()
                .collect(),
            alt: self
                .export
                .value(item, "Alt")
                .unwrap_or_default()
                .trim()
                .to_owned(),
            folder: folder.chars().take(80).collect(),
            audience: None,
        };
        draft.normalize(content_type).map_err(|e| e.1)?;
        let media = Media {
            id: media_id.clone(),
            filename: draft.filename.clone(),
            content_type: content_type.into(),
            size: 0,
            alt: String::new(),
            uploaded_by: String::new(),
            created_at: 0,
            width: None,
            height: None,
            audience: crate::Audience::Public,
        };
        package::write_media(&mut self.zip, &media_id, &bytes).map_err(|e| e.1)?;
        self.drafts.insert(media_id.clone(), draft);
        Ok(Stored {
            id: media_id,
            is_image: media.is_image(),
            path: media.path(),
        })
    }
}

pub(super) fn library_path(path: &str) -> Option<&str> {
    let prefix = "/sitecore/media library/";
    is_within(path, prefix.trim_end_matches('/')).then(|| path.get(prefix.len()..))?
}
