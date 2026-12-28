//! The `baddiecore` program: reads the settings from the environment, starts the server, and
//! runs the commands, such as `pull`, `push` and `status`.
use std::{
    env,
    io::{BufRead, IsTerminal},
    net::SocketAddr,
    path::Path,
    time::Duration,
};

use axum::serve::ListenerExt;
use baddiecore::{
    AppState,
    auth::{self, sso::Sso},
    headless::ApiKeys,
    import, media, router, serialization, sitecore,
    webhooks::Webhooks,
};
use mysql::{Opts, Pool};
use tokio::sync::watch;

/// How long requests may take to finish once the server is told to stop.
const STOP_LIMIT: Duration = Duration::from_secs(3);

/// Gives buffers of 1 MB and more back to the system as soon as they are free. glibc raises
/// this limit by itself after the first few, and then each thread keeps what it used: 160 MB
/// after 21 copies of large photos, against 19 MB with this.
fn keep_memory_small() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: it takes no pointers.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 1024 * 1024);
    }
}

#[tokio::main]
async fn main() {
    keep_memory_small();
    let args: Vec<String> = env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|a| a == "pull" || a == "push" || a == "status")
    {
        serialization_cli(&args);
        return;
    }
    if args.first().is_some_and(|a| a == "import" || a == "export") {
        package_cli(&args).await;
        return;
    }
    if args.first().is_some_and(|a| a == "sitecore") {
        sitecore_cli(&args[1..]);
        return;
    }
    if args.first().is_some_and(|a| a == "reset-admin") {
        reset_admin_cli(&args[1..]);
        return;
    }
    if args.first().is_some_and(|a| a == "--help" || a == "-h") {
        print_serialization_help();
        return;
    }
    if args.first().is_some_and(|a| a == "--version") {
        println!("baddiecore {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if !args.is_empty() {
        cli_fail("unknown command; use --help, or no arguments to start the server");
    }
    let stop = stop_signal();
    let bind = bind_address(setting("BADDIE_BIND"), setting("PORT"));
    let address: SocketAddr = bind
        .parse()
        .unwrap_or_else(|_| cli_fail("BADDIE_BIND is invalid"));
    let db = setting("DATABASE_URL")
        .unwrap_or_else(|| cli_fail("DATABASE_URL is required and must be a MySQL URL"));
    let static_dir = setting("BADDIE_STATIC").unwrap_or_else(|| "web/dist".into());
    let headless = ApiKeys::new(
        setting("BADDIE_CONTENT_API_KEY"),
        setting("BADDIE_COMPONENT_API_KEY"),
    )
    .and_then(|keys| keys.with_preview_url(setting("BADDIE_PREVIEW_URL")))
    .unwrap_or_else(|e| cli_fail(&format!("headless configuration failed: {e}")));
    let webhooks = Webhooks::new(
        setting("BADDIE_WEBHOOK_URL"),
        setting("BADDIE_WEBHOOK_SECRET"),
        setting("BADDIE_REVIEW_WEBHOOK_URL"),
    )
    .unwrap_or_else(|e| cli_fail(&format!("webhook configuration failed: {e}")));
    let admin_password = setting("BADDIE_ADMIN_PASSWORD");
    let media = media_store();
    let sso = Sso::new(setting)
        .unwrap_or_else(|e| cli_fail(&format!("single sign-on configuration failed: {e}")));
    if let Some(sso) = &sso {
        println!(
            "single sign-on is on; its redirect URI is {}",
            sso.redirect_uri()
        );
    }
    tokio::select! {
        () = baddiecore::wait_for_mysql(&db) => {}
        () = told_to_stop(stop.clone()) => return,
    }
    let secure_cookie = auth::secure_cookie_from_env();
    let state = AppState::open_with_sso(&db, admin_password, secure_cookie, media, sso)
        .unwrap_or_else(|e| cli_fail(&format!("startup failed: {e}")))
        .with_headless_keys(headless)
        .with_language(setting("BADDIE_LANG").as_deref().unwrap_or("en"))
        .unwrap_or_else(|e| cli_fail(&e))
        .with_webhooks(webhooks)
        .with_mcp(
            setting("BADDIE_MCP").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")),
        );
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .unwrap_or_else(|e| cli_fail(&format!("bind failed: {e}")))
        // Streamed bodies such as static files are written after their headers.
        // Without TCP_NODELAY, Nagle holds those writes for the client's delayed
        // ACK, adding about 40 ms to every such response on a reused connection.
        .tap_io(|tcp| {
            if let Err(error) = tcp.set_nodelay(true) {
                eprintln!("could not set TCP_NODELAY: {error}");
            }
        });
    tokio::spawn(state.clone().publish_scheduled_pages());
    tokio::spawn(state.clone().deliver_webhooks());
    tokio::spawn(state.clone().confirm_members());
    tokio::spawn(state.clone().measure_images());
    tokio::spawn(state.clone().keep_files_in_place());
    println!("listening on {address}");
    let server = axum::serve(listener, router(state, Path::new(&static_dir)))
        .with_graceful_shutdown(told_to_stop(stop.clone()));
    tokio::select! {
        served = server => served.unwrap(),
        // One visitor who stopped reading would otherwise keep this server, which no longer
        // accepts connections, from making room for the next. Database jobs still finish.
        () = async {
            told_to_stop(stop).await;
            tokio::time::sleep(STOP_LIMIT).await;
        } => {}
    }
}

