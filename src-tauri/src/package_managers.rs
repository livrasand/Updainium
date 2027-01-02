use std::process::{Command, Output};
use std::sync::mpsc;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct Spec {
    probe: Vec<String>,
    query: Vec<String>,
    update: Vec<String>,
    elevated: bool,
    parse: fn(&str, &str) -> Option<String>,
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| part.to_string()).collect()
}

pub(crate) fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-' | '@'))
}

fn spec(manager: &str, package: &str) -> Result<Spec, String> {
    let spec = match manager {
        "homebrew" => Spec {
            probe: argv(&["brew", "--version"]),
            query: argv(&["brew", "list", "--versions", package]),
            update: argv(&["brew", "upgrade", package]),
            elevated: false,
            parse: second_field_of_line,
        },
        "apt" => Spec {
            probe: argv(&["apt-get", "--version"]),
            query: argv(&["dpkg-query", "-W", "-f=${Version}", package]),
            update: argv(&["apt-get", "install", "--only-upgrade", "-y", package]),
            elevated: true,
            parse: whole_output,
        },
        "pacman" => Spec {
            probe: argv(&["pacman", "--version"]),
            query: argv(&["pacman", "-Q", package]),
            update: argv(&["pacman", "-S", "--noconfirm", package]),
            elevated: true,
            parse: second_field_of_line,
        },
        "dnf" => Spec {
            probe: argv(&["dnf", "--version"]),
            query: argv(&["rpm", "-q", "--qf", "%{VERSION}-%{RELEASE}", package]),
            update: argv(&["dnf", "upgrade", "-y", package]),
            elevated: true,
            parse: whole_output,
        },
        "apk" => Spec {
            probe: argv(&["apk", "--version"]),
            query: argv(&["apk", "info", "-v", package]),
            update: argv(&["apk", "add", "--upgrade", package]),
            elevated: true,
            parse: version_after_name,
        },
        "nix" => Spec {
            probe: argv(&["nix-env", "--version"]),
            query: argv(&["nix-env", "-q", package]),
            update: argv(&["nix-env", "-u", package]),
            elevated: false,
            parse: version_after_name,
        },
        "winget" => Spec {
            probe: argv(&["winget", "--version"]),
            query: argv(&["winget", "list", "--exact", "--query", package]),
            update: argv(&[
                "winget",
                "upgrade",
                "--exact",
                "--query",
                package,
                "--silent",
                "--accept-source-agreements",
                "--accept-package-agreements",
            ]),
            elevated: false,
            parse: winget_version,
        },
        "choco" => Spec {
            probe: argv(&["choco", "--version"]),
            query: argv(&["choco", "list", "--local-only", "--exact", "--limit-output", package]),
            update: argv(&["choco", "upgrade", package, "-y"]),
            elevated: false,
            parse: choco_version,
        },
        "asdf" => Spec {
            probe: argv(&["asdf", "--version"]),
            query: argv(&["asdf", "current", package]),
            update: argv(&["asdf", "install", package, "latest"]),
            elevated: false,
            parse: asdf_version,
        },
        "mise" => Spec {
            probe: argv(&["mise", "--version"]),
            query: argv(&["mise", "current", package]),
            update: argv(&["mise", "upgrade", package]),
            elevated: false,
            parse: first_token_of_output,
        },
        _ => return Err(format!("Unknown package manager: {manager}")),
    };
    Ok(spec)
}

fn validated_spec(manager: &str, package: &str) -> Result<Spec, String> {
    if !valid_package_name(package) {
        return Err(format!("Invalid package name: {package}"));
    }
    spec(manager, package)
}

pub(crate) fn second_field_of_line(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.first() == Some(&name) {
            fields.get(1).map(|field| field.to_string())
        } else {
            None
        }
    })
}

fn whole_output(output: &str, _name: &str) -> Option<String> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn first_token_of_output(output: &str, _name: &str) -> Option<String> {
    output
        .split_whitespace()
        .next()
        .map(|token| token.to_string())
}

pub(crate) fn version_after_name(output: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}-");
    output.lines().find_map(|line| {
        line.trim()
            .strip_prefix(&prefix)
            .filter(|version| !version.is_empty())
            .map(|version| version.to_string())
    })
}

fn choco_version(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let mut parts = line.split('|');
        if parts.next() == Some(name) {
            parts.next().map(|version| version.to_string())
        } else {
            None
        }
    })
}

fn winget_version(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.first() != Some(&name) {
            return None;
        }
        let id_index = fields.iter().position(|field| field.contains('.'))?;
        fields.get(id_index + 1).map(|version| version.to_string())
    })
}

