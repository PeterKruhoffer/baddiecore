//! Asks the connected site for a draft's preview, so the editor can say why it does not show.
//! A browser tells the admin nothing about a page from another site in its frame.
use axum::{
    Extension,
    extract::{Path, Query, State},
    http::{HeaderName, StatusCode, header},
};
use reqwest::redirect::Policy;
use serde::Serialize;

use crate::{
    ApiError, AppState, Json, Result,
    audience::Asked,
    auth,
    headless::{PreviewOptions, issue_preview},
    webhooks::{http_client, no_answer},
};

/// What the site answered. The admin explains it, since it knows the address it runs on.
#[derive(Default, Serialize)]
pub(crate) struct PreviewCheck {
    /// Null when the site gave no answer.
    status: Option<u16>,
    /// Why there was no answer, such as `timed out`.
    error: Option<String>,
    /// The other origin that the site redirects to.
    redirect: Option<String>,
    x_frame_options: Option<String>,
    content_security_policy: Option<String>,
}

/// Opens the page's editing preview the way the admin's frame does.
pub(crate) async fn check(
    state: State<AppState>,
    editor: Extension<auth::Editor>,
    id: Path<String>,
) -> Result<Json<PreviewCheck>> {
    let Json(link) = issue_preview(
        state,
        editor,
        id,
        Query(PreviewOptions {
            edit: true,
            live: false,
        }),
        Query(Asked::default()),
    )
    .await?;
    let url = link
        .url
        .ok_or_else(|| ApiError::conflict("BADDIE_PREVIEW_URL is not set"))?;
    // Another origin ends the check, because the admin only talks to the one it was given.
    let same_origin = Policy::custom(|attempt| {
        if attempt.url().origin() != attempt.previous()[0].origin() {
            attempt.stop()
        } else if attempt.previous().len() < 5 {
            attempt.follow()
        } else {
            attempt.error("too many redirects")
        }
    });
    let client = http_client(same_origin)
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let response = match client.get(url).send().await {
        Ok(response) => response,
        Err(error) => {
            return Ok(Json(PreviewCheck {
                error: Some(no_answer(error)),
                ..PreviewCheck::default()
            }));
        }
    };
    let text = |name: HeaderName| {
        let values: Vec<_> = response
            .headers()
            .get_all(name)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect();
        (!values.is_empty()).then(|| values.join(", "))
    };
    let redirect = text(header::LOCATION)
        .filter(|_| response.status().is_redirection())
        .and_then(|location| response.url().join(&location).ok())
        .map(|to| to.origin().ascii_serialization());
    Ok(Json(PreviewCheck {
        status: Some(response.status().as_u16()),
        error: None,
        redirect,
        x_frame_options: text(header::X_FRAME_OPTIONS),
        content_security_policy: text(header::CONTENT_SECURITY_POLICY),
    }))
}
