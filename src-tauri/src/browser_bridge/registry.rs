use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::protocol::{
    manifest_file_path, BrowserHostStatus, NATIVE_HOST_DESCRIPTION, NATIVE_HOST_NAME,
};

pub const CHROME_REGISTRY_KEY: &str =
    r"HKCU\Software\Google\Chrome\NativeMessagingHosts\com.kinetixdm.host";
pub const EDGE_REGISTRY_KEY: &str =
    r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts\com.kinetixdm.host";

#[cfg(windows)]
pub const HOST_BINARY_NAME: &str = "KinetixDM-host.exe";
#[cfg(not(windows))]
pub const HOST_BINARY_NAME: &str = "KinetixDM-host";

const CHROMIUM_EXTENSION_ID_LEN: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeMessagingManifest {
    pub name: String,
    pub description: String,
    pub path: String,
    #[serde(rename = "type")]
    pub host_type: String,
    pub allowed_origins: Vec<String>,
}

/// Validates and normalizes a 32-character Chromium extension ID (`[a-p]{32}`).
/// Also accepts a full `chrome-extension://<id>/` origin string.
pub fn validate_extension_id(raw: &str) -> Result<String, String> {
    let trimmed = raw
        .trim()
        .strip_prefix("chrome-extension://")
        .unwrap_or(raw.trim())
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let is_valid = trimmed.len() == CHROMIUM_EXTENSION_ID_LEN
        && trimmed.bytes().all(|b| matches!(b, b'a'..=b'p'));
    if !is_valid {
        return Err(
            "Invalid Chromium extension ID: expected 32 lowercase characters (a-p)".to_string(),
        );
    }
    Ok(trimmed)
}

pub fn default_host_binary_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(HOST_BINARY_NAME);
            if sibling.exists() {
                return sibling;
            }
            // During `cargo test` / dev runs, fall back to the same target profile dir.
            if let Some(parent) = dir.parent() {
                let target_sibling = parent.join(HOST_BINARY_NAME);
                if target_sibling.exists() {
                    return target_sibling;
                }
            }
            return sibling;
        }
    }
    PathBuf::from(HOST_BINARY_NAME)
}

pub fn build_manifest(host_path: &Path, extension_id: &str) -> Result<NativeMessagingManifest, String> {
    let normalized_id = validate_extension_id(extension_id)?;
    let abs_host = if host_path.is_absolute() {
        host_path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(host_path))
            .map_err(|e| format!("Cannot resolve host binary path: {e}"))?
    };

    Ok(NativeMessagingManifest {
        name: NATIVE_HOST_NAME.to_string(),
        description: NATIVE_HOST_DESCRIPTION.to_string(),
        path: abs_host.to_string_lossy().into_owned(),
        host_type: "stdio".to_string(),
        allowed_origins: vec![format!("chrome-extension://{normalized_id}/")],
    })
}

pub fn write_native_manifest(
    app_data_dir: &Path,
    host_path: &Path,
    extension_id: &str,
) -> Result<PathBuf, String> {
    let manifest = build_manifest(host_path, extension_id)?;
    let path = manifest_file_path(app_data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create native messaging directory: {e}"))?;
    }
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed to serialize native messaging manifest: {e}"))?;
    std::fs::write(&path, json)
        .map_err(|e| format!("Failed to write native messaging manifest: {e}"))?;
    Ok(path)
}

pub fn read_manifest_origin(app_data_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(manifest_file_path(app_data_dir)).ok()?;
    let manifest = serde_json::from_str::<NativeMessagingManifest>(&raw).ok()?;
    manifest.allowed_origins.into_iter().next()
}