fn serialization_cli(args: &[String]) {
    let command = &args[0];
    let mut directory = None;
    let mut force = false;
    let mut dry_run = false;
    for arg in &args[1..] {
        match arg.as_str() {
            "--force" if command != "status" => force = true,
            "--dry-run" if command == "push" => dry_run = true,
            "-h" | "--help" => {
                print_serialization_help();
                return;
            }
            value if !value.starts_with('-') && directory.is_none() => directory = Some(value),
            _ => cli_fail("invalid arguments; use --help"),
        }
    }
    let directory = std::path::Path::new(directory.unwrap_or("baddiecore-content"));
    let pool = database();
    if command == "status" {
        match serialization::status(&pool, directory) {
            Ok(changes) => print_status(&changes),
            Err(e) => cli_fail(&format!("status failed: {e}")),
        }
        return;
    }
    let result = if command == "pull" {
        serialization::pull(&pool, directory, force)
    } else {
        serialization::push(&pool, directory, force, dry_run)
    };
    let sync = result.unwrap_or_else(|e| cli_fail(&format!("{command} failed: {e}")));
    let target = if command == "pull" {
        "the files"
    } else {
        "the database"
    };
    match sync.applied.len() {
        0 => println!("{command}: nothing to change in {target}"),
        n => println!(
            "{command}: {n} change{} {} {target}",
            if n == 1 { "" } else { "s" },
            if dry_run {
                "would be applied to"
            } else {
                "applied to"
            }
        ),
    }
    print_changes(&sync.applied);
    if !sync.pending.is_empty() {
        let (other, opposite) = if command == "pull" {
            ("the database", "push")
        } else {
            ("the files", "pull")
        };
        println!(
            "{} change{} only in {other}; run {opposite} to copy {}:",
            sync.pending.len(),
            if sync.pending.len() == 1 { "" } else { "s" },
            if sync.pending.len() == 1 {
                "it"
            } else {
                "them"
            },
        );
        print_changes(&sync.pending);
    }
}

fn database() -> Pool {
    let url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| cli_fail("DATABASE_URL is required and must be a MySQL URL"));
    let opts =
        Opts::from_url(&url).unwrap_or_else(|_| cli_fail("DATABASE_URL must be a MySQL URL"));
    Pool::new(opts).unwrap_or_else(|e| cli_fail(&format!("could not connect to MySQL: {e}")))
}

/// Hosts and Compose files often pass a setting they have no value for as empty.
fn setting(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn media_store() -> media::Store {
    media::open_store(setting("BADDIE_MEDIA_STORE").as_deref()).unwrap_or_else(|e| cli_fail(&e))
}

async fn package_cli(args: &[String]) {
    let importing = args[0] == "import";
    let mut apply = false;
    let mut force = false;
    let mut max_gb = import::DEFAULT_MAX_GB;
    let mut values = Vec::new();
    let mut args = args[1..].iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--apply" if importing => apply = true,
            "--force" if importing => force = true,
            "--max-size" if importing => {
                max_gb = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .filter(|gb| *gb > 0)
                    .unwrap_or_else(|| cli_fail("--max-size takes a whole number of GB"));
            }
            "-h" | "--help" => {
                print_serialization_help();
                return;
            }
            value if !value.starts_with('-') => values.push(value),
            _ => cli_fail("invalid arguments; use --help"),
        }
    }
    if !importing {
        let [path, file] = values[..] else {
            cli_fail("usage: baddiecore export <page path> <new package.zip>");
        };
        match import::export(&database(), &media_store(), path, file.as_ref()).await {
            Ok((pages, media)) => {
                println!("export: {pages} pages and {media} media files in {file}")
            }
            Err(e) => cli_fail(&format!("export failed: {e}")),
        }
        return;
    }
    let [file] = values[..] else {
        cli_fail("usage: baddiecore import <package.zip> [--apply] [--force] [--max-size <GB>]");
    };
    let outcome = import::import(
        &database(),
        &media_store(),
        file.as_ref(),
        apply,
        force,
        max_gb,
    )
    .await
    .unwrap_or_else(|e| cli_fail(&format!("import failed, nothing changed: {e}")));
    print_changes(&outcome.applied);
    if !outcome.kept.is_empty() {
        println!("Kept, because they were changed or deleted in the CMS (--force replaces them):");
        print_changes(&outcome.kept);
    }
    let count = |action| {
        outcome
            .applied
            .iter()
            .filter(|c| c.action == action)
            .count()
    };
    println!(
        "import: {} added, {} modified, {} unchanged, {} kept as they are in the CMS",
        count("added"),
        count("modified"),
        outcome.unchanged,
        outcome.kept.len()
    );
    if !apply {
        println!("Nothing was changed. Run again with --apply to import.");
    }
    if !outcome.misplaced.is_empty() {
        cli_fail(&format!(
            "everything above is imported, but the media store did not open or close these PDFs, so one for members may still be public. A running server tries again every ten minutes, or run the import again:\n  {}",
            outcome.misplaced.join("\n  ")
        ));
    }
}

