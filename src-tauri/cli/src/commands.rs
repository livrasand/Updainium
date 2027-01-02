use std::time::Duration;

use crate::args::{Cli, DEFAULT_PAGE_SIZE};
use crate::contract::{App, Envelope, ErrorBody, ErrorCode, ListData};
use crate::{ipc, output, state};

fn timeout(cli: &Cli) -> Duration {
    Duration::from_secs(cli.timeout)
}

pub fn add(cli: &Cli, url: &str) -> Result<i32, ErrorBody> {
    let parsed = url::parse(url).ok_or_else(|| {
        ErrorBody::new(
            ErrorCode::InvalidUrl,
            format!("'{url}' is not a valid http(s) repository URL."),
        )
    })?;
    if parsed.scheme != "http" && parsed.scheme != "https" {
        return Err(ErrorBody::new(
            ErrorCode::UnsupportedProvider,
            format!("'{url}' must use http or https."),
        ));
    }

    if let Some(name) = cli.profile.as_deref() {
        let switched = ipc::request(
            "profile_switch",
            Some(serde_json::json!({ "name": name })),
            timeout(cli),
            !cli.no_launch,
        )?;
        if !switched.ok {
            output::print(&switched, cli.json, cli.quiet, cli.verbose);
            return Ok(exit_code_of(&switched));
        }
    }

    let envelope = ipc::request(
        "add",
        Some(serde_json::json!({ "url": url })),
        timeout(cli),
        !cli.no_launch,
    )?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn list(
    cli: &Cli,
    filter: &Option<String>,
    page: u32,
    page_size: u32,
) -> Result<i32, ErrorBody> {
    let mut apps = match cli.profile.as_deref() {
        Some(name) => state::load_profile_apps(name)?,
        None => state::load_apps()?,
    };
    apply_filter(&mut apps, filter.as_deref())?;
    finish_list(cli, list_from(apps, page, page_size))
}

pub fn search(cli: &Cli, query: &str, page: u32, page_size: u32) -> Result<i32, ErrorBody> {
    let needle = query.to_lowercase();
    let apps: Vec<App> = state::load_apps()?
        .into_iter()
        .filter(|app| {
            app.repo.to_lowercase().contains(&needle)
                || app.url.to_lowercase().contains(&needle)
                || app
                    .asset_name
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&needle)
        })
        .collect();
    finish_list(
        cli,
        ListData {
            query: Some(query.to_string()),
            ..list_from(apps, page, page_size)
        },
    )
}

pub fn review(cli: &Cli) -> Result<i32, ErrorBody> {
    let apps: Vec<App> = state::load_apps()?
        .into_iter()
        .filter(|app| app.update_available)
        .collect();
    finish_list(cli, list_from(apps, 1, DEFAULT_PAGE_SIZE))
}

fn list_from(apps: Vec<App>, page: u32, page_size: u32) -> ListData {
    let total = apps.len();
    let start = ((page.saturating_sub(1)) as usize) * page_size as usize;
    let apps = apps
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    ListData {
        query: None,
        apps,
        page,
        page_size,
        total,
        has_more: (start + page_size as usize) < total,
    }
}

fn finish_list(cli: &Cli, data: ListData) -> Result<i32, ErrorBody> {
    let envelope = Envelope::success(
        "list.v1",
        serde_json::to_value(&data).expect("list serializes"),
    );
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(0)
}

