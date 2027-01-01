use crate::export::DeviceExportBundle;
use crate::schema::run_migrations;
use chrono::{DateTime, Utc};
use rc_vision_core::{
    AppSettings, CameraGroup, Channel, Device, DeviceCapabilities, DeviceKind, HealthAlert,
    LayoutConfig, RcError, RcResult, RecordingSegment, RecordingSource, SessionState, StreamKind,
    StreamProfile, StreamTransport, VendorKind, VideoCodec,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Thread-safe SQLite repository backing devices, groups, favorites, layouts,
/// local recording indices, health alerts, and settings.
#[derive(Clone)]
pub struct StorageRepository {
    conn: Arc<Mutex<Connection>>,
}

impl StorageRepository {
    pub fn open(path: &Path) -> RcResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .map_err(|e| RcError::Storage(format!("failed to open sqlite db: {e}")))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| RcError::Storage(format!("failed to set WAL mode: {e}")))?;
        run_migrations(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open_in_memory() -> RcResult<Self> {
        let conn = Connection::open_in_memory()
            .map_err(|e| RcError::Storage(format!("failed to open in-memory sqlite db: {e}")))?;
        run_migrations(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn with_conn<T>(&self, f: impl FnOnce(&mut Connection) -> RcResult<T>) -> RcResult<T> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| RcError::Storage("storage mutex poisoned".into()))?;
        f(&mut guard)
    }

    pub fn upsert_device(&self, device: &Device) -> RcResult<()> {
        self.with_conn(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| RcError::Storage(e.to_string()))?;

            let vendor_json = to_json(&device.vendor)?;
            let kind_json = to_json(&device.kind)?;
            let transport_json = to_json(&device.transport)?;
            let capabilities_json = to_json(&device.capabilities)?;
            let last_seen = device.last_seen_at.map(|t| t.to_rfc3339());

            tx.execute(
                r#"
                INSERT INTO devices (
                    id, name, host, http_port, rtsp_port, use_https, verify_tls,
                    vendor_json, kind_json, manufacturer, model, firmware_version,
                    serial_number, mac_address, onvif_xaddr, transport_json,
                    building, location, department, capabilities_json,
                    has_saved_credentials, last_seen_at, created_at, updated_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                    ?8, ?9, ?10, ?11, ?12,
                    ?13, ?14, ?15, ?16,
                    ?17, ?18, ?19, ?20,
                    ?21, ?22, ?23, ?24
                )
                ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    host = excluded.host,
                    http_port = excluded.http_port,
                    rtsp_port = excluded.rtsp_port,
                    use_https = excluded.use_https,
                    verify_tls = excluded.verify_tls,
                    vendor_json = excluded.vendor_json,
                    kind_json = excluded.kind_json,
                    manufacturer = excluded.manufacturer,
                    model = excluded.model,
                    firmware_version = excluded.firmware_version,
                    serial_number = excluded.serial_number,
                    mac_address = excluded.mac_address,
                    onvif_xaddr = excluded.onvif_xaddr,
                    transport_json = excluded.transport_json,
                    building = excluded.building,
                    location = excluded.location,
                    department = excluded.department,
                    capabilities_json = excluded.capabilities_json,
                    has_saved_credentials = excluded.has_saved_credentials,
                    last_seen_at = excluded.last_seen_at,
                    updated_at = excluded.updated_at
                "#,
                params![
                    device.id.to_string(),
                    device.name,
                    device.host,
                    i64::from(device.http_port),
                    i64::from(device.rtsp_port),
                    i64::from(device.use_https),
                    i64::from(device.verify_tls),
                    vendor_json,
                    kind_json,
                    device.manufacturer,
                    device.model,
                    device.firmware_version,
                    device.serial_number,
                    device.mac_address,
                    device.onvif_xaddr,
                    transport_json,
                    device.building,
                    device.location,
                    device.department,
                    capabilities_json,
                    i64::from(device.has_saved_credentials),
                    last_seen,
                    device.created_at.to_rfc3339(),
                    device.updated_at.to_rfc3339(),
                ],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;

            // Replace channels + profiles cleanly while preserving channel IDs for favorites/groups.
            let mut existing_channel_ids: Vec<String> = Vec::new();
            {
                let mut stmt = tx
                    .prepare("SELECT id FROM channels WHERE device_id = ?1")
                    .map_err(|e| RcError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map([device.id.to_string()], |row| row.get::<_, String>(0))
                    .map_err(|e| RcError::Storage(e.to_string()))?;
                for r in rows {
                    existing_channel_ids.push(r.map_err(|e| RcError::Storage(e.to_string()))?);
                }
            }

            let new_ids: Vec<String> = device.channels.iter().map(|c| c.id.to_string()).collect();
            for old_id in existing_channel_ids {
                if !new_ids.contains(&old_id) {
                    tx.execute("DELETE FROM channels WHERE id = ?1", [old_id])
                        .map_err(|e| RcError::Storage(e.to_string()))?;
                }
            }

            for ch in &device.channels {
                tx.execute(
                    r#"
                    INSERT INTO channels (id, device_id, channel_number, name, enabled)
                    VALUES (?1, ?2, ?3, ?4, ?5)
                    ON CONFLICT(id) DO UPDATE SET
                        channel_number = excluded.channel_number,
                        name = excluded.name,
                        enabled = excluded.enabled
                    "#,
                    params![
                        ch.id.to_string(),
                        device.id.to_string(),
                        i64::from(ch.channel_number),
                        ch.name,
                        i64::from(ch.enabled),
                    ],
                )
                .map_err(|e| RcError::Storage(e.to_string()))?;

                tx.execute(
                    "DELETE FROM stream_profiles WHERE channel_id = ?1",
                    [ch.id.to_string()],
                )
                .map_err(|e| RcError::Storage(e.to_string()))?;

                for prof in &ch.profiles {
                    tx.execute(
                        r#"
                        INSERT INTO stream_profiles (
                            id, channel_id, token, name, kind_json, rtsp_uri,
                            codec_json, width, height, fps, bitrate_kbps, audio_enabled
                        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                        "#,
                        params![
                            prof.id.to_string(),
                            ch.id.to_string(),
                            prof.token,
                            prof.name,
                            to_json(&prof.kind)?,
                            prof.rtsp_uri,
                            to_json(&prof.codec)?,
                            i64::from(prof.width),
                            i64::from(prof.height),
                            f64::from(prof.fps),
                            i64::from(prof.bitrate_kbps),
                            i64::from(prof.audio_enabled),
                        ],
                    )
                    .map_err(|e| RcError::Storage(e.to_string()))?;
                }
            }

            tx.commit().map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn list_devices(&self) -> RcResult<Vec<Device>> {
        self.with_conn(|conn| load_devices_internal(conn, None))
    }

    pub fn get_device(&self, id: Uuid) -> RcResult<Option<Device>> {
        self.with_conn(|conn| {
            let mut list = load_devices_internal(conn, Some(id))?;
            Ok(list.pop())
        })
    }

    pub fn delete_device(&self, id: Uuid) -> RcResult<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM devices WHERE id = ?1", [id.to_string()])
                .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn rename_channel(&self, channel_id: Uuid, new_name: &str) -> RcResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE channels SET name = ?2 WHERE id = ?1",
                params![channel_id.to_string(), new_name],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn search_devices(&self, query: &str) -> RcResult<Vec<Device>> {
        let q = query.trim().to_ascii_lowercase();
        let all = self.list_devices()?;
        if q.is_empty() {
            return Ok(all);
        }
        Ok(all
            .into_iter()
            .filter(|d| {
                d.name.to_ascii_lowercase().contains(&q)
                    || d.host.to_ascii_lowercase().contains(&q)
                    || d.manufacturer
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || d.model
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || d.building
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || d.location
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || d.department
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || d.channels
                        .iter()
                        .any(|c| c.name.to_ascii_lowercase().contains(&q))
            })
            .collect())
    }

    pub fn upsert_group(&self, group: &CameraGroup) -> RcResult<()> {
        self.with_conn(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| RcError::Storage(e.to_string()))?;
            tx.execute(
                r#"
                INSERT INTO device_groups (id, name, description, building, location, department)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    description = excluded.description,
                    building = excluded.building,
                    location = excluded.location,
                    department = excluded.department
                "#,
                params![
                    group.id.to_string(),
                    group.name,
                    group.description,
                    group.building,
                    group.location,
                    group.department,
                ],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;

            tx.execute(
                "DELETE FROM device_group_members WHERE group_id = ?1",
                [group.id.to_string()],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;

            for ch_id in &group.channel_ids {
                tx.execute(
                    "INSERT OR IGNORE INTO device_group_members (group_id, channel_id) VALUES (?1, ?2)",
                    params![group.id.to_string(), ch_id.to_string()],
                )
                .map_err(|e| RcError::Storage(e.to_string()))?;
            }
            tx.commit().map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn list_groups(&self) -> RcResult<Vec<CameraGroup>> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT id, name, description, building, location, department FROM device_groups ORDER BY name")
                .map_err(|e| RcError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                })
                .map_err(|e| RcError::Storage(e.to_string()))?;

            let mut groups = Vec::new();
            for row in rows {
                let (id_str, name, description, building, location, department) =
                    row.map_err(|e| RcError::Storage(e.to_string()))?;
                let id = parse_uuid(&id_str)?;
                let mut m_stmt = conn
                    .prepare("SELECT channel_id FROM device_group_members WHERE group_id = ?1")
                    .map_err(|e| RcError::Storage(e.to_string()))?;
                let m_rows = m_stmt
                    .query_map([&id_str], |r| r.get::<_, String>(0))
                    .map_err(|e| RcError::Storage(e.to_string()))?;
                let mut channel_ids = Vec::new();
                for mr in m_rows {
                    let cid = mr.map_err(|e| RcError::Storage(e.to_string()))?;
                    channel_ids.push(parse_uuid(&cid)?);
                }
                groups.push(CameraGroup {
                    id,
                    name,
                    description,
                    building,
                    location,
                    department,
                    channel_ids,
                });
            }
            Ok(groups)
        })
    }

    pub fn delete_group(&self, id: Uuid) -> RcResult<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM device_groups WHERE id = ?1", [id.to_string()])
                .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn set_favorite(&self, channel_id: Uuid, favorite: bool) -> RcResult<()> {
        self.with_conn(|conn| {
            if favorite {
                conn.execute(
                    r#"
                    INSERT INTO favorites (channel_id, sort_order, added_at)
                    VALUES (?1, COALESCE((SELECT MAX(sort_order) + 1 FROM favorites), 0), ?2)
                    ON CONFLICT(channel_id) DO NOTHING
                    "#,
                    params![channel_id.to_string(), Utc::now().to_rfc3339()],
                )
                .map_err(|e| RcError::Storage(e.to_string()))?;
            } else {
                conn.execute(
                    "DELETE FROM favorites WHERE channel_id = ?1",
                    [channel_id.to_string()],
                )
                .map_err(|e| RcError::Storage(e.to_string()))?;
            }
            Ok(())
        })
    }

    pub fn list_favorites(&self) -> RcResult<Vec<Uuid>> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT channel_id FROM favorites ORDER BY sort_order, added_at")
                .map_err(|e| RcError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| RcError::Storage(e.to_string()))?;
            let mut ids = Vec::new();
            for row in rows {
                let s = row.map_err(|e| RcError::Storage(e.to_string()))?;
                ids.push(parse_uuid(&s)?);
            }
            Ok(ids)
        })
    }

    pub fn save_layout(&self, layout: &LayoutConfig) -> RcResult<()> {
        self.with_conn(|conn| {
            let layout_json = to_json(layout)?;
            conn.execute(
                r#"
                INSERT INTO saved_layouts (id, name, layout_json, updated_at)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    layout_json = excluded.layout_json,
                    updated_at = excluded.updated_at
                "#,
                params![
                    layout.id.to_string(),
                    layout.name,
                    layout_json,
                    Utc::now().to_rfc3339(),
                ],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn list_layouts(&self) -> RcResult<Vec<LayoutConfig>> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT layout_json FROM saved_layouts ORDER BY name")
                .map_err(|e| RcError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| RcError::Storage(e.to_string()))?;
            let mut layouts = Vec::new();
            for row in rows {
                let json = row.map_err(|e| RcError::Storage(e.to_string()))?;
                layouts.push(from_json(&json)?);
            }
            Ok(layouts)
        })
    }

    pub fn delete_layout(&self, id: Uuid) -> RcResult<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM saved_layouts WHERE id = ?1", [id.to_string()])
                .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn save_session(&self, state: &SessionState) -> RcResult<()> {
        self.with_conn(|conn| {
            let state_json = to_json(state)?;
            conn.execute(
                r#"
                INSERT INTO session_state (id, state_json, updated_at)
                VALUES (1, ?1, ?2)
                ON CONFLICT(id) DO UPDATE SET
                    state_json = excluded.state_json,
                    updated_at = excluded.updated_at
                "#,
                params![state_json, Utc::now().to_rfc3339()],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn load_session(&self) -> RcResult<SessionState> {
        self.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT state_json FROM session_state WHERE id = 1",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| RcError::Storage(e.to_string()))?;
            match raw {
                Some(s) => from_json(&s),
                None => Ok(SessionState::default()),
            }
        })
    }

    pub fn save_settings(&self, settings: &AppSettings) -> RcResult<()> {
        self.with_conn(|conn| {
            let json = to_json(settings)?;
            conn.execute(
                r#"
                INSERT INTO app_settings (id, settings_json, updated_at)
                VALUES (1, ?1, ?2)
                ON CONFLICT(id) DO UPDATE SET
                    settings_json = excluded.settings_json,
                    updated_at = excluded.updated_at
                "#,
                params![json, Utc::now().to_rfc3339()],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn load_settings(&self) -> RcResult<AppSettings> {
        self.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT settings_json FROM app_settings WHERE id = 1",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| RcError::Storage(e.to_string()))?;
            match raw {
                Some(s) => from_json(&s),
                None => Ok(AppSettings::default()),
            }
        })
    }

    pub fn record_local_segment(&self, seg: &RecordingSegment) -> RcResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                r#"
                INSERT INTO local_recordings (
                    id, device_id, channel_id, source_json, start_time, end_time,
                    file_path, remote_uri, codec, size_bytes, has_motion
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                ON CONFLICT(id) DO UPDATE SET
                    end_time = excluded.end_time,
                    size_bytes = excluded.size_bytes,
                    has_motion = excluded.has_motion
                "#,
                params![
                    seg.id.to_string(),
                    seg.device_id.to_string(),
                    seg.channel_id.to_string(),
                    to_json(&seg.source)?,
                    seg.start_time.to_rfc3339(),
                    seg.end_time.to_rfc3339(),
                    seg.file_path,
                    seg.remote_uri,
                    seg.codec,
                    seg.size_bytes as i64,
                    i64::from(seg.has_motion),
                ],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn query_local_segments(
        &self,
        channel_id: Option<Uuid>,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> RcResult<Vec<RecordingSegment>> {
        self.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, device_id, channel_id, source_json, start_time, end_time, file_path, remote_uri, codec, size_bytes, has_motion FROM local_recordings WHERE end_time >= ?1 AND start_time <= ?2",
            );
            if channel_id.is_some() {
                sql.push_str(" AND channel_id = ?3");
            }
            sql.push_str(" ORDER BY start_time ASC");

            let mut stmt = conn
                .prepare(&sql)
                .map_err(|e| RcError::Storage(e.to_string()))?;

            let start_s = start.to_rfc3339();
            let end_s = end.to_rfc3339();

            type RawRecordingRow = (
                String,
                String,
                String,
                String,
                String,
                String,
                Option<String>,
                Option<String>,
                String,
                i64,
                i64,
            );
            let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<RawRecordingRow> {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                ))
            };

            let rows = if let Some(cid) = channel_id {
                stmt.query_map(params![start_s, end_s, cid.to_string()], map_row)
            } else {
                stmt.query_map(params![start_s, end_s], map_row)
            }
            .map_err(|e| RcError::Storage(e.to_string()))?;

            let mut out = Vec::new();
            for row in rows {
                let (
                    id_s,
                    dev_s,
                    ch_s,
                    source_json,
                    st_s,
                    et_s,
                    file_path,
                    remote_uri,
                    codec,
                    size_bytes,
                    has_motion,
                ) = row.map_err(|e| RcError::Storage(e.to_string()))?;
                let source: RecordingSource = from_json(&source_json)?;
                out.push(RecordingSegment {
                    id: parse_uuid(&id_s)?,
                    device_id: parse_uuid(&dev_s)?,
                    channel_id: parse_uuid(&ch_s)?,
                    source,
                    start_time: parse_dt(&st_s)?,
                    end_time: parse_dt(&et_s)?,
                    file_path,
                    remote_uri,
                    codec,
                    size_bytes: size_bytes.max(0) as u64,
                    has_motion: has_motion != 0,
                });
            }
            Ok(out)
        })
    }

    pub fn insert_health_alert(&self, alert: &HealthAlert) -> RcResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                r#"
                INSERT INTO health_events (id, device_id, device_name, severity_json, message, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                "#,
                params![
                    alert.id.to_string(),
                    alert.device_id.to_string(),
                    alert.device_name,
                    to_json(&alert.severity)?,
                    alert.message,
                    alert.created_at.to_rfc3339(),
                ],
            )
            .map_err(|e| RcError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    pub fn list_recent_health_alerts(&self, limit: usize) -> RcResult<Vec<HealthAlert>> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT id, device_id, device_name, severity_json, message, created_at FROM health_events ORDER BY created_at DESC LIMIT ?1")
                .map_err(|e| RcError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([limit as i64], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                })
                .map_err(|e| RcError::Storage(e.to_string()))?;
            let mut out = Vec::new();
            for row in rows {
                let (id_s, dev_s, name, sev_json, msg, ts_s) =
                    row.map_err(|e| RcError::Storage(e.to_string()))?;
                out.push(HealthAlert {
                    id: parse_uuid(&id_s)?,
                    device_id: parse_uuid(&dev_s)?,
                    device_name: name,
                    severity: from_json(&sev_json)?,
                    message: msg,
                    created_at: parse_dt(&ts_s)?,
                });
            }
            Ok(out)
        })
    }

    pub fn export_bundle(&self) -> RcResult<DeviceExportBundle> {
        let devices = self.list_devices()?;
        let groups = self.list_groups()?;
        let favs = self.list_favorites()?;
        let layouts = self.list_layouts()?;
        Ok(DeviceExportBundle::new(devices, groups, favs, layouts))
    }

    pub fn import_bundle(&self, bundle: &DeviceExportBundle) -> RcResult<()> {
        for dev in &bundle.devices {
            self.upsert_device(dev)?;
        }
        for grp in &bundle.groups {
            self.upsert_group(grp)?;
        }
        for fav in &bundle.favorite_channel_ids {
            let _ = self.set_favorite(*fav, true);
        }
        for layout in &bundle.layouts {
            self.save_layout(layout)?;
        }
        Ok(())
    }
}

fn load_devices_internal(conn: &Connection, filter_id: Option<Uuid>) -> RcResult<Vec<Device>> {
    let sql = match filter_id {
        Some(_) => {
            "SELECT id, name, host, http_port, rtsp_port, use_https, verify_tls, vendor_json, kind_json, manufacturer, model, firmware_version, serial_number, mac_address, onvif_xaddr, transport_json, building, location, department, capabilities_json, has_saved_credentials, last_seen_at, created_at, updated_at FROM devices WHERE id = ?1"
        }
        None => {
            "SELECT id, name, host, http_port, rtsp_port, use_https, verify_tls, vendor_json, kind_json, manufacturer, model, firmware_version, serial_number, mac_address, onvif_xaddr, transport_json, building, location, department, capabilities_json, has_saved_credentials, last_seen_at, created_at, updated_at FROM devices ORDER BY name COLLATE NOCASE"
        }
    };

    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| RcError::Storage(e.to_string()))?;

    let mut raw_rows = Vec::new();
    let row_mapper = |row: &rusqlite::Row<'_>| -> rusqlite::Result<_> {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, i64>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, String>(8)?,
            row.get::<_, Option<String>>(9)?,
            row.get::<_, Option<String>>(10)?,
            row.get::<_, Option<String>>(11)?,
            row.get::<_, Option<String>>(12)?,
            row.get::<_, Option<String>>(13)?,
            row.get::<_, Option<String>>(14)?,
            row.get::<_, String>(15)?,
            row.get::<_, Option<String>>(16)?,
            row.get::<_, Option<String>>(17)?,
            row.get::<_, Option<String>>(18)?,
            row.get::<_, String>(19)?,
            row.get::<_, i64>(20)?,
            row.get::<_, Option<String>>(21)?,
            row.get::<_, String>(22)?,
            row.get::<_, String>(23)?,
        ))
    };

    if let Some(id) = filter_id {
        let rows = stmt
            .query_map([id.to_string()], row_mapper)
            .map_err(|e| RcError::Storage(e.to_string()))?;
        for r in rows {
            raw_rows.push(r.map_err(|e| RcError::Storage(e.to_string()))?);
        }
    } else {
        let rows = stmt
            .query_map([], row_mapper)
            .map_err(|e| RcError::Storage(e.to_string()))?;
        for r in rows {
            raw_rows.push(r.map_err(|e| RcError::Storage(e.to_string()))?);
        }
    }

    let mut devices = Vec::with_capacity(raw_rows.len());
    for (
        id_s,
        name,
        host,
        http_port,
        rtsp_port,
        use_https,
        verify_tls,
        vendor_json,
        kind_json,
        manufacturer,
        model,
        firmware_version,
        serial_number,
        mac_address,
        onvif_xaddr,
        transport_json,
        building,
        location,
        department,
        capabilities_json,
        has_saved_credentials,
        last_seen_at,
        created_at,
        updated_at,
    ) in raw_rows
    {
        let device_id = parse_uuid(&id_s)?;
        let channels = load_channels_internal(conn, device_id)?;
        let vendor: VendorKind = from_json(&vendor_json)?;
        let kind: DeviceKind = from_json(&kind_json)?;
        let transport: StreamTransport = from_json(&transport_json)?;
        let capabilities: DeviceCapabilities = from_json(&capabilities_json)?;

        devices.push(Device {
            id: device_id,
            name,
            host,
            http_port: http_port as u16,
            rtsp_port: rtsp_port as u16,
            use_https: use_https != 0,
            verify_tls: verify_tls != 0,
            vendor,
            kind,
            manufacturer,
            model,
            firmware_version,
            serial_number,
            mac_address,
            onvif_xaddr,
            transport,
            building,
            location,
            department,
            capabilities,
            channels,
            has_saved_credentials: has_saved_credentials != 0,
            last_seen_at: last_seen_at.as_deref().map(parse_dt).transpose()?,
            created_at: parse_dt(&created_at)?,
            updated_at: parse_dt(&updated_at)?,
        });
    }

    Ok(devices)
}