const SITECORE_USAGE: &str = "usage:
  baddiecore sitecore map <export directory> <new mapping.yaml> --language da [--root <path>]
  baddiecore sitecore convert <export directory> <mapping.yaml> <new package.zip>";

fn sitecore_cli(args: &[String]) {
    let mut language = None;
    let mut root = None;
    let mut values = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--language" => language = args.next(),
            "--root" => root = args.next(),
            "-h" | "--help" => {
                print_serialization_help();
                return;
            }
            value if !value.starts_with('-') => values.push(value),
            _ => cli_fail(SITECORE_USAGE),
        }
    }
    match (values[..].split_first(), language) {
        (Some((&"map", [directory, file])), Some(language)) => {
            let root = root.map(String::as_str);
            let mapping = sitecore::map(directory.as_ref(), language, root)
                .unwrap_or_else(|e| cli_fail(&format!("sitecore map failed: {e}")));
            write_new(file, &mapping);
            println!(
                "Proposed a mapping in {file}. Edit it, then run baddiecore sitecore convert."
            );
        }
        (Some((&"convert", [directory, mapping, file])), None) if root.is_none() => {
            let report_file = format!("{file}.report.md");
            if std::path::Path::new(&report_file).exists() {
                cli_fail(&format!("{report_file} exists; move it first"));
            }
            let text = std::fs::read_to_string(mapping)
                .unwrap_or_else(|e| cli_fail(&format!("could not read {mapping}: {e}")));
            let report = sitecore::convert(directory.as_ref(), &text, file.as_ref())
                .unwrap_or_else(|e| cli_fail(&format!("sitecore convert failed: {e}")));
            write_new(&report_file, &report.to_text());
            println!(
                "{file} holds {} pages, {} shared items and {} media files.",
                report.pages, report.items, report.media
            );
            if report.restricted() > 0 {
                println!(
                    "WARNING: not every visitor could read {} of the pages, items and files in Sitecore. Those pages arrive for members only. Files are public at once, and shared items and components show wherever a page uses them.",
                    report.restricted()
                );
            }
            if report.missing() > 0 {
                println!("{} pieces of content are not in it:", report.missing());
                let kinds = report.summary();
                for (count, what) in kinds.iter().take(15) {
                    println!("  {count:>6}  {what}");
                }
                if kinds.len() > 15 {
                    println!("  and {} more kinds", kinds.len() - 15);
                }
            }
            let outside: usize = report.outside.values().sum();
            if outside > 0 {
                println!("Items and files elsewhere in the export that no page uses: {outside}.");
            }
            println!("{report_file} lists where. Next: baddiecore import {file}");
        }
        _ => cli_fail(SITECORE_USAGE),
    }
}

fn write_new(file: &str, text: &str) {
    std::fs::File::create_new(file)
        .and_then(|mut output| std::io::Write::write_all(&mut output, text.as_bytes()))
        .unwrap_or_else(|e| cli_fail(&format!("could not write {file}: {e}")));
}

fn reset_admin_cli(args: &[String]) {
    let [username] = args else {
        cli_fail("usage: baddiecore reset-admin <username>; reads the password from stdin");
    };
    let url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| cli_fail("DATABASE_URL is required and must be a MySQL URL"));
    let password = if std::io::stdin().is_terminal() {
        rpassword::prompt_password(format!("New password for {username}: "))
            .unwrap_or_else(|_| cli_fail("could not read the password"))
    } else {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .unwrap_or_else(|_| cli_fail("could not read the password"));
        line.trim_end_matches(['\r', '\n']).to_owned()
    };
    match baddiecore::reset_admin(&url, username, &password) {
        Ok(()) => {
            println!("{username} is an administrator with the new password; their sessions ended.")
        }
        Err(e) => cli_fail(&format!("reset-admin failed: {e}")),
    }
}

