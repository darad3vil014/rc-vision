use rc_vision_core::{RcError, RcResult};
use rusqlite::Connection;

const INITIAL_SCHEMA_SQL: &str = r#"
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    host TEXT NOT NULL,
    http_port INTEGER NOT NULL,
    rtsp_port INTEGER NOT NULL,
    use_https INTEGER NOT NULL,
    verify_tls INTEGER NOT NULL,
    vendor_json TEXT NOT NULL,
    kind_json TEXT NOT NULL,
    manufacturer TEXT,
    model TEXT,
    firmware_version TEXT,
    serial_number TEXT,
    mac_address TEXT,
    onvif_xaddr TEXT,
    transport_json TEXT NOT NULL,
    building TEXT,
    location TEXT,
    department TEXT,
    capabilities_json TEXT NOT NULL,
    has_saved_credentials INTEGER NOT NULL DEFAULT 0,
    last_seen_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS channels (
    id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    channel_number INTEGER NOT NULL,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS stream_profiles (
    id TEXT PRIMARY KEY,
    channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    token TEXT NOT NULL,
    name TEXT NOT NULL,
    kind_json TEXT NOT NULL,
    rtsp_uri TEXT NOT NULL,
    codec_json TEXT NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    fps REAL NOT NULL,
    bitrate_kbps INTEGER NOT NULL,
    audio_enabled INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS device_groups (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    building TEXT,
    location TEXT,
    department TEXT
);

CREATE TABLE IF NOT EXISTS device_group_members (
    group_id TEXT NOT NULL REFERENCES device_groups(id) ON DELETE CASCADE,
    channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, channel_id)
);

CREATE TABLE IF NOT EXISTS favorites (
    channel_id TEXT PRIMARY KEY REFERENCES channels(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    added_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS saved_layouts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    layout_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS session_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    state_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS local_recordings (
    id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    source_json TEXT NOT NULL,
    start_time TEXT NOT NULL,
    end_time TEXT NOT NULL,
    file_path TEXT,
    remote_uri TEXT,
    codec TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    has_motion INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_local_recordings_time
    ON local_recordings(device_id, channel_id, start_time, end_time);

CREATE TABLE IF NOT EXISTS health_events (
    id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL,
    device_name TEXT NOT NULL,
    severity_json TEXT NOT NULL,
    message TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    settings_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
"#;

pub fn run_migrations(conn: &Connection) -> RcResult<()> {
    conn.execute_batch(INITIAL_SCHEMA_SQL)
        .map_err(|e| RcError::Storage(format!("schema initialization failed: {e}")))?;
    Ok(())
}
