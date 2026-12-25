//! Reads who could see an item in Sitecore, so that a conversion can name what was not for
//! everyone. Sitecore keeps the rules in `__Security`, as in
//! `ar|extranet\Member|pe|+item:read|pd|+item:read|`: an account, then rights for the item
//! (`pe`), for what is below it (`pd`) or for both (`p*`). `+` allows, `-` denies, and `!`
//! stops rights from above.

use super::export::{Export, Item, SECURITY};

#[derive(Debug, PartialEq)]
pub(super) enum Readers {
    Everyone,
    /// Visitors who had not signed in could not read it.
    SignedIn,
    /// Rules name these roles or users of the site. Who is in them is not in the export.
    Named(Vec<String>),
}

/// When rules disagree this leans towards `SignedIn`: a needless warning costs a look, and a
/// missing one could publish what was private.
pub(super) fn readers(export: &Export, item: &Item) -> Readers {
    let mut path = item.path.as_str();
    let mut holder = Some(item);
    let mut is_allowed = false;
    let mut is_blocked = false;
    let mut named = Vec::new();
    loop {
        let rules = holder.and_then(|holder| export.system(holder, SECURITY));
        for (account, scope, right) in rules.into_iter().flat_map(rules_of) {
            let own_scope = if path == item.path { "pe" } else { "pd" };
            if scope != own_scope && scope != "p*" {
                continue;
            }
            let Some((sign, "*" | "item:*" | "item:read")) = right.split_at_checked(1) else {
                continue;
            };
            let (domain, name) = account.rsplit_once('\\').unwrap_or(("", account));
            if ["everyone", "anonymous", "*"].contains(&name.to_lowercase().as_str()) {
                match sign {
                    "-" => return Readers::SignedIn,
                    "+" => is_allowed = true,
                    "!" => is_blocked = true,
                    _ => {}
                }
            } else if !name.eq_ignore_ascii_case("creator-owner")
                // Its accounts are editors, who sign in to Sitecore itself.
                && !domain.eq_ignore_ascii_case("sitecore")
                && sign != "^"
                && !named.iter().any(|other| other == account)
            {
                named.push(account.to_owned());
            }
        }
        if is_blocked {
            break;
        }
        match path.rsplit_once('/') {
            Some((above, _)) if !above.is_empty() => path = above,
            _ => break,
        }
        holder = export.at_path(path);
    }
    if is_blocked && !is_allowed {
        Readers::SignedIn
    } else if named.is_empty() {
        Readers::Everyone
    } else {
        Readers::Named(named)
    }
}

/// The account, scope and right of each rule.
fn rules_of(security: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut parts = security.split('|').map(str::trim);
    let (mut account, mut scope) = ("", "");
    std::iter::from_fn(move || {
        loop {
            match parts.next()? {
                "ar" | "au" => (account, scope) = (parts.next()?, ""),
                part @ ("pe" | "pd" | "p*") => scope = part,
                "" => {}
                right => return Some((account, scope, right)),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_reach_down_until_inheritance_stops() {
        let security = |rules: &str| {
            format!(
                "SharedFields:\n- ID: \"{SECURITY}\"\n  Hint: __Security\n  Value: |\n    {rules}\n"
            )
        };
        let show = |above: &str, own: &str| {
            let dir = tempfile::tempdir().unwrap();
            // The item between the two is not in the export.
            for (n, path, rules) in [(1, "/sitecore/a", above), (2, "/sitecore/a/b/c", own)] {
                let id = uuid::Uuid::from_u128(n);
                let text = format!(
                    "ID: \"{id}\"\nParent: \"{id}\"\nTemplate: \"{id}\"\nPath: {path}\n{}",
                    security(rules)
                );
                std::fs::write(dir.path().join(format!("{n}.yml")), text).unwrap();
            }
            let export = Export::read(dir.path(), "da").unwrap();
            readers(&export, export.at_path("/sitecore/a/b/c").unwrap())
        };
        let member = || Readers::Named(vec!["extranet\\Member".into()]);
        for (above, own, expected) in [
            ("", "", Readers::Everyone),
            (
                "",
                r"au|extranet\Anonymous|pe|-item:read|",
                Readers::SignedIn,
            ),
            (
                "",
                r"au|extranet\Anonymous|pd|-item:read|",
                Readers::Everyone,
            ),
            (
                "",
                r"au|extranet\Anonymous|pe|-item:write|",
                Readers::Everyone,
            ),
            (
                r"au|extranet\Anonymous|pd|-item:read|",
                "",
                Readers::SignedIn,
            ),
            (
                r"au|extranet\Anonymous|p*|-item:read|",
                "",
                Readers::SignedIn,
            ),
            (
                r"au|extranet\Anonymous|pe|-item:read|",
                "",
                Readers::Everyone,
            ),
            // What the ribbon's Remove Inherit writes, alone and beside a new right.
            ("", "ar|Everyone|pe|!*|pd|!*|", Readers::SignedIn),
            ("", "ar|Everyone|pe|!*|+item:read|", Readers::Everyone),
            (
                r"au|extranet\Anonymous|pd|-item:read|",
                "ar|Everyone|pe|!*|+item:read|",
                Readers::Everyone,
            ),
            // The allowed role does not open it for everyone.
            (
                "ar|Everyone|pd|!*|",
                r"ar|extranet\Member|pe|+item:read|",
                Readers::SignedIn,
            ),
            ("", r"ar|extranet\Member|pe|+item:read|", member()),
            (r"ar|extranet\Member|pd|-item:read|", "", member()),
            (
                "",
                r"ar|sitecore\Author|pe|-item:read|pd|-item:read|",
                Readers::Everyone,
            ),
        ] {
            assert_eq!(show(above, own), expected, "{above} / {own}");
        }
    }
}