fn print_changes(changes: &[serialization::Change]) {
    for change in changes {
        println!("  {:<9} {}", change.action, change.path);
    }
}

fn print_status(changes: &[serialization::Change]) {
    use serialization::Side;
    if changes.is_empty() {
        println!("The database and the files are in sync.");
    }
    for (side, heading) in [
        (
            Side::Database,
            "Changed in the database; pull to copy them to the files:",
        ),
        (
            Side::Files,
            "Changed in the files; push to copy them to the database:",
        ),
        (
            Side::Both,
            "Changed in both; choose with pull --force (keep database) or push --force (keep files):",
        ),
    ] {
        let group: Vec<_> = changes.iter().filter(|c| c.side == side).cloned().collect();
        if !group.is_empty() {
            println!("{heading}");
            print_changes(&group);
        }
    }
}

fn print_serialization_help() {
    println!(
        "baddiecore
  Start the server. Its settings are environment variables; docs/settings.md lists them.

baddiecore status [directory]
  Show which component types, templates and item types changed in the database and in the files
  since the last pull or push.

baddiecore pull [directory] [--force]
  Copy database changes, including deletions, into the files. --force makes the files
  mirror the database, discarding file changes that were not pushed.

baddiecore push [directory] [--force] [--dry-run]
  Copy file changes, including deletions, into the database in one transaction. --force
  makes the database mirror the files, discarding database changes that were not pulled.
  --dry-run validates and rolls back.

baddiecore import <package.zip> [--apply] [--force] [--max-size <GB>]
  Show what installing a content package, media included, would change. --apply
  installs it as drafts, all or nothing. Importing again updates what an earlier import
  installed, except entries changed in the CMS since; --force replaces those too.
  A package may unpack to 2 GB, with 64 MB of text. --max-size raises both together.

baddiecore export <page path> <new package.zip>
  Write the page, every page below it and all they use, media included, to a package.
  Both use the media store that BADDIE_MEDIA_STORE names, as the server does.

baddiecore sitecore map <export directory> <new mapping.yaml> --language da [--root <path>]
  Propose what the templates and renderings in a Sitecore export should become. The export
  is a directory of YAML files from Sitecore Content Serialization or Unicorn.

baddiecore sitecore convert <export directory> <mapping.yaml> <new package.zip>
  Convert the export to a package for baddiecore import, with a report of everything the
  package does not hold. Neither command needs a database.

baddiecore reset-admin <username>
  Make <username> an administrator, adding the member if needed, and set its password.
  Prompts for the password, or reads one line from stdin when it is not a terminal.
  Use it to create the first account or to recover access.

baddiecore --version
  Print the version.

Pull and push stop when an item changed on both sides, until you choose a side with --force.
The database keeps one sync record, not one per checkout or Git branch. After switching
branches, files missing from that branch count as file-side deletions, so push deletes them
from the database. Use one export directory per database and run status before pushing.
Pages and shared items are not synced; move them with packages. The directory defaults to
baddiecore-content. DATABASE_URL must identify a directly accessible MySQL database."
    );
}

fn cli_fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2)
}

fn bind_address(bind: Option<String>, port: Option<String>) -> String {
    bind.unwrap_or_else(|| match port {
        Some(port) => format!("0.0.0.0:{port}"),
        None => "127.0.0.1:3000".into(),
    })
}

/// Turns true when the server is told to stop. Call it once, before the server starts: Tokio
/// keeps a signal from ending the program from then on, so one that nobody waits for is lost.
fn stop_signal() -> watch::Receiver<bool> {
    let (stop, stopped) = watch::channel(false);
    #[cfg(unix)]
    let told = {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate =
            signal(SignalKind::terminate()).expect("failed to install SIGTERM handler");
        let mut interrupt =
            signal(SignalKind::interrupt()).expect("failed to install SIGINT handler");
        async move {
            tokio::select! {
                _ = terminate.recv() => {},
                _ = interrupt.recv() => {},
            }
        }
    };
    #[cfg(not(unix))]
    let told = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    tokio::spawn(async move {
        told.await;
        let _ = stop.send(true);
    });
    stopped
}

async fn told_to_stop(mut stop: watch::Receiver<bool>) {
    let _ = stop.wait_for(|stopped| *stopped).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn railway_port_and_explicit_bind() {
        assert_eq!(bind_address(None, None), "127.0.0.1:3000");
        assert_eq!(bind_address(None, Some("8123".into())), "0.0.0.0:8123");
        assert_eq!(
            bind_address(Some("127.0.0.1:4567".into()), Some("8123".into())),
            "127.0.0.1:4567"
        );
    }
}
