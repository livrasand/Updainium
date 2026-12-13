/// Mirrors `hasUpdate` in `src/routes/+page.svelte`, which is the logic the
/// GUI uses in its list views: a plain numeric comparison of the version
/// number parts. The channel-aware comparison in `versionComparison.ts`
/// applies to the update flow inside the GUI, not to this projection.
pub fn has_update(installed: Option<&str>, latest: Option<&str>, disabled: bool) -> bool {
    if disabled {
        return false;
    }
    let (Some(installed), Some(latest)) = (installed, latest) else {
        return false;
    };
    let Some(installed_parts) = extract_version_numbers(installed) else {
        return false;
    };
    let Some(latest_parts) = extract_version_numbers(latest) else {
        return false;
    };
    for index in 0..installed_parts.len().max(latest_parts.len()) {
        let installed_part = installed_parts.get(index).copied().unwrap_or(0);
        let latest_part = latest_parts.get(index).copied().unwrap_or(0);
        if latest_part != installed_part {
            return latest_part > installed_part;
        }
    }
    false
}

fn extract_version_numbers(value: &str) -> Option<Vec<u64>> {
    let parts: Vec<u64> = value
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    (!parts.is_empty()).then_some(parts)
}

/// The persisted `updateChannel`, falling back to the stable default the
/// application uses when the field is absent.
pub fn update_channel(channel: Option<&str>) -> &'static str {
    match channel.map(str::trim) {
        Some("pre-release") => "pre-release",
        _ => "stable",
    }
}

/// Best-effort provider derivation from the repository URL host, matching the
/// built-in provider hosts (`src/lib/providers`).
pub fn provider_for_url(url: &str) -> String {
    let host = url::host(url).to_ascii_lowercase();
    if host == "github.com" || host.ends_with(".github.com") {
        "github".to_string()
    } else if host.contains("gitlab") {
        "gitlab".to_string()
    } else {
        "gitea".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_updates_like_the_gui() {
        assert!(has_update(Some("2.0.1"), Some("2.1.0"), false));
        assert!(has_update(Some("2.0"), Some("2.0.1"), false));
        assert!(has_update(Some("1.9.9"), Some("2.0.0-beta"), false));
        assert!(!has_update(Some("2.1.0"), Some("2.1.0"), false));
        assert!(!has_update(Some("2.2.0"), Some("2.1.0"), false));
        assert!(!has_update(Some("2.0.1"), Some("2.1.0"), true));
        assert!(!has_update(None, Some("2.1.0"), false));
        assert!(!has_update(Some("2.0.1"), None, false));
        assert!(!has_update(Some("unknown"), Some("2.1.0"), false));
    }

    #[test]
    fn handles_version_prefixes_and_gaps() {
        assert!(has_update(Some("v1.2.3"), Some("1.10.0"), false));
        assert!(has_update(Some("1.2"), Some("1.2.0.1"), false));
        assert!(!has_update(Some("1.2.0.1"), Some("1.2"), false));
    }

    #[test]
    fn normalizes_channels() {
        assert_eq!(update_channel(None), "stable");
        assert_eq!(update_channel(Some("stable")), "stable");
        assert_eq!(update_channel(Some("pre-release")), "pre-release");
        assert_eq!(update_channel(Some("unknown")), "stable");
    }

    #[test]
    fn maps_providers_from_hosts() {
        assert_eq!(provider_for_url("https://github.com/owner/repo"), "github");
        assert_eq!(provider_for_url("https://gitlab.com/owner/repo"), "gitlab");
        assert_eq!(provider_for_url("https://codeberg.org/owner/repo"), "gitea");
        assert_eq!(
            provider_for_url("https://git.example.com/owner/repo"),
            "gitea"
        );
    }

    #[test]
    fn host_extraction_is_lenient() {
        assert_eq!(url::host("not a url"), "");
        // Raw host keeps its case; `provider_for_url` normalizes it.
        assert_eq!(url::host("https://GitHub.com/owner/repo"), "GitHub.com");
        assert_eq!(provider_for_url("https://GitHub.com/owner/repo"), "github");
    }
}

/// Minimal URL host extraction so the CLI stays dependency-free.
mod url {
    pub fn host(value: &str) -> &str {
        let Some((scheme, rest)) = value.split_once("://") else {
            return "";
        };
        let _ = scheme;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        authority.rsplit('@').next().unwrap_or(authority)
    }
}