fn load_channels_internal(conn: &Connection, device_id: Uuid) -> RcResult<Vec<Channel>> {
    let mut stmt = conn
        .prepare("SELECT id, channel_number, name, enabled FROM channels WHERE device_id = ?1 ORDER BY channel_number ASC")
        .map_err(|e| RcError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map([device_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| RcError::Storage(e.to_string()))?;

    let mut channels = Vec::new();
    for r in rows {
        let (cid_s, channel_number, name, enabled) =
            r.map_err(|e| RcError::Storage(e.to_string()))?;
        let cid = parse_uuid(&cid_s)?;
        let profiles = load_profiles_internal(conn, cid)?;
        channels.push(Channel {
            id: cid,
            device_id,
            channel_number: channel_number as u32,
            name,
            enabled: enabled != 0,
            profiles,
        });
    }
    Ok(channels)
}

fn load_profiles_internal(conn: &Connection, channel_id: Uuid) -> RcResult<Vec<StreamProfile>> {
    let mut stmt = conn
        .prepare("SELECT id, token, name, kind_json, rtsp_uri, codec_json, width, height, fps, bitrate_kbps, audio_enabled FROM stream_profiles WHERE channel_id = ?1")
        .map_err(|e| RcError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map([channel_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, f64>(8)?,
                row.get::<_, i64>(9)?,
                row.get::<_, i64>(10)?,
            ))
        })
        .map_err(|e| RcError::Storage(e.to_string()))?;

    let mut profiles = Vec::new();
    for r in rows {
        let (
            pid_s,
            token,
            name,
            kind_json,
            rtsp_uri,
            codec_json,
            width,
            height,
            fps,
            bitrate_kbps,
            audio_enabled,
        ) = r.map_err(|e| RcError::Storage(e.to_string()))?;
        let kind: StreamKind = from_json(&kind_json)?;
        let codec: VideoCodec = from_json(&codec_json)?;
        profiles.push(StreamProfile {
            id: parse_uuid(&pid_s)?,
            token,
            name,
            kind,
            rtsp_uri,
            codec,
            width: width.max(0) as u32,
            height: height.max(0) as u32,
            fps: fps as f32,
            bitrate_kbps: bitrate_kbps.max(0) as u32,
            audio_enabled: audio_enabled != 0,
        });
    }
    Ok(profiles)
}

fn to_json<T: serde::Serialize>(val: &T) -> RcResult<String> {
    serde_json::to_string(val).map_err(|e| RcError::Storage(format!("json encode error: {e}")))
}

fn from_json<T: serde::de::DeserializeOwned>(raw: &str) -> RcResult<T> {
    serde_json::from_str(raw).map_err(|e| RcError::Storage(format!("json decode error: {e}")))
}

fn parse_uuid(s: &str) -> RcResult<Uuid> {
    Uuid::parse_str(s).map_err(|e| RcError::Storage(format!("invalid uuid '{s}': {e}")))
}

fn parse_dt(s: &str) -> RcResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| RcError::Storage(format!("invalid timestamp '{s}': {e}")))
}
