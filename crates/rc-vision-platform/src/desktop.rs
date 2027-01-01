#[cfg(target_os = "linux")]
use ashpd::desktop::settings::{ColorScheme, Settings as PortalSettings};
use notify_rust::Notification;
#[cfg(not(target_os = "macos"))]
use notify_rust::Urgency;
use rc_vision_core::{AlertSeverity, ThemeMode};
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use tracing::debug;
use tracing::warn;

/// Detect whether the host desktop prefers Dark or Light theme via XDG Desktop Portal on Linux,
/// Windows personalization registry on Windows, or dark fallback elsewhere.
pub async fn detect_system_theme_async() -> ThemeMode {
    #[cfg(target_os = "linux")]
    {
        match PortalSettings::new().await {
            Ok(settings) => match settings.color_scheme().await {
                Ok(ColorScheme::PreferDark) => return ThemeMode::Dark,
                Ok(ColorScheme::PreferLight) => return ThemeMode::Light,
                Ok(ColorScheme::NoPreference) => {}
                Err(err) => debug!(error = %err, "portal color_scheme query failed"),
            },
            Err(err) => debug!(error = %err, "XDG desktop portal settings proxy unavailable"),
        }

        if let Ok(gtk_theme) = std::env::var("GTK_THEME")
            && gtk_theme.to_ascii_lowercase().contains("dark")
        {
            return ThemeMode::Dark;
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "AppsUseLightTheme",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains("0x1") {
                return ThemeMode::Light;
            }
        }
    }

    ThemeMode::Dark
}

/// Send a native desktop notification (non-blocking, safely no-ops if notification daemon unavailable).
pub fn send_desktop_notification(title: &str, body: &str, severity: AlertSeverity) {
    #[cfg(not(target_os = "macos"))]
    let urgency = match severity {
        AlertSeverity::Info => Urgency::Low,
        AlertSeverity::Warning => Urgency::Normal,
        AlertSeverity::Critical => Urgency::Critical,
    };
    #[cfg(target_os = "macos")]
    let _ = severity;

    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        let mut notif = Notification::new();
        notif
            .appname("RC Vision")
            .summary(&title)
            .body(&body)
            .icon("camera-video");
        #[cfg(not(target_os = "macos"))]
        notif.urgency(urgency);
        if let Err(err) = notif.show() {
            warn!(error = %err, "failed to send desktop notification");
        }
    });
}

/// Native open-file dialog (uses XDG Desktop Portal on Linux, native explorer on Windows/macOS).
pub fn pick_import_json_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Import RC Vision Device Configuration")
        .add_filter("JSON Configuration", &["json"])
        .pick_file()
}

/// Native save-file dialog for exporting device configuration JSON.
pub fn pick_export_json_file(default_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Export RC Vision Device Configuration")
        .set_file_name(default_name)
        .add_filter("JSON Configuration", &["json"])
        .save_file()
}

/// Native save-file dialog for exporting recordings or snapshots.
pub fn pick_export_media_file(default_name: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Export Media")
        .set_file_name(default_name)
        .add_filter("Media File", extensions)
        .save_file()
}

/// Native folder picker for recordings / snapshots directory.
pub fn pick_directory(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}
