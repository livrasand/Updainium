#[cfg(target_os = "linux")]
use futures_util::StreamExt;
#[cfg(target_os = "linux")]
use std::time::Duration;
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
async fn collect_transaction(
    stream: &mut MessageStream,
) -> Result<PackageKitTransactionOutcome, String> {
    let mut packages = Vec::new();
    let mut error = None;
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
                let (_code, details): (u32, String) = message
                    .body()
                    .deserialize()
                    .map_err(|error| format!("Could not read PackageKit error: {error}"))?;
                error = Some(details);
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
                    Some(error.unwrap_or_else(|| format!("PackageKit {status}.")))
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
    transaction
        .call_method(method, body)
        .await
        .map_err(|error| format!("Could not call PackageKit {method}: {error}"))?;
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
    files: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    if files.is_empty() || files.iter().any(|file| !file.starts_with('/')) {
        return Err("PackageKit needs absolute paths to local packages.".to_owned());
    }
    if crate::host::is_flatpak() {
        return Err(
            "Local packages cannot be passed to PackageKit from inside Flatpak. Use the system installer instead."
                .to_owned(),
        );
    }
    run_transaction(
        "InstallFiles",
        &(PK_TRANSACTION_FLAGS_NONE, files),
    )
    .await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_remove_packages(
    packages: Vec<String>,
) -> Result<PackageKitTransactionOutcome, String> {
    validate_package_names(&packages)?;
    let ids = installed_package_ids(&packages).await?;
    run_transaction(
        "RemovePackages",
        &(PK_TRANSACTION_FLAGS_NONE, ids, false, false),
    )
    .await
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
