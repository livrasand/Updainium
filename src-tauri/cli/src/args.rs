#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Add {
        url: String,
    },
    List {
        filter: Option<String>,
        page: u32,
        page_size: u32,
    },
    Search {
        query: String,
        page: u32,
        page_size: u32,
    },
    Check {
        identifier: Option<String>,
    },
    Review,
    Status,
    CacheClear,
    ProfileList,
    ProfileCurrent,
    ProfileInfo {
        name: String,
    },
    ProfileSwitch {
        name: String,
    },
    ProfileCreate {
        name: String,
        profile_type: String,
        subtype: Option<String>,
    },
    ProfileRename {
        old_name: String,
        new_name: String,
    },
    ProfileDelete {
        name: String,
    },
    ProfileExport {
        name: String,
    },
    ProfileImport {
        file_path: String,
    },
    Log {
        app_id: Option<String>,
        limit: Option<u32>,
        export: Option<String>,
        clear: bool,
        global: bool,
        operation: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct Cli {
    pub command: Command,
    pub json: bool,
    pub quiet: bool,
    pub verbose: bool,
    pub help: bool,
    pub version: bool,
    pub no_launch: bool,
    pub timeout: u64,
    pub profile: Option<String>,
}

impl Cli {
    pub fn parse(argv: impl IntoIterator<Item = String>) -> Result<Cli, UsageError> {
        let argv: Vec<String> = argv.into_iter().collect();
        let mut json = false;
        let mut quiet = false;
        let mut verbose = false;
        let mut help = false;
        let mut version = false;
        let mut no_launch = false;
        let mut timeout: Option<u64> = None;
        let mut positional: Vec<String> = Vec::new();
        let mut filter: Option<String> = None;
        let mut page: Option<u32> = None;
        let mut page_size: Option<u32> = None;
        let mut profile: Option<String> = None;

        let mut index = 0;
        while index < argv.len() {
            let argument = argv[index].as_str();
            match argument {
                "--json" => json = true,
                "--quiet" | "-q" => quiet = true,
                "--verbose" | "-v" => verbose = true,
                "--help" | "-h" => help = true,
                "--version" => version = true,
                "--no-launch" => no_launch = true,
                "--timeout" => {
                    let Some(value) = argv.get(index + 1) else {
                        return Err(UsageError::new("--timeout requires a value in seconds."));
                    };
                    timeout = Some(parse_number(value, "--timeout")?);
                    index += 1;
                }
                "--filter" => {
                    let Some(value) = argv.get(index + 1) else {
                        return Err(UsageError::new(
                            "--filter requires a value like update=available.",
                        ));
                    };
                    filter = Some(value.clone());
                    index += 1;
                }
                "--page" => {
                    let Some(value) = argv.get(index + 1) else {
                        return Err(UsageError::new("--page requires a 1-based page number."));
                    };
                    page = Some(parse_number(value, "--page")? as u32);
                    index += 1;
                }
                "--page-size" => {
                    let Some(value) = argv.get(index + 1) else {
                        return Err(UsageError::new(
                            "--page-size requires a value between 1 and 500.",
                        ));
                    };
                    page_size = Some(parse_number(value, "--page-size")? as u32);
                    index += 1;
                }
                "--profile" => {
                    let Some(value) = argv.get(index + 1) else {
                        return Err(UsageError::new("--profile requires a profile name."));
                    };
                    profile = Some(value.clone());
                    index += 1;
                }
                _ if argument.starts_with('-') && argument != "-" => {
                    return Err(UsageError::new(&format!("Unknown flag '{argument}'.")));
                }
                _ => positional.push(argument.to_string()),
            }
            index += 1;
        }

        let command = positional.first().map(String::as_str);
        let rest = &positional[1.min(positional.len())..];

        if help || version {
            return Ok(Cli {
                command: Command::Status,
                json,
                quiet,
                verbose,
                help,
                version,
                no_launch,
                timeout: timeout.unwrap_or(DEFAULT_TIMEOUT),
                profile: None,
            });
        }

        let command = match command {
            Some("add") => {
                if rest.len() != 1 {
                    return Err(UsageError::new("Usage: upd add <repository-url>"));
                }
                Command::Add {
                    url: rest[0].clone(),
                }
            }
            Some("list") => {
                if !rest.is_empty() {
                    return Err(UsageError::new(
                        "upd list does not take positional arguments.",
                    ));
                }
                Command::List {
                    filter,
                    page: page.unwrap_or(1),
                    page_size: page_size.unwrap_or(DEFAULT_PAGE_SIZE),
                }
            }
            Some("search") => {
                if rest.len() != 1 {
                    return Err(UsageError::new("Usage: upd search <query>"));
                }
                Command::Search {
                    query: rest[0].clone(),
                    page: page.unwrap_or(1),
                    page_size: page_size.unwrap_or(DEFAULT_PAGE_SIZE),
                }
            }
            Some("check") => {
                if rest.len() > 1 {
                    return Err(UsageError::new("Usage: upd check [<id-or-url>]"));
                }
                Command::Check {
                    identifier: rest.first().cloned(),
                }
            }
            Some("review") => {
                if !rest.is_empty() {
                    return Err(UsageError::new(
                        "upd review does not take positional arguments.",
                    ));
                }
                Command::Review
            }
            Some("status") => {
                if !rest.is_empty() {
                    return Err(UsageError::new(
                        "upd status does not take positional arguments.",
                    ));
                }
                Command::Status
            }
            Some("cache") => {
                if rest.len() != 1 || rest[0] != "clear" {
                    return Err(UsageError::new("Usage: upd cache clear"));
                }
                Command::CacheClear
            }
            Some("profile") => {
                if rest.is_empty() {
                    return Err(UsageError::new(
                        "Usage: upd profile <list|current|info|switch|create|rename|delete|export|import>",
                    ));
                }
                match rest[0].as_str() {
                    "list" => Command::ProfileList,
                    "current" => Command::ProfileCurrent,
                    "info" => {
                        if rest.len() != 2 {
                            return Err(UsageError::new("Usage: upd profile info <name>"));
                        }
                        Command::ProfileInfo {
                            name: rest[1].clone(),
                        }
                    }
                    "switch" => {
                        if rest.len() != 2 {
                            return Err(UsageError::new("Usage: upd profile switch <name>"));
                        }
                        Command::ProfileSwitch {
                            name: rest[1].clone(),
                        }
                    }
                    "create" => {
                        if rest.len() < 3 || rest.len() > 4 {
                            return Err(UsageError::new(
                                "Usage: upd profile create <name> <workflow|platform> [subtype]",
                            ));
                        }
                        Command::ProfileCreate {
                            name: rest[1].clone(),
                            profile_type: rest[2].clone(),
                            subtype: rest.get(3).cloned(),
                        }
                    }
                    "rename" => {
                        if rest.len() != 3 {
                            return Err(UsageError::new("Usage: upd profile rename <old-name> <new-name>"));
                        }
                        Command::ProfileRename {
                            old_name: rest[1].clone(),
                            new_name: rest[2].clone(),
                        }
                    }
                    "delete" => {
                        if rest.len() != 2 {
                            return Err(UsageError::new("Usage: upd profile delete <name>"));
                        }
                        Command::ProfileDelete {
                            name: rest[1].clone(),
                        }
                    }
                    "export" => {
                        if rest.len() != 2 {
                            return Err(UsageError::new("Usage: upd profile export <name>"));
                        }
                        Command::ProfileExport {
                            name: rest[1].clone(),
                        }
                    }
                    "import" => {
                        if rest.len() != 2 {
                            return Err(UsageError::new("Usage: upd profile import <file-path>"));
                        }
                        Command::ProfileImport {
                            file_path: rest[1].clone(),
                        }
                    }
                    other => {
                        return Err(UsageError::new(&format!(
                            "Unknown profile subcommand '{other}'."
                        )));
                    }
                }
            }
            Some("log") => {
                let mut limit: Option<u32> = None;
                let mut export: Option<String> = None;
                let mut clear = false;
                let mut global = false;
                let mut operation: Option<String> = None;
                let mut app_id: Option<String> = None;
                let mut i = 0;
                while i < rest.len() {
                    match rest[i].as_str() {
                        "--limit" => {
                            if i + 1 >= rest.len() {
                                return Err(UsageError::new("--limit requires a number."));
                            }
                            limit = Some(parse_number(&rest[i + 1], "--limit")? as u32);
                            i += 2;
                        }
                        "--export" => {
                            if i + 1 >= rest.len() {
                                return Err(UsageError::new("--export requires csv or json."));
                            }
                            let fmt = rest[i + 1].as_str();
                            if fmt != "csv" && fmt != "json" {
                                return Err(UsageError::new("--export must be csv or json."));
                            }
                            export = Some(fmt.to_string());
                            i += 2;
                        }
                        "--clear" => {
                            clear = true;
                            i += 1;
                        }
                        "--global" => {
                            global = true;
                            i += 1;
                        }
                        "--filter" => {
                            if i + 1 >= rest.len() {
                                return Err(UsageError::new("--filter requires operation=<name>."));
                            }
                            let value = rest[i + 1].as_str();
                            let Some(name) = value.strip_prefix("operation=") else {
                                return Err(UsageError::new("--filter only supports operation=<name>."));
                            };
                            if !["check", "download", "install", "update", "uninstall", "error"].contains(&name) {
                                return Err(UsageError::new(
                                    "operation must be one of: check, download, install, update, uninstall, error.",
                                ));
                            }
                            operation = Some(name.to_string());
                            i += 2;
                        }
                        arg if arg.starts_with('-') => {
                            return Err(UsageError::new(&format!("Unknown flag '{arg}'.")));
                        }
                        _ => {
                            if app_id.is_none() && !global {
                                app_id = Some(rest[i].clone());
                            }
                            i += 1;
                        }
                    }
                }
                Command::Log {
                    app_id,
                    limit,
                    export,
                    clear,
                    global,
                    operation,
                }
            }
            Some(other) => {
                return Err(UsageError::new(&format!(
                    "Unknown command '{other}'. Run 'upd --help' for usage."
                )));
            }
            None => {
                return Err(UsageError::new(
                    "Missing command. Run 'upd --help' for usage.",
                ))
            }
        };

        let timeout = timeout.unwrap_or(DEFAULT_TIMEOUT);
        if !(1..=3600).contains(&timeout) {
            return Err(UsageError::new(
                "--timeout must be between 1 and 3600 seconds.",
            ));
        }
        if !(1..=500).contains(&page_size.unwrap_or(DEFAULT_PAGE_SIZE)) {
            return Err(UsageError::new("--page-size must be between 1 and 500."));
        }
        if page.is_some_and(|value| value == 0) {
            return Err(UsageError::new("--page must be 1 or greater."));
        }

        Ok(Cli {
            command,
            json,
            quiet,
            verbose,
            help,
            version,
            no_launch,
            timeout,
            profile,
        })
    }
}

pub const DEFAULT_TIMEOUT: u64 = 10;
pub const DEFAULT_PAGE_SIZE: u32 = 100;

#[derive(Debug)]
pub struct UsageError {
    message: String,
}

impl UsageError {
    fn new(message: &str) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

impl From<UsageError> for crate::contract::ErrorBody {
    fn from(error: UsageError) -> Self {
        Self {
            code: crate::contract::ErrorCode::UsageError,
            message: error.message,
            retriable: false,
            details: None,
        }
    }
}

fn parse_number(value: &str, flag: &str) -> Result<u64, UsageError> {
    value.parse::<u64>().map_err(|_| {
        UsageError::new(&format!(
            "{flag} expects a non-negative integer, got '{value}'."
        ))
    })
}

pub fn help_text() -> String {
    format!(
        "upd {} - Updainium command-line interface

USAGE:
    upd <command> [arguments] [flags]

COMMANDS:
    add <repository-url>      Queue an application to be added; Updainium opens
                              for confirmation.
    list                      List tracked applications.
                              Flags: --filter <k=v,...> --page <n> --page-size <n>
                              Filters: update=available|none, channel=stable|pre-release,
                                       state=enabled|disabled|favorite|discontinued
    search <query>            Search tracked applications by name or repository.
                              Flags: --page <n> --page-size <n> --profile <name>
    check [<id-or-url>]       Check one application, or every enabled application,
                              for updates. Uses the network.
    review                    List applications with an update available.
    status                    Show instance status. Use --verbose for detection details.
    cache clear               Clear the installed-version detection cache.
                              Requires a running Updainium instance.

FLAGS:
    --json                    Machine-readable JSON output (contract envelope).
    --quiet                   Suppress non-essential output.
    --verbose                 Show extra detail such as application ids.
    --timeout <seconds>       Wait up to this long for the Updainium instance (1-3600, default 10).
    --no-launch               Never start Updainium; fail with INSTANCE_NOT_RUNNING instead.
    --version                 Print version information.
    --help                    Print this help.

More information: https://github.com/livrasand/Updainium/blob/master/docs/integration/contract.md
",
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Cli, UsageError> {
        Cli::parse(arguments.iter().map(|value| value.to_string()))
    }

    #[test]
    fn parses_add_with_url() {
        let cli = parse(&["add", "https://github.com/owner/repo"]).expect("parses");
        assert_eq!(
            cli.command,
            Command::Add {
                url: "https://github.com/owner/repo".to_string()
            }
        );
        assert!(!cli.json);
        assert_eq!(cli.timeout, DEFAULT_TIMEOUT);
    }

    #[test]
    fn parses_list_with_flags() {
        let cli = parse(&[
            "list",
            "--json",
            "--filter",
            "update=available",
            "--page",
            "2",
            "--page-size",
            "10",
        ])
        .expect("parses");
        match cli.command {
            Command::List {
                filter,
                page,
                page_size,
            } => {
                assert_eq!(filter.as_deref(), Some("update=available"));
                assert_eq!(page, 2);
                assert_eq!(page_size, 10);
            }
            other => panic!("unexpected command {other:?}"),
        }
        assert!(cli.json);
    }

    #[test]
    fn parses_search_query_with_spaces() {
        let cli = parse(&["search", "libre office"]).expect("parses");
        assert_eq!(
            cli.command,
            Command::Search {
                query: "libre office".to_string(),
                page: 1,
                page_size: 100
            }
        );
    }

    #[test]
    fn parses_check_without_identifier() {
        let cli = parse(&["check"]).expect("parses");
        assert_eq!(cli.command, Command::Check { identifier: None });
    }

    #[test]
    fn parses_check_with_identifier() {
        let cli = parse(&["check", "https://github.com/owner/repo"]).expect("parses");
        assert_eq!(
            cli.command,
            Command::Check {
                identifier: Some("https://github.com/owner/repo".to_string())
            }
        );
    }

    #[test]
    fn parses_cache_clear() {
        let cli = parse(&["cache", "clear"]).expect("parses");
        assert_eq!(cli.command, Command::CacheClear);
        assert!(parse(&["cache"]).is_err());
        assert!(parse(&["cache", "other"]).is_err());
    }

    #[test]
    fn parses_global_flags() {
        let cli = parse(&[
            "--json",
            "--quiet",
            "--no-launch",
            "--timeout",
            "30",
            "status",
        ])
        .expect("parses");
        assert!(cli.json && cli.quiet && cli.no_launch);
        assert_eq!(cli.timeout, 30);
    }

    #[test]
    fn help_and_version_short_circuit() {
        let cli = parse(&["--help"]).expect("parses");
        assert!(cli.help);
        assert!(!matches!(cli.command, Command::Add { .. }));
        let cli = parse(&["--version", "--json"]).expect("parses");
        assert!(cli.version && cli.json);
    }

    #[test]
    fn rejects_unknown_command() {
        assert!(parse(&["frobnicate"]).is_err());
    }

    #[test]
    fn rejects_missing_command() {
        assert!(parse(&[]).is_err());
    }

    #[test]
    fn rejects_add_without_url() {
        assert!(parse(&["add"]).is_err());
        assert!(parse(&["add", "a", "b"]).is_err());
    }

    #[test]
    fn rejects_unknown_flag() {
        assert!(parse(&["--wat", "list"]).is_err());
    }

    #[test]
    fn rejects_out_of_range_timeout() {
        assert!(parse(&["--timeout", "0", "status"]).is_err());
        assert!(parse(&["--timeout", "3601", "status"]).is_err());
        assert!(parse(&["--timeout", "abc", "status"]).is_err());
    }

    #[test]
    fn rejects_out_of_range_page_size() {
        assert!(parse(&["--page-size", "501", "list"]).is_err());
        assert!(parse(&["--page", "0", "list"]).is_err());
    }
}
