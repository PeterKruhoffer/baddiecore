//! What search engines and link previews see: per-page SEO fields, the public
//! HTML shell with those fields in its head, `/sitemap.xml` and `/robots.txt`.
//! Components still render in the browser; only the head is written on the server.
use std::path::{Path, PathBuf};

use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, Result, SitePath,
    db::{db_error, parse},
    media::{Media, MediaId},
};

/// A page's search and social metadata. Empty title and description fall back
/// to the page title and no description.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Seo {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// The link-preview image, from the media library.
    #[serde(default)]
    pub image: Option<MediaId>,
}

impl Seo {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The value of the public site's `<html lang>`, such as `da` or `en-GB`.
#[derive(Debug, Clone)]
pub(crate) struct Language(String);

impl Default for Language {
    fn default() -> Self {
        Self("en".into())
    }
}

impl Language {
    /// Accepts a BCP 47 shape: 1 to 35 ASCII letters, digits and hyphens,
    /// starting with a letter.
    fn parse(value: &str) -> Option<Self> {
        (value.len() <= 35
            && value.starts_with(|c: char| c.is_ascii_alphabetic())
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .then(|| Self(value.to_owned()))
    }
}

impl AppState {
    /// Sets the public site's `<html lang>`; `BADDIE_LANG` in the server binary.
    pub fn with_language(mut self, lang: &str) -> std::result::Result<Self, String> {
        self.lang = Language::parse(lang)
            .ok_or("BADDIE_LANG must be a language tag such as da or en-GB")?;
        Ok(self)
    }
}

async fn read_shell(index: &Path) -> Result<String> {
    tokio::fs::read_to_string(index).await.map_err(|error| {
        eprintln!("could not read {}: {error}", index.display());
        ApiError(StatusCode::NOT_FOUND, "not found".into())
    })
}

fn html_response(status: StatusCode, html: String) -> Response {
    (status, [(header::CONTENT_TYPE, "text/html")], html).into_response()
}

/// The shell for an address that the server could not look up, with the error's status. Its
/// script tells visitors what happened; the JSON error would show them the server's own text.
pub(crate) async fn failed(state: &AppState, index: &Path, error: ApiError) -> Response {
    match read_shell(index).await {
        Ok(html) => {
            let head = "<title>The page could not be shown</title>";
            html_response(error.0, render(&html, &state.lang, head))
        }
        Err(unreadable) => unreadable.into_response(),
    }
}

/// The SPA fallback. `/admin` gets the shell unchanged. A published path gets
/// the shell with the page's head; any other path gets it with status 404 and the 404 page's title. When
/// the lookup fails, see `failed`. Without the built-in site no path is published here, and `/` leads to the editor.
pub(crate) async fn shell(
    State((state, index)): State<(AppState, PathBuf)>,
    request: Request,
) -> Result<Response> {
    let path = request.uri().path();
    let html = read_shell(&index).await?;
    if path == "/admin" || path.starts_with("/admin/") {
        // Another site must not frame the editor and trick a member into clicking in it.
        let mut response = html_response(StatusCode::OK, html);
        let headers = response.headers_mut();
        headers.insert(header::X_FRAME_OPTIONS, "DENY".parse().unwrap());
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            "frame-ancestors 'none'".parse().unwrap(),
        );
        return Ok(response);
    }
    let built_in_site = state.has_built_in_site();
    if path == "/" && !built_in_site {
        return Ok(Redirect::temporary("/admin").into_response());
    }
    let slug = SitePath::parse(path).filter(|slug| *slug != SitePath::NOT_FOUND);
    let content = if built_in_site {
        let found = state
            .db
            .read(move |db| {
                // The page at this address, or else the 404 page.
                let raw: Option<String> = db
                    .exec_first(
                        "SELECT summary FROM snapshots WHERE slug IN (?,?) ORDER BY slug=? LIMIT 1",
                        (&slug, SitePath::NOT_FOUND, SitePath::NOT_FOUND),
                    )
                    .map_err(db_error)?;
                raw.map(|raw| parse::<Summary>(&raw)).transpose()
            })
            .await;
        match found {
            Ok(content) => content,
            Err(error) => return Ok(failed(&state, &index, error).await),
        }
    } else {
        None
    };
    let origin = state.origin.site_origin(request.headers());
    let (status, head) = match content {
        Some(content) if content.page.slug != SitePath::NOT_FOUND => {
            (StatusCode::OK, head(&content, origin.as_deref()))
        }
        content => (StatusCode::NOT_FOUND, not_found_head(content.as_ref())),
    };
    Ok(html_response(status, render(&html, &state.lang, &head)))
}

/// What `head` needs of a published page, from the summary that MySQL keeps of each snapshot.
#[derive(Deserialize)]
struct Summary {
    page: SummaryPage,
    #[serde(default)]
    media: Vec<Media>,
}

#[derive(Deserialize)]
struct SummaryPage {
    title: String,
    slug: SitePath,
    #[serde(default)]
    seo: Seo,
}

impl SummaryPage {
    fn head_title(&self) -> &str {
        if self.seo.title.trim().is_empty() {
            &self.title
        } else {
            &self.seo.title
        }
    }
}

/// Tags for an address without a page. Search engines must not list it, whatever the 404 page holds.
fn not_found_head(content: Option<&Summary>) -> String {
    let title = content.map_or("Page not found", |content| content.page.head_title());
    let mut head = format!(
        "<title>{}</title><meta name=\"robots\" content=\"noindex\">",
        escape(title)
    );
    if let Some(content) = content {
        head.push_str(&preload(&content.page.slug));
    }
    head
}

/// The page's script asks for this address once it runs; the browser starts now instead.
/// It must match the request in web/src/lib/api.ts, or the content loads twice.
fn preload(slug: &SitePath) -> String {
    format!(
        "<link rel=\"preload\" as=\"fetch\" crossorigin href=\"/api/content?slug={}\">",
        slug.as_str().replace('/', "%2F")
    )
}

/// Tags for a published page. Canonical and Open Graph URLs need the site's
/// origin; without one they are left out.
fn head(content: &Summary, origin: Option<&str>) -> String {
    let page = &content.page;
    let title = page.head_title();
    let mut head = format!("<title>{}</title>", escape(title));
    let mut meta = |attribute: &str, key: &str, value: &str| {
        head.push_str(&format!(
            "<meta {attribute}=\"{key}\" content=\"{}\">",
            escape(value)
        ));
    };
    let description = page.seo.description.trim();
    if !description.is_empty() {
        meta("name", "description", description);
    }
    meta("property", "og:type", "website");
    meta("property", "og:title", title);
    if !description.is_empty() {
        meta("property", "og:description", description);
    }
    let image = page
        .seo
        .image
        .as_ref()
        .and_then(|id| content.media.iter().find(|media| &media.id == id));
    meta(
        "name",
        "twitter:card",
        if image.is_some() {
            "summary_large_image"
        } else {
            "summary"
        },
    );
    if let Some(origin) = origin {
        let url = format!("{origin}{}", page.slug.as_str());
        meta("property", "og:url", &url);
        if let Some(image) = image {
            meta(
                "property",
                "og:image",
                &format!("{origin}/media/{}", image.id.as_str()),
            );
            if !image.alt.trim().is_empty() {
                meta("property", "og:image:alt", image.alt.trim());
            }
        }
        head.push_str(&format!(
            "<link rel=\"canonical\" href=\"{}\">",
            escape(&url)
        ));
    }
    head.push_str(&preload(&page.slug));
    head
}

/// Puts `lang` on the `<html>` tag and `head` in place of the shell's `<title>`.
fn render(html: &str, lang: &Language, head: &str) -> String {
    let mut html = html.to_owned();
    if let Some(start) = html.find("<html")
        && let Some(end) = html[start..].find('>')
    {
        html.replace_range(
            start..start + end + 1,
            &format!("<html lang=\"{}\">", lang.0),
        );
    }
    match (html.find("<title>"), html.find("</title>")) {
        (Some(start), Some(end)) if start < end => {
            html.replace_range(start..end + "</title>".len(), head)
        }
        _ => {
            if let Some(at) = html.find("</head>") {
                html.insert_str(at, head);
            }
        }
    }
    html
}

/// Escapes text for HTML and XML text and quoted attributes.
fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Every published canonical path, sorted, except the 404 page. Aliases redirect, so they are left out.
pub(crate) async fn sitemap(State(state): State<AppState>, headers: HeaderMap) -> Result<Response> {
    let origin = state.origin.site_origin(&headers).unwrap_or_default();
    let slugs: Vec<String> = state
        .db
        .read(|db| {
            db.exec(
                "SELECT slug FROM snapshots WHERE slug<>? ORDER BY slug",
                (SitePath::NOT_FOUND,),
            )
            .map_err(db_error)
        })
        .await?;
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for slug in slugs {
        xml.push_str(&format!(
            "<url><loc>{}</loc></url>\n",
            escape(&format!("{origin}{slug}"))
        ));
    }
    xml.push_str("</urlset>\n");
    Ok((
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        xml,
    )
        .into_response())
}

/// Keeps crawlers out of the editor and points them at the sitemap. `/api`
/// stays allowed: crawlers that run the page's script fetch its content there.
pub(crate) async fn robots(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut body = String::from("User-agent: *\nDisallow: /admin\n");
    if state.has_built_in_site()
        && let Some(origin) = state.origin.site_origin(&headers)
    {
        body.push_str(&format!("\nSitemap: {origin}/sitemap.xml\n"));
    }
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_sets_lang_and_replaces_the_title() {
        let shell = "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"UTF-8\"><title>Baddiecore</title></head><body></body></html>";
        let html = render(shell, &Language::parse("da").unwrap(), "<title>Hej</title>");
        assert_eq!(
            html,
            "<!doctype html>\n<html lang=\"da\">\n<head><meta charset=\"UTF-8\"><title>Hej</title></head><body></body></html>"
        );
    }

    #[test]
    fn language_tags_cannot_break_out_of_the_attribute() {
        for valid in ["da", "en-GB", "zh-Hant-TW"] {
            assert!(Language::parse(valid).is_some(), "{valid}");
        }
        for invalid in ["", "-da", "da\"", "da dk", "1da", &"a".repeat(36)] {
            assert!(Language::parse(invalid).is_none(), "{invalid}");
        }
    }
}
