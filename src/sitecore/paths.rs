//! What Sitecore's item paths and addresses name, and the paths that pages get instead.

use uuid::Uuid;

use crate::{SitePath, ids};

use super::export::{Export, Item, parse_id};

/// Finds the item a data source names: by ID, by path, or by a path below the page.
pub(super) fn data_source<'a>(export: &'a Export, page: &Item, source: &str) -> Option<&'a Item> {
    let source = source.trim();
    if let Some(id) = parse_id(source) {
        return export.get(id);
    }
    if let Some(below) = source
        .strip_prefix("local:")
        .or(source.strip_prefix("page:"))
    {
        return export.at_path(&format!("{}/{}", page.path, below.trim_matches('/')));
    }
    source
        .starts_with("/sitecore/")
        .then(|| export.at_path(source))?
}

pub(super) fn data_source_by_name<'a>(export: &'a Export, path: &str) -> Option<&'a Item> {
    let path = path.trim();
    if path.is_empty() || !path.starts_with('/') {
        return None;
    }
    export
        .at_path(path)
        .or_else(|| export.at_path(&format!("/sitecore/content{path}")))
}

/// Whether `path` is `root` or below it.
pub(super) fn is_within(path: &str, root: &str) -> bool {
    path.get(..root.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(root))
        && matches!(path.as_bytes().get(root.len()), None | Some(b'/'))
}

/// Pages keep their Sitecore ID, apart from the start page: a new CMS has a page at `/`
/// that can be edited but not moved, so the start page becomes that one.
pub(super) fn page_id(id: Uuid, path: &SitePath) -> String {
    if *path == SitePath::root() {
        "home".into()
    } else {
        id.to_string()
    }
}

/// The path for a page that was at `old`, a path of item names below the start item.
pub(super) fn new_path(old: &str, id: Uuid) -> SitePath {
    let mut segments = Vec::new();
    for name in old.split('/').filter(|name| !name.is_empty()) {
        let segment = ids::path_segment(name);
        segments.push(if segment.is_empty() {
            id.to_string()[..8].to_owned()
        } else {
            segment
        });
    }
    let parse = |segments: &[String]| SitePath::parse(&format!("/{}", segments.join("/")));
    parse(&segments).unwrap_or_else(|| {
        // The first segment is one the server needs, such as `media`.
        if let Some(first) = segments.first_mut() {
            first.push_str("-page");
        }
        parse(&segments)
            .unwrap_or_else(|| SitePath::parse(&format!("/{id}")).unwrap_or_else(SitePath::root))
    })
}

/// Makes addresses that Sitecore answers alike equal: case, spaces, hyphens, extension
/// and percent-encoding do not count.
pub(super) fn fold(path: &str) -> String {
    let path = path.trim_matches('/');
    let path = match path.rsplit_once('.') {
        Some((path, "aspx" | "html")) => path,
        _ => path,
    };
    let decoded = url::form_urlencoded::parse(path.replace('+', "%2B").as_bytes())
        .next()
        .map_or_else(String::new, |(key, value)| match value.is_empty() {
            true => key.into_owned(),
            false => format!("{key}={value}"),
        });
    decoded.to_lowercase().replace([' ', '_'], "-")
}

/// Percent-encodes what an address may not hold. What is encoded already stays.
pub(super) fn encode(address: &str) -> String {
    let mut result = String::with_capacity(address.len());
    for c in address.chars() {
        if c.is_ascii_graphic()
            && !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}')
        {
            result.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                result.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_addresses() {
        let id = Uuid::nil();
        for (old, new) in [
            ("", "/"),
            ("/Nyheder/Løn og Å", "/nyheder/loen-og-aa"),
            ("/a_b/C-d, e!", "/a_b/c-d-e"),
            ("/Media/x", "/media-page/x"),
            ("/東京", "/00000000"),
        ] {
            assert_eq!(new_path(old, id), new, "{old}");
        }
        assert_eq!(fold("/Nyheder/L%C3%B8n og.aspx"), fold("nyheder/løn-og/"));
        assert_eq!(encode("/løn og?a=1#b%20"), "/l%C3%B8n%20og?a=1#b%20");
        assert!(is_within(
            "/sitecore/Content/home/a",
            "/sitecore/content/Home"
        ));
        assert!(!is_within(
            "/sitecore/content/homes",
            "/sitecore/content/home"
        ));
    }
}
