use sha2::{Digest, Sha256};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

const HASH_BUFFER_SIZE: usize = 128 * 1024;
const SHA256_HEX_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksumError {
    Mismatch { expected: String, actual: String },
    Failed(String),
}

impl fmt::Display for ChecksumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mismatch { expected, actual } => {
                write!(f, "SHA-256 mismatch: expected {expected}, got {actual}")
            }
            Self::Failed(msg) => f.write_str(msg),
        }
    }
}

/// Validates and lowercases an optional expected SHA-256 hex digest.
/// Empty or whitespace-only inputs normalize to `Ok(None)`.
pub fn normalize_sha256(input: Option<&str>) -> Result<Option<String>, String> {
    let Some(trimmed) = input.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let is_valid_hex =
        trimmed.len() == SHA256_HEX_LEN && trimmed.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_valid_hex {
        return Err("Expected SHA-256 must be a 64-character hexadecimal string".to_string());
    }
    Ok(Some(trimmed.to_ascii_lowercase()))
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open file for SHA-256 check: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUFFER_SIZE];

    loop {
        let read = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read file for SHA-256 check: {e}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }

    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub async fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<(), ChecksumError> {
    let expected = normalize_sha256(Some(expected_hex))
        .map_err(ChecksumError::Failed)?
        .ok_or_else(|| ChecksumError::Failed("Expected SHA-256 cannot be empty".to_string()))?;
    let target = path.to_path_buf();
    let actual = tokio::task::spawn_blocking(move || compute_file_sha256(&target))
        .await
        .map_err(|e| ChecksumError::Failed(format!("SHA-256 verification task panicked: {e}")))?
        .map_err(ChecksumError::Failed)?;

    if actual != expected {
        return Err(ChecksumError::Mismatch { expected, actual });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{compute_file_sha256, normalize_sha256, verify_file_sha256};
    use std::time::{SystemTime, UNIX_EPOCH};

    const HELLO_SHA256: &str =
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[test]
    fn normalize_sha256_validates_and_lowercases() {
        assert_eq!(normalize_sha256(None).unwrap(), None);
        assert_eq!(normalize_sha256(Some("   ")).unwrap(), None);
        assert_eq!(
            normalize_sha256(Some(&HELLO_SHA256.to_ascii_uppercase())).unwrap(),
            Some(HELLO_SHA256.to_string())
        );
        assert!(normalize_sha256(Some("abc123")).is_err());
        assert!(normalize_sha256(Some(&"z".repeat(64))).is_err());
    }

    #[tokio::test]
    async fn verifies_matching_and_rejects_mismatched_file_hash() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kinetixdm_sha256_{unique}.bin"));
        std::fs::write(&path, b"hello").unwrap();

        assert_eq!(compute_file_sha256(&path).unwrap(), HELLO_SHA256);
        assert!(verify_file_sha256(&path, &HELLO_SHA256.to_ascii_uppercase())
            .await
            .is_ok());

        let wrong = "0".repeat(64);
        let err = verify_file_sha256(&path, &wrong).await.unwrap_err();
        assert!(matches!(err, super::ChecksumError::Mismatch { .. }));
        assert!(err.to_string().contains("SHA-256 mismatch"), "err={err}");

        let _ = std::fs::remove_file(&path);
    }
}