#[cfg(windows)]
mod platform {
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn set_registry_default(key: &str, value: &Path) -> Result<(), String> {
        let output = Command::new("reg.exe")
            .args([
                "add",
                key,
                "/ve",
                "/t",
                "REG_SZ",
                "/d",
                &value.to_string_lossy(),
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to invoke reg.exe: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Failed to register {key}: {}", stderr.trim()));
        }
        Ok(())
    }

    pub fn delete_registry_key(key: &str) {
        let _ = Command::new("reg.exe")
            .args(["delete", key, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }

    pub fn query_registry_matches(key: &str, expected_path: &Path) -> bool {
        let Ok(output) = Command::new("reg.exe")
            .args(["query", key, "/ve"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return false;
        };
        if !output.status.success() {
            return false;
        }
        let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
        let expected = expected_path.to_string_lossy().to_ascii_lowercase();
        stdout.contains(&expected)
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::Path;

    pub fn set_registry_default(_key: &str, _value: &Path) -> Result<(), String> {
        Err("Windows Registry registration is only supported on Windows".to_string())
    }

    pub fn delete_registry_key(_key: &str) {}

    pub fn query_registry_matches(_key: &str, _expected_path: &Path) -> bool {
        false
    }
}

pub fn register_native_host(
    app_data_dir: &Path,
    host_path: &Path,
    extension_id: &str,
) -> Result<BrowserHostStatus, String> {
    let manifest_path = write_native_manifest(app_data_dir, host_path, extension_id)?;
    platform::set_registry_default(CHROME_REGISTRY_KEY, &manifest_path)?;
    platform::set_registry_default(EDGE_REGISTRY_KEY, &manifest_path)?;
    Ok(query_browser_host_status(app_data_dir, Some(host_path)))
}

pub fn unregister_native_host(app_data_dir: &Path) -> Result<BrowserHostStatus, String> {
    platform::delete_registry_key(CHROME_REGISTRY_KEY);
    platform::delete_registry_key(EDGE_REGISTRY_KEY);
    let manifest_path = manifest_file_path(app_data_dir);
    if manifest_path.exists() {
        let _ = std::fs::remove_file(&manifest_path);
    }
    Ok(query_browser_host_status(app_data_dir, None))
}

pub fn query_browser_host_status(
    app_data_dir: &Path,
    host_path_override: Option<&Path>,
) -> BrowserHostStatus {
    let manifest_path = manifest_file_path(app_data_dir);
    let host_path = host_path_override
        .map(Path::to_path_buf)
        .unwrap_or_else(default_host_binary_path);
    let manifest_exists = manifest_path.is_file();
    let registered_chrome =
        manifest_exists && platform::query_registry_matches(CHROME_REGISTRY_KEY, &manifest_path);
    let registered_edge =
        manifest_exists && platform::query_registry_matches(EDGE_REGISTRY_KEY, &manifest_path);

    BrowserHostStatus {
        registered_chrome,
        registered_edge,
        manifest_path: manifest_path.to_string_lossy().into_owned(),
        host_path: host_path.to_string_lossy().into_owned(),
        host_exists: host_path.is_file(),
        allowed_origin: read_manifest_origin(app_data_dir),
    }
}

#[cfg(test)]
mod tests {
    use super::{build_manifest, validate_extension_id, write_native_manifest, read_manifest_origin};
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    const VALID_ID: &str = "abcdefghijklmnopabcdefghijklmnop";

    #[test]
    fn validate_extension_id_accepts_raw_or_origin_and_rejects_invalid() {
        assert_eq!(validate_extension_id(VALID_ID).unwrap(), VALID_ID);
        assert_eq!(
            validate_extension_id(&format!("chrome-extension://{}/", VALID_ID.to_ascii_uppercase()))
                .unwrap(),
            VALID_ID
        );
        assert!(validate_extension_id("too-short").is_err());
        assert!(validate_extension_id("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").is_err());
    }

    #[test]
    fn build_and_write_manifest_produces_valid_chromium_schema() {
        let manifest = build_manifest(Path::new("C:\\KinetixDM\\KinetixDM-host.exe"), VALID_ID).unwrap();
        assert_eq!(manifest.name, "com.kinetixdm.host");
        assert_eq!(manifest.host_type, "stdio");
        assert_eq!(
            manifest.allowed_origins,
            vec![format!("chrome-extension://{VALID_ID}/")]
        );

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("kinetixdm_manifest_test_{unique}"));
        let written = write_native_manifest(&dir, Path::new("C:\\KinetixDM\\KinetixDM-host.exe"), VALID_ID)
            .unwrap();
        assert!(written.is_file());
        assert_eq!(
            read_manifest_origin(&dir).as_deref(),
            Some(format!("chrome-extension://{VALID_ID}/").as_str())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
