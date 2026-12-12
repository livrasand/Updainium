#[cfg(target_os = "linux")]
use futures_util::StreamExt;
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(target_os = "linux")]
use tauri::Manager;
#[cfg(target_os = "linux")]
use zbus::zvariant::OwnedObjectPath;
#[cfg(target_os = "linux")]
use zbus::{Connection, MatchRule, MessageStream, Proxy};

#[cfg(target_os = "linux")]
const PK_DBUS_NAME: &str = "org.freedesktop.PackageKit";
#[cfg(target_os = "linux")]
const PK_DBUS_PATH: &str = "/org/freedesktop/PackageKit";
#[cfg(target_os = "linux")]
const PK_DBUS_INTERFACE: &str = "org.freedesktop.PackageKit";
#[cfg(target_os = "linux")]
const PK_TX_INTERFACE: &str = "org.freedesktop.PackageKit.Transaction";
#[cfg(target_os = "linux")]
const PK_TRANSACTION_TIMEOUT: Duration = Duration::from_secs(300);

#[cfg(target_os = "linux")]
const PK_ROLE_GET_DETAILS: u64 = 1 << 3;
#[cfg(target_os = "linux")]
const PK_ROLE_GET_PACKAGES: u64 = 1 << 5;
#[cfg(target_os = "linux")]
const PK_ROLE_GET_UPDATES: u64 = 1 << 9;
#[cfg(target_os = "linux")]
const PK_ROLE_INSTALL_FILES: u64 = 1 << 10;
#[cfg(target_os = "linux")]
const PK_ROLE_INSTALL_PACKAGES: u64 = 1 << 11;
#[cfg(target_os = "linux")]
const PK_ROLE_REMOVE_PACKAGES: u64 = 1 << 14;
#[cfg(target_os = "linux")]
const PK_ROLE_RESOLVE: u64 = 1 << 17;
#[cfg(target_os = "linux")]
const PK_ROLE_SEARCH_NAME: u64 = 1 << 21;
#[cfg(target_os = "linux")]
const PK_ROLE_UPDATE_PACKAGES: u64 = 1 << 22;

#[cfg(target_os = "linux")]
const PK_FILTER_NONE: u64 = 0;
#[cfg(target_os = "linux")]
const PK_FILTER_INSTALLED: u64 = 1 << 2;
#[cfg(target_os = "linux")]
const PK_TRANSACTION_FLAGS_NONE: u64 = 0;

