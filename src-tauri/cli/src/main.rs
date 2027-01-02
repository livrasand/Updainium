mod args;
mod commands;
mod contract;
mod ipc;
mod output;
mod profiles_cli;
mod state;
mod version;

use args::{Cli, Command};
use contract::ErrorBody;

fn main() {
    let cli = match Cli::parse(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("{error}");
            eprintln!("Run 'upd --help' for usage.");
            std::process::exit(contract::ErrorCode::UsageError.exit_code());
        }
    };
    if cli.help {
        print!("{}", args::help_text());
        return;
    }
    if cli.version {
        println!(
            "upd {} (contract {})",
            env!("CARGO_PKG_VERSION"),
            contract::SCHEMA_VERSION
        );
        return;
    }
    match run(&cli) {
        Ok(()) => {}
        Err(error) => {
            if !cli.json {
                eprintln!("{error}");
            } else {
                println!(
                    "{}",
                    serde_json::to_string(&contract::Envelope::failure(error.clone()))
                        .expect("envelope serializes")
                );
            }
            std::process::exit(error.code.exit_code());
        }
    }
}

fn run(cli: &Cli) -> Result<(), ErrorBody> {
    let code = match &cli.command {
        Command::Add { url } => commands::add(cli, url)?,
        Command::List {
            filter,
            page,
            page_size,
        } => commands::list(cli, filter, *page, *page_size)?,
        Command::Search {
            query,
            page,
            page_size,
        } => commands::search(cli, query, *page, *page_size)?,
        Command::Check { identifier } => commands::check(cli, identifier.as_deref())?,
        Command::Review => commands::review(cli)?,
        Command::Status => commands::status(cli)?,
        Command::CacheClear => commands::cache_clear(cli)?,
        Command::ProfileList => profiles_cli::list_profiles(cli)?,
        Command::ProfileCurrent => profiles_cli::get_current_profile(cli)?,
        Command::ProfileInfo { name } => profiles_cli::get_profile_info(cli, name)?,
        Command::ProfileSwitch { name } => profiles_cli::switch_profile(cli, name)?,
        Command::ProfileCreate {
            name,
            profile_type,
            subtype,
        } => profiles_cli::create_profile(cli, name, profile_type, subtype.as_deref())?,
        Command::ProfileRename {
            old_name,
            new_name,
        } => profiles_cli::rename_profile(cli, old_name, new_name)?,
        Command::ProfileDelete { name } => profiles_cli::delete_profile(cli, name)?,
        Command::ProfileExport { name } => profiles_cli::export_profile(cli, name)?,
        Command::ProfileImport { file_path } => profiles_cli::import_profile(cli, file_path)?,
        Command::Log {
            app_id,
            limit,
            export,
            clear,
            global,
            operation,
        } => commands::log(cli, app_id, limit, export, *clear, *global, operation)?,
    };
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}