pub fn status(cli: &Cli) -> Result<i32, ErrorBody> {
    let attempt = ipc::request("status", None, timeout(cli), false);
    let envelope = match attempt {
        Ok(envelope) => envelope,
        Err(_) => {
            let catalog = state::load_apps().unwrap_or_default();
            let pending = catalog.iter().filter(|app| app.update_available).count();
            let detections: Vec<serde_json::Value> = catalog
                .iter()
                .filter(|app| {
                    app.installed_version_source.is_some()
                        || app.installed_version_detection_source.is_some()
                        || app.installed_version_detected_at.is_some()
                })
                .map(|app| {
                    let source = if app.installed_version_source.as_deref() == Some("manual") {
                        app.installed_version_source.as_deref()
                    } else {
                        app.installed_version_detection_source
                            .as_deref()
                            .or(app.installed_version_source.as_deref())
                    };
                    serde_json::json!({
                        "id": &app.id,
                        "repo": &app.repo,
                        "source": source,
                        "confidence": app.installed_version_detection_confidence.as_deref(),
                        "detectedAt": app.installed_version_detected_at.as_deref(),
                    })
                })
                .collect();
            Envelope::success(
                "status.v1",
                serde_json::json!({
                    "instance": false,
                    "appVersion": serde_json::Value::Null,
                    "contractVersion": crate::contract::SCHEMA_VERSION,
                    "catalogSize": catalog.len(),
                    "pendingUpdates": pending,
                    "distribution": state::distribution(),
                    "detections": detections,
                }),
            )
        }
    };
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn cache_clear(cli: &Cli) -> Result<i32, ErrorBody> {
    let envelope = ipc::request("cache_clear", None, timeout(cli), false)?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn check(cli: &Cli, identifier: Option<&str>) -> Result<i32, ErrorBody> {
    let apps = state::load_apps()?;
    let args = match identifier {
        None => serde_json::json!({}),
        Some(value) => {
            let id = apps
                .iter()
                .find(|app| app.id == value || app.url == value)
                .map(|app| app.id.clone())
                .ok_or_else(|| {
                    ErrorBody::new(
                        ErrorCode::AppNotFound,
                        format!("No tracked application matches '{value}'."),
                    )
                    .with_details(serde_json::json!({ "identifier": value }))
                })?;
            serde_json::json!({ "id": id })
        }
    };
    let envelope = ipc::request("check", Some(args), timeout(cli), !cli.no_launch)?;
    output::print(
        &envelope,
        cli.json,
        cli.quiet,
        cli.verbose || identifier.is_some(),
    );
    Ok(exit_code_of(&envelope))
}

pub fn log(
    cli: &Cli,
    app_id: &Option<String>,
    limit: &Option<u32>,
    export: &Option<String>,
    clear: bool,
    global: bool,
    operation: &Option<String>,
) -> Result<i32, ErrorBody> {
    if clear {
        if let Some(id) = app_id {
            let args = serde_json::json!({ "appId": id });
            let envelope = ipc::request("log_clear", Some(args), timeout(cli), !cli.no_launch)?;
            output::print(&envelope, cli.json, cli.quiet, cli.verbose);
            return Ok(exit_code_of(&envelope));
        } else {
            return Err(ErrorBody::new(
                ErrorCode::UsageError,
                "log --clear requires an app ID".to_string(),
            ));
        }
    }

    if export.is_some() {
        if let Some(id) = app_id {
            let format = export.as_deref().unwrap_or("json");
            let args = serde_json::json!({
                "appId": id,
                "format": format
            });
            let envelope = ipc::request("log_export", Some(args), timeout(cli), !cli.no_launch)?;
            output::print(&envelope, cli.json, cli.quiet, cli.verbose);
            return Ok(exit_code_of(&envelope));
        } else {
            return Err(ErrorBody::new(
                ErrorCode::UsageError,
                "log --export requires an app ID".to_string(),
            ));
        }
    }

    if global {
        if operation.is_some() {
            return Err(ErrorBody::new(
                ErrorCode::UsageError,
                "--filter can only be used with an app ID".to_string(),
            ));
        }
        let limit_val = limit.unwrap_or(50);
        let args = serde_json::json!({ "limit": limit_val });
        let envelope = ipc::request("log_global", Some(args), timeout(cli), !cli.no_launch)?;
        output::print(&envelope, cli.json, cli.quiet, cli.verbose);
        return Ok(exit_code_of(&envelope));
    }

    if let Some(id) = app_id {
        let limit_val = limit.unwrap_or(50);
        let args = serde_json::json!({
            "appId": id,
            "limit": limit_val,
            "operation": operation
        });
        let envelope = ipc::request("log", Some(args), timeout(cli), !cli.no_launch)?;
        output::print(&envelope, cli.json, cli.quiet, cli.verbose);
        Ok(exit_code_of(&envelope))
    } else {
        Err(ErrorBody::new(
            ErrorCode::UsageError,
            "Usage: upd log <app-id> [--limit N] [--filter operation=<name>] [--export csv|json] or upd log --global [--limit N]"
                .to_string(),
        ))
    }
}

fn exit_code_of(envelope: &Envelope) -> i32 {
    match &envelope.error {
        Some(error) => error.code.exit_code(),
        None => 0,
    }
}

fn apply_filter(apps: &mut Vec<App>, filter: Option<&str>) -> Result<(), ErrorBody> {
    let Some(filter) = filter else { return Ok(()) };
    for pair in filter.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let Some((key, value)) = pair.split_once('=') else {
            return Err(ErrorBody::new(
                ErrorCode::UsageError,
                format!("Filter '{pair}' must be key=value."),
            ));
        };
        match (key.trim(), value.trim()) {
            ("update", "available") => apps.retain(|app| app.update_available),
            ("update", "none") => apps.retain(|app| !app.update_available),
            ("channel", "stable") => apps.retain(|app| app.update_channel == "stable"),
            ("channel", "pre-release") => apps.retain(|app| app.update_channel == "pre-release"),
            ("state", "enabled") => apps.retain(|app| !app.disabled),
            ("state", "disabled") => apps.retain(|app| app.disabled),
            ("state", "favorite") => apps.retain(|app| app.favorite),
            ("state", "discontinued") => apps.retain(|app| app.discontinued),
            (key, _) => {
                return Err(ErrorBody::new(
                    ErrorCode::UsageError,
                    format!("Unknown filter key '{key}'."),
                ))
            }
        }
    }
    Ok(())
}

mod url {
    pub struct ParsedUrl<'a> {
        pub scheme: &'a str,
    }

    pub fn parse(value: &str) -> Option<ParsedUrl<'_>> {
        let (scheme, rest) = value.split_once("://")?;
        if scheme.is_empty()
            || rest.is_empty()
            || !rest.starts_with(|character: char| character.is_ascii_alphanumeric())
        {
            return None;
        }
        Some(ParsedUrl { scheme })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, installed: Option<&str>, latest: Option<&str>) -> App {
        App {
            id: id.to_string(),
            repo: format!("owner/{id}"),
            url: format!("https://github.com/owner/{id}"),
            provider: "github".to_string(),
            latest_version: latest.map(str::to_string),
            installed_version: installed.map(str::to_string),
            installed_version_source: None,
            installed_version_detection_source: None,
            installed_version_detection_confidence: None,
            installed_version_detected_at: None,
            update_available: crate::version::has_update(installed, latest, false),
            update_channel: "stable".to_string(),
            release_date: None,
            checked_at: None,
            check_failed: false,
            disabled: false,
            favorite: false,
            discontinued: false,
            asset_name: None,
        }
    }

    #[test]
    fn list_from_paginates() {
        let apps: Vec<App> = (0..5)
            .map(|index| app(&index.to_string(), Some("1.0.0"), Some("1.0.0")))
            .collect();
        let data = list_from(apps, 2, 2);
        assert_eq!(data.total, 5);
        assert_eq!(data.apps.len(), 2);
        assert_eq!(data.apps[0].id, "2");
        assert!(data.has_more);
    }

    #[test]
    fn list_from_last_page_has_no_more() {
        let apps: Vec<App> = (0..4)
            .map(|index| app(&index.to_string(), None, None))
            .collect();
        let data = list_from(apps, 2, 2);
        assert!(!data.has_more);
        assert_eq!(data.apps.len(), 2);
    }

    #[test]
    fn filter_by_update() {
        let mut apps = vec![
            app("a", Some("1.0.0"), Some("2.0.0")),
            app("b", Some("1.0.0"), Some("1.0.0")),
        ];
        apply_filter(&mut apps, Some("update=available")).expect("filters");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "a");
    }

    #[test]
    fn filter_combinations_and_errors() {
        let mut apps = vec![
            app("a", Some("1.0.0"), Some("2.0.0")),
            app("b", Some("1.0.0"), Some("1.0.0")),
        ];
        apps[1].disabled = true;
        apply_filter(&mut apps, Some("update=none, state=disabled")).expect("filters");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "b");

        let mut apps = vec![app("a", None, None)];
        assert!(apply_filter(&mut apps, Some("update= sometimes")).is_err());
        assert!(apply_filter(&mut apps, Some("bogus=1")).is_err());
    }

    #[test]
    fn url_validation_accepts_http_only() {
        assert!(url::parse("https://github.com/owner/repo").is_some());
        assert!(url::parse("http://example.com/app").is_some());
        assert_eq!(
            url::parse("updainium://add").expect("parses").scheme,
            "updainium"
        );
        assert!(url::parse("file:///etc/passwd").is_none());
        assert!(url::parse("not a url").is_none());
    }
}