#[cfg(target_os = "linux")]
const PK_EXIT_SUCCESS: u32 = 1;
#[cfg(target_os = "linux")]
const PK_EXIT_FAILED: u32 = 2;
#[cfg(target_os = "linux")]
const PK_EXIT_CANCELLED: u32 = 3;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct PackageKitRoles {
    pub get_packages: bool,
    pub resolve: bool,
    pub get_details: bool,
    pub get_updates: bool,
    pub search_name: bool,
    pub install_files: bool,
    pub install_packages: bool,
    pub remove_packages: bool,
    pub update_packages: bool,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct PackageKitPackage {
    pub package_id: String,
    pub name: String,
    pub version: String,
    pub arch: String,
    pub summary: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct PackageKitTransactionOutcome {
    pub success: bool,
    pub status: String,
    pub packages: Vec<PackageKitPackage>,
    pub error: Option<String>,
}

#[cfg(target_os = "linux")]
impl PackageKitPackage {
    fn from_id(package_id: &str, summary: String) -> Option<Self> {
        let mut fields = package_id.split(';');
        let name = fields.next()?.to_owned();
        let version = fields.next()?.to_owned();
        let arch = fields.next()?.to_owned();
        if name.is_empty() {
            return None;
        }
        Some(Self {
            package_id: package_id.to_owned(),
            name,
            version,
            arch,
            summary,
        })
    }
}

#[cfg(target_os = "linux")]
fn push_unique(packages: &mut Vec<PackageKitPackage>, package: PackageKitPackage) {
    if !packages
        .iter()
        .any(|existing| existing.package_id == package.package_id)
    {
        packages.push(package);
    }
}

#[cfg(target_os = "linux")]
fn role_flags(roles: u64) -> PackageKitRoles {
    PackageKitRoles {
        get_packages: roles & PK_ROLE_GET_PACKAGES != 0,
        resolve: roles & PK_ROLE_RESOLVE != 0,
        get_details: roles & PK_ROLE_GET_DETAILS != 0,
        get_updates: roles & PK_ROLE_GET_UPDATES != 0,
        search_name: roles & PK_ROLE_SEARCH_NAME != 0,
        install_files: roles & PK_ROLE_INSTALL_FILES != 0,
        install_packages: roles & PK_ROLE_INSTALL_PACKAGES != 0,
        remove_packages: roles & PK_ROLE_REMOVE_PACKAGES != 0,
        update_packages: roles & PK_ROLE_UPDATE_PACKAGES != 0,
    }
}

#[cfg(target_os = "linux")]
async fn system_connection() -> Result<Connection, String> {
    Connection::system()
        .await
        .map_err(|error| format!("Could not connect to the system bus: {error}"))
}

#[cfg(target_os = "linux")]
async fn daemon_proxy(connection: &Connection) -> Result<Proxy<'_>, String> {
    Proxy::new(connection, PK_DBUS_NAME, PK_DBUS_PATH, PK_DBUS_INTERFACE)
        .await
        .map_err(|error| format!("Could not reach PackageKit on the system bus: {error}"))
}

#[cfg(target_os = "linux")]
async fn read_roles(connection: &Connection) -> Result<u64, String> {
    let proxy = daemon_proxy(connection).await?;
    proxy
        .get_property("Roles")
        .await
        .map_err(|error| format!("Could not read PackageKit Roles property: {error}"))
}

#[cfg(target_os = "linux")]
const PK_AUTHORIZATION_REASON: &str = "the system refused authorization (accept the administrator \
     prompt; if no prompt appeared, no polkit authentication agent is running)";

/// Turns a PackageKit error code and its details into a message that names the
/// real reason, so the UI can explain why the host refused the operation.
///
/// These numbers come from the stable `PkErrorEnum` ABI (PackageKit 1.x, see
/// `lib/pk-enum.h`). `PK_ERROR_ENUM_NOT_AUTHORIZED` is 48 there, which is the
/// error the daemon emits when polkit did not authorize the transaction.
#[cfg(target_os = "linux")]
fn describe_packagekit_error(code: u32, details: &str) -> String {
    // Newer development versions renumber the enum, so also match the stable
    // message that PackageKit emits when polkit refuses the authentication.
    let reason = if details
        .to_ascii_lowercase()
        .contains("failed to obtain authentication")
    {
        PK_AUTHORIZATION_REASON
    } else {
        match code {
            1 => "the system package manager ran out of memory",
            2 => "there is no network access",
            3 => "the system package manager does not support this operation",
            4 => "the system package manager reported an internal error",
            5 | 30 | 31 => "the package signature could not be verified",
            8 => "the package was not found",
            9 => "the package is already installed",
            10 => "the package could not be downloaded",
            13 => "the package dependencies could not be resolved",
            16 => "an error occurred during the transaction",
            17 => "the operation was cancelled or the authentication prompt was dismissed",
            19 => "the software repository was not found",
            20 => "this system package cannot be removed",
            26 => "the package manager is locked by another operation",
            29 => "the local package could not be installed",
            35 | 36 => "the package conflicts with an installed package or file",
            38 => "the file is not a valid package",
            39 => "package installation is blocked on this system",
            40 => "the package is corrupt",
            45 => "the package architecture is incompatible with this system",
            46 => "there is not enough free disk space",
            48 => PK_AUTHORIZATION_REASON,
            58 => "the package failed to install",
            59 => "the package failed to remove",
            _ => "the system package manager reported an error",
        }
    };
    let details = details.trim();
    if details.is_empty() || details.eq_ignore_ascii_case("unknown") {
        format!("{reason} (PackageKit code {code}).")
    } else {
        format!("{reason} (PackageKit code {code}: {details}).")
    }
}

#[cfg(target_os = "linux")]
fn is_authorization_failure(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("not authorized")
        || message.contains("not-authorized")
        || message.contains("notauthorized")
        || message.contains("not_authorized")
        || message.contains("access denied")
        || message.contains("permission denied")
}

#[cfg(target_os = "linux")]
async fn collect_transaction(
    stream: &mut MessageStream,
) -> Result<PackageKitTransactionOutcome, String> {
    let mut packages = Vec::new();
    let mut error: Option<(u32, String)> = None;
    while let Some(message) = stream.next().await {
        let message = message
            .map_err(|error| format!("Could not read PackageKit transaction signal: {error}"))?;
        let member = message
            .header()
            .member()
            .map(|member| member.as_str().to_owned())
            .unwrap_or_default();
        match member.as_str() {
            "Package" => {
                let (_info, package_id, summary): (u32, String, String) = message
                    .body()
                    .deserialize()
                    .map_err(|error| format!("Could not read PackageKit package: {error}"))?;
                if let Some(package) = PackageKitPackage::from_id(&package_id, summary) {
                    push_unique(&mut packages, package);
                }
            }
            "ErrorCode" => {
                let (code, details): (u32, String) = message
                    .body()
                    .deserialize()
                    .map_err(|error| format!("Could not read PackageKit error: {error}"))?;
                error = Some((code, details));
            }
            "Finished" => {
                let (exit, _runtime): (u32, u32) = message
                    .body()
                    .deserialize()
                    .map_err(|error| format!("Could not read PackageKit result: {error}"))?;
                let (success, status) = match exit {
                    PK_EXIT_SUCCESS => (true, "done"),
                    PK_EXIT_FAILED => (false, "failed"),
                    PK_EXIT_CANCELLED => (false, "cancelled"),
                    _ => (false, "unknown"),
                };
                let error = if success {
                    None
                } else {
                    Some(match error {
                        Some((code, details)) => describe_packagekit_error(code, &details),
                        None if status == "cancelled" => {
                            "The operation was cancelled or the authentication prompt was dismissed."
                                .to_owned()
                        }
                        None => format!("PackageKit {status}."),
                    })
                };
                return Ok(PackageKitTransactionOutcome {
                    success,
                    status: status.to_owned(),
                    packages,
                    error,
                });
            }
            _ => {}
        }
    }
    Err("PackageKit transaction ended without a result.".to_owned())
}

/// PackageKit only lets polkit show its authentication prompt when the client
/// marks the transaction as interactive. Without this hint the daemon refuses
/// privileged operations with `PK_ERROR_ENUM_NOT_AUTHORIZED` instead of asking.
///
/// Stable PackageKit 1.x takes `SetHints(as)` with `"key=value"` strings (the
/// unreleased 2.0 branch switched to `a{sv}`, but shipping distros use `as`).
/// The value must be the string "true" or "false", not a boolean.
#[cfg(target_os = "linux")]
fn interactive_transaction_hints() -> Vec<String> {
    vec!["interactive=true".to_owned()]
}

/// Creates a PackageKit transaction, subscribes to its signals before calling
/// the method (so a fast `Finished` cannot be missed), runs the method and
/// waits for the result. Authorization prompts are handled by PackageKit and
/// surface here as a failed transaction with an error message.
#[cfg(target_os = "linux")]
async fn run_transaction<B>(
    method: &str,
    body: &B,
) -> Result<PackageKitTransactionOutcome, String>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let connection = system_connection().await?;
    let daemon = daemon_proxy(&connection).await?;
    let path: OwnedObjectPath = daemon
        .call("CreateTransaction", &())
        .await
        .map_err(|error| format!("Could not create PackageKit transaction: {error}"))?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(path.as_str())
        .map_err(|error| format!("Could not create signal match rule: {error}"))?
        .interface(PK_TX_INTERFACE)
        .map_err(|error| format!("Could not create signal match rule: {error}"))?
        .build();
    let mut stream = MessageStream::for_match_rule(rule, &connection, Some(256))
        .await
        .map_err(|error| format!("Could not listen for PackageKit transaction signals: {error}"))?;
    let transaction = Proxy::new(&connection, PK_DBUS_NAME, path.clone(), PK_TX_INTERFACE)
        .await
        .map_err(|error| format!("Could not create PackageKit transaction proxy: {error}"))?;
    // PackageKit defaults to non-interactive, which makes polkit refuse the
    // operation instead of showing its administrator prompt. Ask for the
    // interactive hint explicitly so installing/removing can be authorized.
    let hints = interactive_transaction_hints();
    // PackageKit 1.x expects SetHints(as): an array of "key=value" strings.
    // Passing the Vec<String> directly as the single D-Bus argument.
    if let Err(error) = transaction.call_method("SetHints", &hints).await {
        let needs_authorization = matches!(
            method,
            "InstallFiles" | "InstallPackages" | "RemovePackages" | "UpdatePackages"
        );
        if needs_authorization {
            return Err(format!(
                "Could not enable the PackageKit authorization prompt: {error}"
            ));
        }
    }
    transaction.call_method(method, body).await.map_err(|error| {
        let message = error.to_string();
        if is_authorization_failure(&message) {
            format!(
                "The system denied authorization for PackageKit {method} (accept the authentication prompt to allow it): {message}"
            )
        } else {
            format!("Could not call PackageKit {method}: {message}")
        }
    })?;
    tokio::time::timeout(PK_TRANSACTION_TIMEOUT, collect_transaction(&mut stream))
        .await
        .map_err(|_| "PackageKit transaction timed out.".to_owned())?
}

