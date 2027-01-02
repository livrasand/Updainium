use std::cmp::Ordering;

pub fn has_update(installed: Option<&str>, latest: Option<&str>, disabled: bool) -> bool {
    if disabled {
        return false;
    }
    let (Some(installed), Some(latest)) = (installed, latest) else {
        return false;
    };
    compare_versions(latest, installed) == Some(Ordering::Greater)
}

fn extract_version_numbers(value: &str) -> Option<Vec<u64>> {
    let parse = |text: &str| {
        text.split(|character: char| !character.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.parse().ok())
            .collect::<Vec<u64>>()
    };
    let text = value.trim();
    let text = text
        .strip_prefix('v')
        .or_else(|| text.strip_prefix('V'))
        .unwrap_or(text);
    let end = text.find(['-', '+']).unwrap_or(text.len());
    let parts = parse(&text[..end]);
    if !parts.is_empty() {
        return Some(parts);
    }
    let parts = parse(value);
    (!parts.is_empty()).then_some(parts)
}

fn prerelease(value: &str) -> &str {
    let text = value.trim();
    let text = text
        .strip_prefix('v')
        .or_else(|| text.strip_prefix('V'))
        .unwrap_or(text);
    let Some(start) = text.find('-') else {
        return "";
    };
    if text.find('+').is_some_and(|plus| plus < start) {
        return "";
    }
    let rest = &text[start + 1..];
    let end = rest.find('+').unwrap_or(rest.len());
    rest[..end].trim()
}

fn compare_prerelease(left: &str, right: &str) -> Ordering {
    let mut left = left.split('.');
    let mut right = right.split('.');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left), Some(right)) => {
                let ordering = match (left.parse::<u64>(), right.parse::<u64>()) {
                    (Ok(left), Ok(right)) => left.cmp(&right),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => left.cmp(right),
                };
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
        }
    }
}

fn compare_versions(left: &str, right: &str) -> Option<Ordering> {
    let left_parts = extract_version_numbers(left)?;
    let right_parts = extract_version_numbers(right)?;
    for index in 0..left_parts.len().max(right_parts.len()) {
        let left_part = left_parts.get(index).copied().unwrap_or(0);
        let right_part = right_parts.get(index).copied().unwrap_or(0);
        if left_part != right_part {
            return Some(left_part.cmp(&right_part));
        }
    }
    let left_prerelease = prerelease(left);
    let right_prerelease = prerelease(right);
    match (left_prerelease.is_empty(), right_prerelease.is_empty()) {
        (true, true) => Some(Ordering::Equal),
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (false, false) => Some(compare_prerelease(left_prerelease, right_prerelease)),
    }
}

pub fn update_channel(channel: Option<&str>) -> &'static str {
    match channel.map(str::trim) {
        Some("pre-release") => "pre-release",
        _ => "stable",
    }
}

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
    use std::cmp::Ordering;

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
    fn handles_prerelease_order_and_build_metadata() {
        assert_eq!(
            compare_versions("1.0.0-alpha", "1.0.0-beta"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_versions("1.0.0-beta.2", "1.0.0-beta.10"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_versions("1.0.0-rc.1", "1.0.0"),
            Some(Ordering::Less)
        );
        assert_eq!(compare_versions("v1.8.1", "1.8.1.0"), Some(Ordering::Equal));
        assert_eq!(
            compare_versions("1.0.0+build1", "1.0.0+build2"),
            Some(Ordering::Equal)
        );
        assert_eq!(
            compare_versions("1.0.0-beta+build1", "1.0.0-beta+build2"),
            Some(Ordering::Equal)
        );
    }

    #[test]
    fn detects_prerelease_updates_and_ignores_build_metadata() {
        assert!(has_update(Some("1.0.0-beta"), Some("1.0.0"), false));
        assert!(!has_update(Some("1.0.0"), Some("1.0.0-beta"), false));
        assert!(has_update(Some("1.0.0-alpha"), Some("1.0.0-beta"), false));
        assert!(!has_update(
            Some("1.0.0+build1"),
            Some("1.0.0+build2"),
            false
        ));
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
        assert_eq!(url::host("https://GitHub.com/owner/repo"), "GitHub.com");
        assert_eq!(provider_for_url("https://GitHub.com/owner/repo"), "github");
    }
}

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
