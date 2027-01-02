use crate::contract::{App, Envelope};

pub fn print(envelope: &Envelope, json: bool, quiet: bool, verbose: bool) {
    if json {
        println!(
            "{}",
            serde_json::to_string(envelope).expect("envelope serializes")
        );
        return;
    }
    if quiet {
        return;
    }
    print_human(envelope, verbose);
}

fn print_human(envelope: &Envelope, verbose: bool) {
    if !envelope.ok {
        if let Some(error) = &envelope.error {
            eprintln!("{error}");
        }
        return;
    }
    match envelope.kind.as_str() {
        "list.v1" => print_list(envelope, verbose),
        "status.v1" => print_status(envelope, verbose),
        "cache.v1" => println!("Detection cache cleared."),
        "ack.v1" => println!("Queued. Updainium is waiting for your confirmation."),
        _ => println!(
            "{}",
            serde_json::to_string_pretty(&envelope.data).unwrap_or_default()
        ),
    }
}

fn print_list(envelope: &Envelope, verbose: bool) {
    let Some(apps) = envelope.data.get("apps").and_then(|value| value.as_array()) else {
        return;
    };
    let total = envelope
        .data
        .get("total")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    if apps.is_empty() {
        println!("No applications match.");
        return;
    }
    for value in apps {
        if let Ok(app) = serde_json::from_value::<App>(value.clone()) {
            println!("{}", format_app(&app, verbose));
        }
    }
    let has_more = envelope
        .data
        .get("hasMore")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if has_more {
        println!("Showing {} of {total}. Use --page to see more.", apps.len());
    }
}

fn format_app(app: &App, verbose: bool) -> String {
    let mut line = match (
        app.installed_version.as_deref(),
        app.latest_version.as_deref(),
    ) {
        (Some(installed), Some(latest)) if app.update_available => {
            format!("{}  {installed} -> {latest}  [update available]", app.repo)
        }
        (Some(installed), Some(latest)) => {
            format!("{}  {installed} ({latest} is current)", app.repo)
        }
        (None, Some(latest)) => format!("{}  not installed  (latest {latest})", app.repo),
        (Some(installed), None) => format!("{}  {installed}  [no release data]", app.repo),
        (None, None) => format!("{}  [no version data]", app.repo),
    };
    if app.disabled {
        line.push_str("  [disabled]");
    }
    if app.favorite {
        line.push_str("  [favorite]");
    }
    if app.discontinued {
        line.push_str("  [discontinued]");
    }
    if verbose {
        line.push_str(&format!("  id={}", app.id));
        if let Some(source) = &app.installed_version_source {
            line.push_str(&format!("  version-source={source}"));
        }
        if let Some(source) = &app.installed_version_detection_source {
            line.push_str(&format!("  detection-source={source}"));
        }
        if let Some(confidence) = &app.installed_version_detection_confidence {
            line.push_str(&format!("  confidence={confidence}"));
        }
        if let Some(detected_at) = &app.installed_version_detected_at {
            line.push_str(&format!("  detected-at={detected_at}"));
        }
    }
    line
}

fn print_status(envelope: &Envelope, verbose: bool) {
    let data = &envelope.data;
    let instance = data
        .get("instance")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if !instance {
        println!("Updainium is not running.");
        if verbose {
            print_detection_details(data);
        }
        return;
    }
    if let Some(version) = data.get("appVersion").and_then(|value| value.as_str()) {
        println!("Updainium {version}");
    }
    if let Some(size) = data.get("catalogSize").and_then(|value| value.as_u64()) {
        println!(
            "{size} tracked application{}.",
            if size == 1 { "" } else { "s" }
        );
    }
    if let Some(pending) = data.get("pendingUpdates").and_then(|value| value.as_u64()) {
        println!(
            "{pending} update{} available.",
            if pending == 1 { "" } else { "s" }
        );
    }
    if verbose {
        if let Some(contract) = data.get("contractVersion").and_then(|value| value.as_str()) {
            println!("Contract {contract}");
        }
        if let Some(distribution) = data.get("distribution").and_then(|value| value.as_str()) {
            println!("Distribution: {distribution}");
        }
        print_detection_details(data);
    }
}

fn print_detection_details(data: &serde_json::Value) {
    let Some(detections) = data.get("detections").and_then(|value| value.as_array()) else {
        return;
    };
    if detections.is_empty() {
        println!("No detection details.");
        return;
    }
    println!("Detection details:");
    for detection in detections {
        let repo = detection
            .get("repo")
            .and_then(|value| value.as_str())
            .unwrap_or("unknown");
        let source = detection
            .get("source")
            .and_then(|value| value.as_str())
            .unwrap_or("unknown");
        let mut line = format!("  {repo}  source={source}");
        if let Some(confidence) = detection.get("confidence").and_then(|value| value.as_str()) {
            line.push_str(&format!("  confidence={confidence}"));
        }
        if let Some(detected_at) = detection.get("detectedAt").and_then(|value| value.as_str()) {
            line.push_str(&format!("  detected-at={detected_at}"));
        }
        println!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbose_app_includes_detection_details() {
        let app: App = serde_json::from_value(serde_json::json!({
            "id": "app-1",
            "repo": "owner/app",
            "url": "https://github.com/owner/app",
            "provider": "github",
            "latestVersion": "2.0.0",
            "installedVersion": "1.0.0",
            "installedVersionSource": "detected",
            "installedVersionDetectionSource": "homebrew",
            "installedVersionDetectionConfidence": "high",
            "installedVersionDetectedAt": "2026-01-02T03:04:05Z",
            "updateAvailable": true,
            "updateChannel": "stable",
            "releaseDate": null,
            "checkedAt": null,
            "checkFailed": false,
            "disabled": false,
            "favorite": false,
            "discontinued": false,
            "assetName": null
        }))
        .expect("app JSON");
        let line = format_app(&app, true);
        assert!(line.contains("version-source=detected"));
        assert!(line.contains("detection-source=homebrew"));
        assert!(line.contains("confidence=high"));
        assert!(line.contains("detected-at=2026-01-02T03:04:05Z"));
    }
}