#[cfg(target_os = "linux")]
fn validate_package_names(names: &[String]) -> Result<(), String> {
    if names.is_empty() || names.iter().any(|name| name.trim().is_empty()) {
        return Err("Choose at least one package.".to_owned());
    }
    Ok(())
}

/// Resolves package names to the installed PackageKit package IDs that
/// RemovePackages and UpdatePackages require.
#[cfg(target_os = "linux")]
async fn installed_package_ids(names: &[String]) -> Result<Vec<String>, String> {
    let outcome = run_transaction(
        "Resolve",
        &(PK_FILTER_INSTALLED, names.to_vec()),
    )
    .await?;
    if !outcome.success {
        return Err(outcome.error.unwrap_or_else(|| "Could not resolve the installed packages.".to_owned()));
    }
    let ids: Vec<String> = outcome.packages.into_iter().map(|package| package.package_id).collect();
    if ids.is_empty() {
        return Err("None of the selected packages is installed.".to_owned());
    }
    Ok(ids)
}

/// Identifies several tracked apps in a row, so the full package list is kept
/// for a short moment instead of asking PackageKit once per app.
#[cfg(target_os = "linux")]
static INSTALLED_NAMES_CACHE: std::sync::Mutex<Option<(std::time::Instant, Vec<String>)>> =
    std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
