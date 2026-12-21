use sha2::{Digest, Sha256};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::watch;

const HASH_BUFFER_SIZE: usize = 128 * 1024;
const SHA256_HEX_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksumError {
    Mismatch { expected: String, actual: String },
    Cancelled,
    Failed(String),
}

impl fmt::Display for ChecksumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mismatch { expected, actual } => {
                write!(f, "SHA-256 mismatch: expected {expected}, got {actual}")
            }
            Self::Cancelled => f.write_str("SHA-256 verification cancelled"),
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

fn compute_file_sha256_cancellable(
    path: &Path,
    cancelled: Option<&AtomicBool>,
) -> Result<String, ChecksumError> {
    if cancelled.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return Err(ChecksumError::Cancelled);
    }

    let mut file = File::open(path)
        .map_err(|e| ChecksumError::Failed(format!("Failed to open file for SHA-256 check: {e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUFFER_SIZE];

    loop {
        if cancelled.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return Err(ChecksumError::Cancelled);
        }
        let read = file
            .read(&mut buf)
            .map_err(|e| ChecksumError::Failed(format!("Failed to read file for SHA-256 check: {e}")))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }

    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    compute_file_sha256_cancellable(path, None).map_err(|err| err.to_string())
}

pub async fn verify_file_sha256(
    path: &Path,
    expected_hex: &str,
    mut cancel_rx: Option<watch::Receiver<bool>>,
) -> Result<(), ChecksumError> {
    let expected = normalize_sha256(Some(expected_hex))
        .map_err(ChecksumError::Failed)?
        .ok_or_else(|| ChecksumError::Failed("Expected SHA-256 cannot be empty".to_string()))?;

    let is_already_cancelled = cancel_rx.as_ref().is_some_and(|rx| *rx.borrow());
    if is_already_cancelled {
        return Err(ChecksumError::Cancelled);
    }

    let cancel_flag = Arc::new(AtomicBool::new(false));
    let worker_flag = Arc::clone(&cancel_flag);
    let target = path.to_path_buf();
    let mut handle =
        tokio::task::spawn_blocking(move || compute_file_sha256_cancellable(&target, Some(&worker_flag)));

    let hash_result = if let Some(rx) = cancel_rx.as_mut() {
        tokio::select! {
            res = &mut handle => res,
            _ = async {
                loop {
                    if *rx.borrow() {
                        break;
                    }
                    if rx.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            } => {
                cancel_flag.store(true, Ordering::Release);
                // Await the blocking reader so the file handle closes before returning.
                handle.await
            }
        }
    } else {
        handle.await
    };

    let actual = hash_result
        .map_err(|e| ChecksumError::Failed(format!("SHA-256 verification task panicked: {e}")))??;

    if actual != expected {
        return Err(ChecksumError::Mismatch { expected, actual });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{compute_file_sha256, normalize_sha256, verify_file_sha256, ChecksumError};
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::sync::watch;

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
        assert!(verify_file_sha256(&path, &HELLO_SHA256.to_ascii_uppercase(), None)
            .await
            .is_ok());

        let wrong = "0".repeat(64);
        let err = verify_file_sha256(&path, &wrong, None).await.unwrap_err();
        assert!(matches!(err, ChecksumError::Mismatch { .. }));
        assert!(err.to_string().contains("SHA-256 mismatch"), "err={err}");

        let (_tx, cancel_rx) = watch::channel(true);
        let cancelled = verify_file_sha256(&path, HELLO_SHA256, Some(cancel_rx))
            .await
            .unwrap_err();
        assert_eq!(cancelled, ChecksumError::Cancelled);

        let _ = std::fs::remove_file(&path);
    }
}
