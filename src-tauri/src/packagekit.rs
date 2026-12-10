#[cfg(target_os = "linux")]
use futures_util::StreamExt;
#[cfg(target_os = "linux")]
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(target_os = "linux")]
use zbus::{Connection, MatchRule, MessageStream, Proxy};
#[cfg(target_os = "linux")]
use zbus::zvariant::OwnedObjectPath;

#[cfg(target_os = "linux")]
const PK_DBUS_NAME: &str = "org.freedesktop.PackageKit";
#[cfg(target_os = "linux")]
const PK_DBUS_PATH: &str = "/org/freedesktop/PackageKit";
#[cfg(target_os = "linux")]
const PK_DBUS_INTERFACE: &str = "org.freedesktop.PackageKit";
#[cfg(target_os = "linux")]
const PK_TX_INTERFACE: &str = "org.freedesktop.PackageKit.Transaction";

#[cfg(target_os = "linux")]
const PK_ROLE_GET_PACKAGES: u64 = 1 << 0;
#[cfg(target_os = "linux")]
const PK_ROLE_RESOLVE: u64 = 1 << 1;
#[cfg(target_os = "linux")]
const PK_ROLE_GET_DETAILS: u64 = 1 << 2;
#[cfg(target_os = "linux")]
const PK_ROLE_GET_UPDATES: u64 = 1 << 3;
#[cfg(target_os = "linux")]
const PK_ROLE_SEARCH_NAME: u64 = 1 << 4;
#[cfg(target_os = "linux")]
const PK_ROLE_INSTALL_FILES: u64 = 1 << 5;
#[cfg(target_os = "linux")]
const PK_ROLE_INSTALL_PACKAGES: u64 = 1 << 6;
#[cfg(target_os = "linux")]
const PK_ROLE_REMOVE_PACKAGES: u64 = 1 << 7;
#[cfg(target_os = "linux")]
const PK_ROLE_UPDATE_PACKAGES: u64 = 1 << 8;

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

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct PackageKitTransactionOutcome {
    pub success: bool,
    pub status: String,
}

#[cfg(target_os = "linux")]
async fn system_connection() -> Result<Connection, String> {
    Connection::system().await.map_err(|error| format!("Could not connect to the system bus: {error}"))
}

#[cfg(target_os = "linux")]
async fn daemon_proxy(connection: &Connection) -> Result<Proxy<'_>, String> {
    Proxy::new(connection, PK_DBUS_NAME, PK_DBUS_PATH, PK_DBUS_INTERFACE).await
        .map_err(|error| format!("Could not reach PackageKit on the system bus: {error}"))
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
async fn wait_for_transaction(
    connection: &Connection,
    transaction_path: &OwnedObjectPath,
    _transaction_id: u32,
) -> Result<PackageKitTransactionOutcome, String> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(transaction_path.as_str())
        .map_err(|error| format!("Could not create signal match rule: {error}"))?
        .interface(PK_TX_INTERFACE)
        .map_err(|error| format!("Could not create signal match rule: {error}"))?
        .member("Finished")
        .map_err(|error| format!("Could not create signal match rule: {error}"))?
        .build();

    let mut stream = MessageStream::for_match_rule(rule, connection, Some(8))
        .await
        .map_err(|error| format!("Could not listen for PackageKit transaction signals: {error}"))?;

    let result = tokio::time::timeout(Duration::from_secs(300), async {
        while let Some(msg) = stream.next().await {
            let msg = msg.map_err(|error| {
                format!("Could not read PackageKit transaction signal: {error}")
            })?;
            let (exit, _runtime): (u32, u32) = msg
                .body()
                .deserialize()
                .map_err(|error| {
                    format!("Could not read PackageKit transaction result: {error}")
                })?;

            let status = match exit {
                2 => "done",
                3 => "failed",
                _ => "unknown",
            };
            return Ok(PackageKitTransactionOutcome {
                success: exit == 2,
                status: status.to_owned(),
            });
        }
        Err("PackageKit transaction signal stream ended without a result.".to_owned())
    })
    .await;

    match result {
        Ok(Ok(outcome)) => Ok(outcome),
        Ok(Err(message)) => Err(message),
        Err(_) => Err("PackageKit transaction timed out.".to_owned()),
    }
}

#[cfg(target_os = "linux")]
async fn create_transaction(connection: &Connection) -> Result<(OwnedObjectPath, Proxy<'_>), String> {
    let daemon = daemon_proxy(connection).await?;
    let path: OwnedObjectPath = daemon
        .call("CreateTransaction", &())
        .await
        .map_err(|error| format!("Could not create PackageKit transaction: {error}"))?;
    let transaction = Proxy::new(connection, PK_DBUS_NAME, path.clone(), PK_TX_INTERFACE)
        .await
        .map_err(|error| format!("Could not create PackageKit transaction proxy: {error}"))?;
    Ok((path, transaction))
}

