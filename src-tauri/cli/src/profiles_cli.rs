use crate::args::Cli;
use crate::contract::{Envelope, ErrorBody, ErrorCode};
use crate::{ipc, output};
use std::io::{self, IsTerminal, Write};
use std::time::Duration;

fn timeout(cli: &Cli) -> Duration {
    Duration::from_secs(cli.timeout)
}

pub fn list_profiles(cli: &Cli) -> Result<i32, ErrorBody> {
    let envelope = ipc::request("profile_list", None, timeout(cli), !cli.no_launch)?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn get_current_profile(cli: &Cli) -> Result<i32, ErrorBody> {
    let envelope = ipc::request("profile_current", None, timeout(cli), !cli.no_launch)?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn get_profile_info(cli: &Cli, name: &str) -> Result<i32, ErrorBody> {
    let envelope = ipc::request(
        "profile_info",
        Some(serde_json::json!({ "name": name })),
        timeout(cli),
        !cli.no_launch,
    )?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn switch_profile(cli: &Cli, name: &str) -> Result<i32, ErrorBody> {
    let envelope = ipc::request(
        "profile_switch",
        Some(serde_json::json!({ "name": name })),
        timeout(cli),
        !cli.no_launch,
    )?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn create_profile(
    cli: &Cli,
    name: &str,
    profile_type: &str,
    subtype: Option<&str>,
) -> Result<i32, ErrorBody> {
    if profile_type != "workflow" && profile_type != "platform" {
        return Err(ErrorBody::new(
            ErrorCode::UsageError,
            format!("Type must be 'workflow' or 'platform', got '{profile_type}'."),
        ));
    }

    let mut payload = serde_json::json!({
        "name": name,
        "type": profile_type
    });

    if let Some(st) = subtype {
        if profile_type == "workflow" {
            payload["workflowType"] = serde_json::json!(st);
        } else {
            payload["platform"] = serde_json::json!(st);
        }
    }

    let envelope =
        ipc::request("profile_create", Some(payload), timeout(cli), !cli.no_launch)?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn rename_profile(cli: &Cli, old_name: &str, new_name: &str) -> Result<i32, ErrorBody> {
    let envelope = ipc::request(
        "profile_rename",
        Some(serde_json::json!({
            "oldName": old_name,
            "newName": new_name
        })),
        timeout(cli),
        !cli.no_launch,
    )?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn delete_profile(cli: &Cli, name: &str) -> Result<i32, ErrorBody> {
    if !cli.json && io::stdin().is_terminal() {
        print!("Delete profile \"{name}\"? Type yes to confirm: ");
        io::stdout().flush().ok();
        let mut answer = String::new();
        io::stdin().read_line(&mut answer).ok();
        if answer.trim() != "yes" {
            println!("Cancelled.");
            return Ok(1);
        }
    }
    let envelope = ipc::request(
        "profile_delete",
        Some(serde_json::json!({ "name": name })),
        timeout(cli),
        !cli.no_launch,
    )?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

pub fn export_profile(cli: &Cli, name: &str) -> Result<i32, ErrorBody> {
    let mut envelope = ipc::request(
        "profile_export",
        Some(serde_json::json!({ "name": name })),
        timeout(cli),
        !cli.no_launch,
    )?;
    if envelope.ok {
        let content = envelope.data["content"].as_str().unwrap_or_default();
        let file_name = format!("profile-{}.json", safe_file_stem(name));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file_name)
            .and_then(|mut file| std::io::Write::write_all(&mut file, content.as_bytes()))
            .map_err(|error| {
                ErrorBody::new(ErrorCode::OperationFailed, format!("Could not write '{file_name}': {error}."))
            })?;
        envelope.data = serde_json::json!({ "file": file_name });
    }
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

fn safe_file_stem(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect()
}

pub fn import_profile(cli: &Cli, file_path: &str) -> Result<i32, ErrorBody> {
    let content = std::fs::read_to_string(file_path).map_err(|error| {
        ErrorBody::new(ErrorCode::UsageError, format!("Could not read '{file_path}': {error}."))
    })?;
    let envelope = ipc::request(
        "profile_import",
        Some(serde_json::json!({ "content": content })),
        timeout(cli),
        !cli.no_launch,
    )?;
    output::print(&envelope, cli.json, cli.quiet, cli.verbose);
    Ok(exit_code_of(&envelope))
}

fn exit_code_of(envelope: &Envelope) -> i32 {
    if envelope.ok { 0 } else { 1 }
}