fn asdf_version(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.first() == Some(&name) {
            fields
                .get(1)
                .filter(|version| *version != &"______")
                .map(|version| version.to_string())
        } else {
            None
        }
    })
}

fn shell_quote(part: &str) -> String {
    format!("'{}'", part.replace('\'', "'\\''"))
}

fn elevated_argv(argv: &[String]) -> Vec<String> {
    if cfg!(target_os = "macos") {
        let command = argv
            .iter()
            .map(|part| shell_quote(part))
            .collect::<Vec<_>>()
            .join(" ");
        let escaped = command.replace('\\', "\\\\").replace('"', "\\\"");
        vec![
            "osascript".to_string(),
            "-e".to_string(),
            format!("do shell script \"{escaped}\" with administrator privileges"),
        ]
    } else if cfg!(target_os = "linux") {
        std::iter::once("pkexec".to_string())
            .chain(argv.iter().cloned())
            .collect()
    } else {
        argv.to_vec()
    }
}

pub(crate) fn run_command(argv: &[String], timeout: Option<Duration>) -> Result<Output, String> {
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);

    match timeout {
        None => command.output().map_err(|error| error.to_string()),
        Some(limit) => {
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(command.output());
            });
            receiver
                .recv_timeout(limit)
                .map_err(|_| "Timed out".to_string())?
                .map_err(|error| error.to_string())
        }
    }
}

#[tauri::command]
pub async fn detect_package_manager(
    manager: String,
    package_name: String,
) -> Result<Option<String>, String> {
    let spec = validated_spec(&manager, &package_name)?;
    tauri::async_runtime::spawn_blocking(move || {
        let probe_ok = matches!(
            run_command(&spec.probe, Some(QUERY_TIMEOUT)),
            Ok(ref output) if output.status.success()
        );
        if !probe_ok {
            return Ok(None);
        }
        match run_command(&spec.query, Some(QUERY_TIMEOUT)) {
            Ok(output) if output.status.success() => Ok((spec.parse)(
                &String::from_utf8_lossy(&output.stdout),
                package_name.as_str(),
            )),
            _ => Ok(None),
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn update_package_manager(
    manager: String,
    package_name: String,
) -> Result<String, String> {
    let spec = validated_spec(&manager, &package_name)?;
    let argv = if spec.elevated {
        elevated_argv(&spec.update)
    } else {
        spec.update
    };
    tauri::async_runtime::spawn_blocking(move || {
        let output = run_command(&argv, None)?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if output.status.success() {
            Ok(stdout)
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(if stderr.is_empty() { stdout } else { stderr })
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_package_names_that_could_inject_options_or_shell() {
        assert!(valid_package_name("neovim"));
        assert!(valid_package_name("python@3.12"));
        assert!(valid_package_name("libc++"));
        assert!(!valid_package_name(""));
        assert!(!valid_package_name("-rf"));
        assert!(!valid_package_name("jq; rm -rf /"));
        assert!(!valid_package_name("$(whoami)"));
        assert!(!valid_package_name(&"a".repeat(129)));
    }

    #[test]
    fn rejects_unknown_manager() {
        assert!(spec("yum-but-not-really", "jq").is_err());
    }

    #[test]
    fn apt_update_uses_argument_list_without_shell() {
        let spec = validated_spec("apt", "jq").unwrap();
        assert_eq!(spec.update, argv(&["apt-get", "install", "--only-upgrade", "-y", "jq"]));
        assert!(spec.elevated);
    }

    #[test]
    fn parses_homebrew_versions() {
        assert_eq!(
            second_field_of_line("jq 1.8.1 1.8.2\n", "jq"),
            Some("1.8.1".to_string())
        );
        assert_eq!(second_field_of_line("other 1.0\n", "jq"), None);
    }

    #[test]
    fn parses_choco_limit_output() {
        assert_eq!(choco_version("jq|1.8.2\n", "jq"), Some("1.8.2".to_string()));
    }

    #[test]
    fn parses_apk_and_nix_versions() {
        assert_eq!(
            version_after_name("jq-1.7.1-r0\n", "jq"),
            Some("1.7.1-r0".to_string())
        );
        assert_eq!(version_after_name("", "jq"), None);
    }

    #[test]
    fn parses_asdf_and_ignores_missing_versions() {
        assert_eq!(asdf_version("nodejs 20.1.0 /home/u/.tool-versions\n", "nodejs"), Some("20.1.0".to_string()));
        assert_eq!(asdf_version("nodejs ______ No version set\n", "nodejs"), None);
    }
}
