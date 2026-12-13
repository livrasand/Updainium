use crate::contract::{App, Envelope};

/// Prints an envelope: JSON mode emits exactly the contract document; human
/// mode prints readable text and keeps `--quiet` to essentials.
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
    }
}