#[cfg(target_os = "linux")]
fn flatpak_unsupported() -> String {
    "PackageKit is not available inside Flatpak.".to_owned()
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_available() -> Result<bool, String> {
    if crate::host::is_flatpak() {
        return Ok(false);
    }
    match system_connection().await {
        Ok(connection) => match daemon_proxy(&connection).await {
            Ok(proxy) => {
                let _roles: u64 = proxy.get_property("Roles").await
                    .map_err(|error| format!("Could not read PackageKit Roles property: {error}"))?;
                Ok(true)
            }
            Err(_) => Ok(false),
        },
        Err(_) => Ok(false),
    }
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_roles() -> Result<PackageKitRoles, String> {
    if crate::host::is_flatpak() {
        return Err(flatpak_unsupported());
    }
    let connection = system_connection().await?;
    let proxy = daemon_proxy(&connection).await?;
    let roles: u64 = proxy.get_property("Roles").await
        .map_err(|error| format!("Could not read PackageKit Roles property: {error}"))?;
    Ok(role_flags(roles))
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_resolve(identifier: String) -> Result<PackageKitTransactionOutcome, String> {
    if crate::host::is_flatpak() {
        return Err(flatpak_unsupported());
    }
    let connection = system_connection().await?;
    let (path, transaction) = create_transaction(&connection).await?;
    let _transaction_id: u32 = transaction.call("Resolve", &(&[identifier], &HashMap::<String, zbus::zvariant::Value>::new())).await
        .map_err(|error| format!("Could not call PackageKit Resolve: {error}"))?;
    wait_for_transaction(&connection, &path, _transaction_id).await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_installed_version(identifier: String) -> Result<PackageKitTransactionOutcome, String> {
    if crate::host::is_flatpak() {
        return Err(flatpak_unsupported());
    }
    let connection = system_connection().await?;
    let (path, transaction) = create_transaction(&connection).await?;
    let _transaction_id: u32 = transaction.call("GetPackages", &(&[identifier])).await
        .map_err(|error| format!("Could not call PackageKit GetPackages: {error}"))?;
    wait_for_transaction(&connection, &path, _transaction_id).await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_install_files(files: Vec<String>) -> Result<PackageKitTransactionOutcome, String> {
    if crate::host::is_flatpak() {
        return Err(flatpak_unsupported());
    }
    let connection = system_connection().await?;
    let (path, transaction) = create_transaction(&connection).await?;
    let options: HashMap<String, zbus::zvariant::Value> = HashMap::new();
    let _transaction_id: u32 = transaction.call("InstallFiles", &(&options, &files, &false)).await
        .map_err(|error| format!("Could not call PackageKit InstallFiles: {error}"))?;
    wait_for_transaction(&connection, &path, _transaction_id).await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_remove_packages(packages: Vec<String>) -> Result<PackageKitTransactionOutcome, String> {
    if crate::host::is_flatpak() {
        return Err(flatpak_unsupported());
    }
    let connection = system_connection().await?;
    let (path, transaction) = create_transaction(&connection).await?;
    let _transaction_id: u32 = transaction.call("RemovePackages", &(&packages, &false, &false)).await
        .map_err(|error| format!("Could not call PackageKit RemovePackages: {error}"))?;
    wait_for_transaction(&connection, &path, _transaction_id).await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn packagekit_update_packages(packages: Vec<String>) -> Result<PackageKitTransactionOutcome, String> {
    if crate::host::is_flatpak() {
        return Err(flatpak_unsupported());
    }
    let connection = system_connection().await?;
    let (path, transaction) = create_transaction(&connection).await?;
    let _transaction_id: u32 = transaction.call("UpdatePackages", &(&packages, &false)).await
        .map_err(|error| format!("Could not call PackageKit UpdatePackages: {error}"))?;
    wait_for_transaction(&connection, &path, _transaction_id).await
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
pub async fn packagekit_installed_version(_identifier: String) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_install_files(_files: Vec<String>) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_remove_packages(_packages: Vec<String>) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn packagekit_update_packages(_packages: Vec<String>) -> Result<PackageKitTransactionOutcome, String> {
    Err("PackageKit is only supported on Linux.".to_owned())
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests {
    use super::*;

    #[test]
    fn role_flags_detects_supported_operations() {
        let roles = role_flags(PK_ROLE_GET_PACKAGES | PK_ROLE_RESOLVE | PK_ROLE_INSTALL_FILES);
        assert!(roles.get_packages);
        assert!(roles.resolve);
        assert!(!roles.get_details);
        assert!(!roles.remove_packages);
        assert!(!roles.update_packages);
        assert!(roles.install_files);
        assert!(!roles.install_packages);
    }

    #[test]
    fn role_flags_detects_all_operations() {
        let all = PK_ROLE_GET_PACKAGES | PK_ROLE_RESOLVE | PK_ROLE_GET_DETAILS | PK_ROLE_GET_UPDATES
            | PK_ROLE_SEARCH_NAME | PK_ROLE_INSTALL_FILES | PK_ROLE_INSTALL_PACKAGES
            | PK_ROLE_REMOVE_PACKAGES | PK_ROLE_UPDATE_PACKAGES;
        let roles = role_flags(all);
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
}
