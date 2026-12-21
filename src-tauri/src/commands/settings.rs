use std::sync::Arc;
use tauri::{AppHandle, State};

use crate::engine::promote_queued_downloads;
use crate::models::{AppSettings, AppState};

#[tauri::command]
pub async fn get_settings(state: State<'_, Arc<AppState>>) -> Result<AppSettings, String> {
    let settings = state.settings.read().await;
    Ok(settings.clone())
}

pub fn sanitize_settings(mut settings: AppSettings) -> Result<AppSettings, String> {
    let trimmed_dir = settings.default_save_dir.trim().to_string();
    if trimmed_dir.is_empty() {
        return Err("Default download folder cannot be empty".to_string());
    }
    settings.default_save_dir = trimmed_dir;
    settings.default_connections = settings.default_connections.clamp(1, 16);
    settings.max_concurrent_downloads = settings.max_concurrent_downloads.clamp(1, 10);
    settings.global_speed_limit_bps = settings.global_speed_limit_bps.filter(|&bps| bps > 0);
    Ok(settings)
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let sanitized = sanitize_settings(settings)?;
    state.db.save_settings_async(sanitized.clone()).await?;
    {
        let mut current = state.settings.write().await;
        *current = sanitized.clone();
    }
    state
        .global_limiter
        .set_rate(sanitized.global_speed_limit_bps);
    state.set_minimize_to_tray(sanitized.minimize_to_tray);
    state.set_clipboard_watch(sanitized.clipboard_watch);
    promote_queued_downloads(Some(app), Arc::clone(state.inner())).await;
    Ok(sanitized)
}

#[cfg(test)]
mod tests {
    use super::sanitize_settings;
    use crate::models::AppSettings;

    #[test]
    fn sanitize_settings_clamps_bounds_and_rejects_empty_dir() {
        let empty = AppSettings {
            default_save_dir: "   ".to_string(),
            ..AppSettings::default()
        };
        assert!(sanitize_settings(empty).is_err());

        let out_of_range = AppSettings {
            default_save_dir: "  C:\\Downloads  ".to_string(),
            default_connections: 0,
            max_concurrent_downloads: 99,
            global_speed_limit_bps: Some(0),
            ..AppSettings::default()
        };
        let sanitized = sanitize_settings(out_of_range).unwrap();
        assert_eq!(sanitized.default_save_dir, "C:\\Downloads");
        assert_eq!(sanitized.default_connections, 1);
        assert_eq!(sanitized.max_concurrent_downloads, 10);
        assert_eq!(sanitized.global_speed_limit_bps, None);
    }
}