const INSTALLED_NAMES_TTL: Duration = Duration::from_secs(3);

/// Lists the names of every installed package. Used to identify an installed
/// app by name when the sandbox hides the host package manager commands.
#[cfg(target_os = "linux")]
pub(crate) async fn installed_package_names() -> Result<Vec<String>, String> {
    let cached = INSTALLED_NAMES_CACHE
        .lock()
        .ok()
        .and_then(|guard| guard.clone());
    if let Some((at, names)) = cached {
        if at.elapsed() < INSTALLED_NAMES_TTL {
            return Ok(names);
        }
    }

    let outcome = run_transaction("GetPackages", &PK_FILTER_INSTALLED).await?;
    if !outcome.success {
        return Err(outcome
            .error
            .unwrap_or_else(|| "Could not list the installed packages.".to_owned()));
    }
    let mut names: Vec<String> = outcome
        .packages
        .into_iter()
        .map(|package| package.name)
        .collect();
    names.sort();
    names.dedup();
    if let Ok(mut guard) = INSTALLED_NAMES_CACHE.lock() {
        *guard = Some((std::time::Instant::now(), names.clone()));
    }
    Ok(names)
}

/// Drops the cached package list so an install or removal is visible to the
/// next identification immediately.
#[cfg(target_os = "linux")]
fn invalidate_installed_package_names() {
    if let Ok(mut guard) = INSTALLED_NAMES_CACHE.lock() {
        *guard = None;
    }
}

/// Resolves the installed version of a package by its name.
#[cfg(target_os = "linux")]
pub(crate) async fn installed_package_version(identifier: &str) -> Result<Option<String>, String> {
    let outcome = run_transaction(
        "Resolve",
        &(PK_FILTER_INSTALLED, vec![identifier.to_owned()]),
    )
    .await?;
    if !outcome.success {
        return Err(outcome
            .error
            .unwrap_or_else(|| format!("Could not read the installed version of {identifier}.")));
    }
    Ok(outcome
        .packages
        .into_iter()
        .map(|package| package.version)
        .find(|version| !version.trim().is_empty()))
}

/// Files handed out by the document portal live under `/run/user/<uid>/doc`,
/// which the host PackageKit daemon cannot read, so they must be copied into
/// the app cache before installing. Other paths are already host-visible.
#[cfg(target_os = "linux")]
fn needs_host_copy(path: &str) -> bool {
    path.starts_with("/run/user/")
}

/// PackageKit runs on the host, so a package passed to `InstallFiles` must be
/// reachable from outside the sandbox. Paths already inside the sandbox cache
/// are used as they are (Flatpak maps them to the same location on the host).
#[cfg(target_os = "linux")]
fn host_package_path(app: &tauri::AppHandle, path: &str) -> Result<String, String> {
    if !needs_host_copy(path) {
        return Ok(path.to_owned());
    }
    let source = std::path::Path::new(path);
    let file_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "The selected package file name is not valid.".to_owned())?;
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?
        .join("packagekit");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let destination = directory.join(file_name);
    std::fs::copy(source, &destination).map_err(|error| error.to_string())?;
    Ok(destination.to_string_lossy().into_owned())
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_available() -> Result<bool, String> {
    match system_connection().await {
        Ok(connection) => Ok(read_roles(&connection).await.is_ok()),
        Err(_) => Ok(false),
    }
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_roles() -> Result<PackageKitRoles, String> {
    let connection = system_connection().await?;
    Ok(role_flags(read_roles(&connection).await?))
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_resolve(identifier: String) -> Result<PackageKitTransactionOutcome, String> {
    validate_package_names(std::slice::from_ref(&identifier))?;
    let outcome = run_transaction("Resolve", &(PK_FILTER_NONE, vec![identifier.clone()])).await?;
    if outcome.success && outcome.packages.is_empty() {
        return Err(format!(
            "No package named {identifier} was found in the configured sources."
        ));
    }
    Ok(outcome)
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_installed_version(
    identifier: String,
) -> Result<PackageKitTransactionOutcome, String> {
    validate_package_names(std::slice::from_ref(&identifier))?;
    let outcome = run_transaction("Resolve", &(PK_FILTER_INSTALLED, vec![identifier.clone()])).await?;
    if outcome.success && outcome.packages.is_empty() {
        return Err(format!("{identifier} is not installed."));
    }
    Ok(outcome)
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_install_files(
    app: tauri::AppHandle,
    files: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    if files.is_empty() || files.iter().any(|file| !file.starts_with('/')) {
        return Err("PackageKit needs absolute paths to local packages.".to_owned());
    }
    let files = files
        .iter()
        .map(|file| host_package_path(&app, file))
        .collect::<Result<Vec<_>, _>>()?;
    let outcome = run_transaction("InstallFiles", &(PK_TRANSACTION_FLAGS_NONE, files)).await?;
    if outcome.success {
        invalidate_installed_package_names();
    }
    Ok(outcome)
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_remove_packages(
    packages: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    validate_package_names(&packages)?;
    let ids = installed_package_ids(&packages).await?;
    let outcome = run_transaction(
        "RemovePackages",
        &(PK_TRANSACTION_FLAGS_NONE, ids, false, false),
    )
    .await?;
    if outcome.success {
        invalidate_installed_package_names();
    }
    Ok(outcome)
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_update_packages(
    packages: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    validate_package_names(&packages)?;
    let available = run_transaction("GetUpdates", &PK_FILTER_NONE).await?;
    if !available.success {
        return Err(available.error.unwrap_or_else(|| "Could not check for updates.".to_owned()));
    }
    let ids: Vec<String> = available
        .packages
        .into_iter()
        .filter(|package| packages.contains(&package.name))
        .map(|package| package.package_id)
        .collect();
    if ids.is_empty() {
        return Err("No update is available for the selected packages.".to_owned());
    }
    run_transaction(
        "UpdatePackages",
        &(PK_TRANSACTION_FLAGS_NONE, ids),
    )
    .await
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_available() -> Result<bool, String> {
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_roles() -> Result<PackageKitRoles, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_resolve(_identifier: String) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_installed_version(
    _identifier: String,
) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_install_files(
    _app: tauri::AppHandle,
    _files: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_remove_packages(
    _packages: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_update_packages(
    _packages: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests {
    use super::*;

    #[test]
    fn packagekit_errors_name_the_real_reason() {
        // 48 is PK_ERROR_ENUM_NOT_AUTHORIZED in the stable PackageKit 1.x ABI.
        let denied = describe_packagekit_error(48, "Failed to obtain authentication.");
        assert!(denied.contains("refused authorization"));
        assert!(denied.contains("Failed to obtain authentication."));
        assert!(denied.contains("48"));

        // 46 is PK_ERROR_ENUM_NO_SPACE_ON_DEVICE.
        let no_space = describe_packagekit_error(46, "");
        assert!(no_space.contains("disk space"));
        assert!(no_space.contains("46"));

        // The message is also recognized if a future PackageKit renumbers it.
        let renumbered = describe_packagekit_error(999, "Failed to obtain authentication.");
        assert!(renumbered.contains("refused authorization"));

        let cancelled = describe_packagekit_error(17, "");
        assert!(cancelled.contains("authentication prompt"));
        assert!(cancelled.contains("17"));
    }

    #[test]
    fn packagekit_transactions_are_marked_interactive() {
        // PackageKit 1.x expects SetHints(as) with "key=value" strings.
        assert_eq!(interactive_transaction_hints(), vec!["interactive=true"]);
    }

    #[test]
    fn authorization_failures_are_detected_from_dbus_messages() {
        assert!(is_authorization_failure(
            "org.freedesktop.DBus.Error.NotAuthorized"
        ));
        assert!(is_authorization_failure("Access denied by policy"));
        assert!(is_authorization_failure("Permission denied"));
        assert!(!is_authorization_failure("Package not found"));
    }

    #[test]
    fn document_portal_paths_are_copied_before_packagekit_sees_them() {
        assert!(needs_host_copy("/run/user/1000/doc/abc/app.deb"));
        assert!(!needs_host_copy(
            "/home/user/.var/app/com.livrasand.updainium/cache/app.deb"
        ));
        assert!(!needs_host_copy("/home/user/Downloads/app.deb"));
    }

    #[test]
    fn role_bits_follow_the_packagekit_role_enum() {
        assert_eq!(PK_ROLE_GET_PACKAGES, 1 << 5);
        assert_eq!(PK_ROLE_RESOLVE, 1 << 17);
        assert_eq!(PK_ROLE_INSTALL_FILES, 1 << 10);
        assert_eq!(PK_ROLE_REMOVE_PACKAGES, 1 << 14);
        assert_eq!(PK_ROLE_UPDATE_PACKAGES, 1 << 22);
        assert_eq!(PK_FILTER_INSTALLED, 1 << 2);
    }

    #[test]
    fn role_flags_reads_the_advertised_roles_from_a_real_apt_backend_mask() {
        let roles = role_flags(25_551_634_430);
        assert!(roles.get_packages);
        assert!(roles.resolve);
        assert!(roles.get_details);
        assert!(roles.get_updates);
        assert!(roles.search_name);
        assert!(roles.install_files);
        assert!(roles.install_packages);
        assert!(roles.remove_packages);
        assert!(roles.update_packages);
    }

    #[test]
    fn role_flags_detects_no_operations() {
        let roles = role_flags(0);
        assert!(!roles.get_packages);
        assert!(!roles.resolve);
        assert!(!roles.install_files);
        assert!(!roles.remove_packages);
        assert!(!roles.update_packages);
    }

    #[test]
    fn serialized_roles_use_the_camel_case_keys_the_frontend_reads() {
        let value = serde_json::to_value(role_flags(u64::MAX)).unwrap();
        let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "getDetails",
                "getPackages",
                "getUpdates",
                "installFiles",
                "installPackages",
                "removePackages",
                "resolve",
                "searchName",
                "updatePackages",
            ]
        );
    }

    #[test]
    fn parses_package_ids() {
        let package = PackageKitPackage::from_id("rustdesk;1.5.5;amd64;installed:ubuntu", "Remote desktop".to_owned())
            .unwrap();
        assert_eq!(package.name, "rustdesk");
        assert_eq!(package.version, "1.5.5");
        assert_eq!(package.arch, "amd64");
        assert!(PackageKitPackage::from_id("", String::new()).is_none());
        assert!(PackageKitPackage::from_id("rustdesk;1.5.5", String::new()).is_none());
    }

    #[test]
    fn repeated_package_signals_are_listed_once() {
        let mut packages = Vec::new();
        for _ in 0..3 {
            let package =
                PackageKitPackage::from_id("tree;2.1.1;arm64;ubuntu", "Tree".to_owned()).unwrap();
            push_unique(&mut packages, package);
        }
        let other =
            PackageKitPackage::from_id("tree;2.1.1;amd64;ubuntu", "Tree".to_owned()).unwrap();
        push_unique(&mut packages, other);
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].arch, "arm64");
        assert_eq!(packages[1].arch, "amd64");
    }
}
