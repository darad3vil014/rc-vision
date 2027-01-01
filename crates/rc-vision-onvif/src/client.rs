use crate::ws_security::{wrap_soap_envelope, xml_escape};
use crate::xml::{check_soap_fault, extract_elements, find_all_texts, find_first_text};
use chrono::{DateTime, NaiveDateTime, Utc};
use rc_vision_core::{
    DeviceCapabilities, DeviceCredentials, RcError, RcResult, RecordingSegment, RecordingSource,
    RemoteDeviceConfig, StreamKind, StreamProfile, StreamTransport, VideoCodec,
};
use reqwest::Client;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct OnvifDeviceInfo {
    pub manufacturer: String,
    pub model: String,
    pub firmware_version: String,
    pub serial_number: String,
    pub hardware_id: String,
}

#[derive(Debug, Clone)]
pub struct OnvifServiceEndpoints {
    pub device_xaddr: String,
    pub media_xaddr: Option<String>,
    pub media2_xaddr: Option<String>,
    pub imaging_xaddr: Option<String>,
    pub search_xaddr: Option<String>,
    pub replay_xaddr: Option<String>,
    pub ptz_xaddr: Option<String>,
    pub events_xaddr: Option<String>,
}

/// Async ONVIF SOAP client (Device, Media, Media2, Imaging, Search/Replay Profile G).
#[derive(Clone)]
pub struct OnvifClient {
    http: Client,
    timeout: Duration,
}

impl OnvifClient {
    pub fn new(timeout_ms: u64, verify_tls: bool) -> RcResult<Self> {
        let http = Client::builder()
            .timeout(Duration::from_millis(timeout_ms.max(500)))
            .danger_accept_invalid_certs(!verify_tls)
            .build()
            .map_err(|e| RcError::Network(format!("failed to build ONVIF HTTP client: {e}")))?;
        Ok(Self {
            http,
            timeout: Duration::from_millis(timeout_ms.max(500)),
        })
    }

    async fn soap_call(
        &self,
        xaddr: &str,
        action_body: &str,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<String> {
        let envelope = wrap_soap_envelope(action_body, creds);
        let resp = self
            .http
            .post(xaddr)
            .timeout(self.timeout)
            .header("Content-Type", "application/soap+xml; charset=utf-8")
            .body(envelope.clone())
            .send()
            .await
            .map_err(|e| RcError::Network(format!("ONVIF request to {xaddr} failed: {e}")))?;

        let mut status = resp.status();
        let final_url = resp.url().clone();
        let digest_challenge = resp
            .headers()
            .get_all("www-authenticate")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|s| s.trim_start().to_ascii_lowercase().starts_with("digest "))
            .map(str::to_string);
        let has_www_auth = resp.headers().contains_key("www-authenticate");
        let mut text = resp
            .text()
            .await
            .map_err(|e| RcError::Network(format!("ONVIF response read failed: {e}")))?;

        // Many DVRs/NVRs (Dahua, CP Plus, Hikvision, Uniview) require HTTP Digest/Basic auth
        // on /onvif/device_service in addition to or instead of SOAP WS-Security.
        if status.as_u16() == 401 {
            let Some(creds) = creds else {
                return Err(RcError::AuthRequired {
                    target: xaddr.to_string(),
                });
            };
            if has_www_auth || digest_challenge.is_some() {
                let uri_path = match final_url.query() {
                    Some(q) => format!("{}?{q}", final_url.path()),
                    None => final_url.path().to_string(),
                };
                let mut retry = self
                    .http
                    .post(final_url)
                    .timeout(self.timeout)
                    .header("Content-Type", "application/soap+xml; charset=utf-8")
                    .body(envelope);
                if let Some(challenge) = digest_challenge {
                    let auth_hdr = rc_vision_core::build_digest_header(
                        "POST",
                        &uri_path,
                        &creds.username,
                        creds.password.expose(),
                        &challenge,
                    )?;
                    retry = retry.header("Authorization", auth_hdr);
                } else {
                    retry = retry.basic_auth(&creds.username, Some(creds.password.expose()));
                }
                let retry_resp = retry.send().await.map_err(|e| {
                    RcError::Network(format!(
                        "authenticated ONVIF request to {xaddr} failed: {e}"
                    ))
                })?;
                status = retry_resp.status();
                text = retry_resp
                    .text()
                    .await
                    .map_err(|e| RcError::Network(format!("ONVIF response read failed: {e}")))?;
            }
        }

        if status.as_u16() == 401 || status.as_u16() == 403 {
            if creds.is_none() {
                return Err(RcError::AuthRequired {
                    target: xaddr.to_string(),
                });
            }
            return Err(RcError::AuthFailed {
                target: xaddr.to_string(),
                reason: format!("HTTP {status}"),
            });
        }

        if !status.is_success() && !text.contains("Fault") {
            return Err(RcError::Network(format!(
                "ONVIF endpoint {xaddr} returned HTTP {status}"
            )));
        }

        check_soap_fault(&text, xaddr)?;
        Ok(text)
    }

    /// Discover ONVIF service endpoints via `GetServices` (with `GetCapabilities` fallback).
    pub async fn get_services(
        &self,
        device_xaddr: &str,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<(OnvifServiceEndpoints, DeviceCapabilities)> {
        let mut endpoints = OnvifServiceEndpoints {
            device_xaddr: device_xaddr.to_string(),
            media_xaddr: None,
            media2_xaddr: None,
            imaging_xaddr: None,
            search_xaddr: None,
            replay_xaddr: None,
            ptz_xaddr: None,
            events_xaddr: None,
        };
        let mut caps = DeviceCapabilities {
            supports_onvif: true,
            ..Default::default()
        };

        let services_xml = self
            .soap_call(
                device_xaddr,
                "<tds:GetServices><tds:IncludeCapability>true</tds:IncludeCapability></tds:GetServices>",
                creds,
            )
            .await;

        if let Ok(xml) = services_xml {
            if let Ok(services) = extract_elements(&xml, "Service") {
                for svc in services {
                    let ns = find_first_text(&svc.inner_xml, "Namespace")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let xaddr = find_first_text(&svc.inner_xml, "XAddr");
                    if ns.contains("ver10/media") {
                        endpoints.media_xaddr = xaddr;
                    } else if ns.contains("ver20/media") {
                        endpoints.media2_xaddr = xaddr;
                    } else if ns.contains("imaging") {
                        endpoints.imaging_xaddr = xaddr;
                        caps.supports_imaging = true;
                    } else if ns.contains("search") {
                        endpoints.search_xaddr = xaddr;
                        caps.supports_profile_g = true;
                    } else if ns.contains("replay") {
                        endpoints.replay_xaddr = xaddr;
                        caps.supports_profile_g = true;
                        caps.supports_remote_playback = true;
                    } else if ns.contains("ptz") {
                        endpoints.ptz_xaddr = xaddr;
                        caps.supports_ptz = true;
                    } else if ns.contains("events") {
                        endpoints.events_xaddr = xaddr;
                    }
                }
            }
        } else if let Err(err) = services_xml {
            // Propagate auth failure immediately; otherwise fall back to GetCapabilities.
            if matches!(
                err,
                RcError::AuthFailed { .. } | RcError::AuthRequired { .. }
            ) {
                return Err(err);
            }
        }

        if endpoints.media_xaddr.is_none()
            && endpoints.media2_xaddr.is_none()
            && let Ok(cap_xml) = self
                .soap_call(
                    device_xaddr,
                    "<tds:GetCapabilities><tds:Category>All</tds:Category></tds:GetCapabilities>",
                    creds,
                )
                .await
        {
            if let Ok(media_blocks) = extract_elements(&cap_xml, "Media")
                && let Some(m) = media_blocks.first()
            {
                endpoints.media_xaddr = find_first_text(&m.inner_xml, "XAddr");
            }
            if let Ok(img_blocks) = extract_elements(&cap_xml, "Imaging")
                && let Some(i) = img_blocks.first()
            {
                endpoints.imaging_xaddr = find_first_text(&i.inner_xml, "XAddr");
                caps.supports_imaging = endpoints.imaging_xaddr.is_some();
            }
            if let Ok(ptz_blocks) = extract_elements(&cap_xml, "PTZ")
                && let Some(p) = ptz_blocks.first()
            {
                endpoints.ptz_xaddr = find_first_text(&p.inner_xml, "XAddr");
                caps.supports_ptz = endpoints.ptz_xaddr.is_some();
            }
        }

        caps.supports_network_config = true;
        caps.supports_ntp = true;
        caps.supports_reboot = true;
        caps.supports_encoder_config =
            endpoints.media_xaddr.is_some() || endpoints.media2_xaddr.is_some();
        if !caps.supports_remote_playback {
            caps.remote_playback_note = Some(
                "Device did not advertise ONVIF Profile G Search/Replay endpoints".to_string(),
            );
        }

        Ok((endpoints, caps))
    }

    pub async fn get_device_information(
        &self,
        device_xaddr: &str,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<OnvifDeviceInfo> {
        let xml = self
            .soap_call(device_xaddr, "<tds:GetDeviceInformation/>", creds)
            .await?;

        Ok(OnvifDeviceInfo {
            manufacturer: find_first_text(&xml, "Manufacturer").unwrap_or_default(),
            model: find_first_text(&xml, "Model").unwrap_or_default(),
            firmware_version: find_first_text(&xml, "FirmwareVersion").unwrap_or_default(),
            serial_number: find_first_text(&xml, "SerialNumber").unwrap_or_default(),
            hardware_id: find_first_text(&xml, "HardwareId").unwrap_or_default(),
        })
    }

    /// Enumerate physical/logical video input sources on the ONVIF Media service (e.g. 4 on a 4-ch DVR).
    pub async fn get_video_sources(
        &self,
        media_xaddr: &str,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<Vec<String>> {
        let xml = self
            .soap_call(media_xaddr, "<trt:GetVideoSources/>", creds)
            .await?;
        let sources = extract_elements(&xml, "VideoSources")?;
        Ok(sources
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                s.attr("token")
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("VideoSource_{}", i + 1))
            })
            .collect())
    }

    pub async fn get_profiles_and_streams(
        &self,
        media_xaddr: &str,
        transport: StreamTransport,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<Vec<(String, StreamProfile)>> {
        let xml = self
            .soap_call(media_xaddr, "<trt:GetProfiles/>", creds)
            .await?;
        let profiles = extract_elements(&xml, "Profiles")?;
        let mut results = Vec::new();

        for (idx, prof) in profiles.into_iter().enumerate() {
            let token = prof
                .attr("token")
                .map(str::to_string)
                .unwrap_or_else(|| format!("profile_{idx}"));
            let name = find_first_text(&prof.inner_xml, "Name").unwrap_or_else(|| token.clone());

            let source_token = extract_elements(&prof.inner_xml, "VideoSourceConfiguration")
                .ok()
                .and_then(|v| {
                    v.first().and_then(|cfg| {
                        find_first_text(&cfg.inner_xml, "SourceToken")
                            .or_else(|| cfg.attr("token").map(str::to_string))
                    })
                })
                .unwrap_or_default();

            let enc_block = extract_elements(&prof.inner_xml, "VideoEncoderConfiguration")
                .ok()
                .and_then(|mut v| {
                    if v.is_empty() {
                        None
                    } else {
                        Some(v.remove(0))
                    }
                });

            let (codec, width, height, fps, bitrate_kbps) = if let Some(enc) = enc_block {
                let encoding = find_first_text(&enc.inner_xml, "Encoding").unwrap_or_default();
                let w = find_first_text(&enc.inner_xml, "Width")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let h = find_first_text(&enc.inner_xml, "Height")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let fps = find_first_text(&enc.inner_xml, "FrameRateLimit")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(25.0);
                let br = find_first_text(&enc.inner_xml, "BitrateLimit")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                (VideoCodec::from_encoding_str(&encoding), w, h, fps, br)
            } else {
                (VideoCodec::H264, 0, 0, 25.0, 0)
            };

            let audio_enabled = extract_elements(&prof.inner_xml, "AudioEncoderConfiguration")
                .map(|a| !a.is_empty())
                .unwrap_or(false);

            let rtsp_uri = self
                .get_stream_uri(media_xaddr, &token, transport, creds)
                .await
                .unwrap_or_default();

            if rtsp_uri.is_empty() {
                continue;
            }

            let channel_key = infer_channel_key(&source_token, &token, &name, &rtsp_uri);
            let kind = infer_stream_kind(&token, &name, &rtsp_uri, idx);

            results.push((
                channel_key,
                StreamProfile {
                    id: Uuid::new_v4(),
                    token,
                    name,
                    kind,
                    rtsp_uri,
                    codec,
                    width,
                    height,
                    fps,
                    bitrate_kbps,
                    audio_enabled,
                },
            ));
        }

        // If GetProfiles collapsed to <=1 channel but GetVideoSources reports multiple physical/DVR inputs,
        // expand channels using the discovered RTSP URI pattern.
        let distinct_channels: std::collections::HashSet<&str> =
            results.iter().map(|(k, _)| k.as_str()).collect();
        if distinct_channels.len() == 1
            && let Ok(video_sources) = self.get_video_sources(media_xaddr, creds).await
            && video_sources.len() > 1
        {
            let template_profiles: Vec<StreamProfile> =
                results.iter().map(|(_, p)| p.clone()).collect();
            let mut expanded = Vec::new();
            for (src_idx, src_tok) in video_sources.into_iter().enumerate() {
                let ch_num = (src_idx + 1) as u32;
                for base_prof in &template_profiles {
                    let mut prof = base_prof.clone();
                    prof.id = Uuid::new_v4();
                    if ch_num > 1 {
                        prof.rtsp_uri = rewrite_rtsp_channel(&base_prof.rtsp_uri, ch_num);
                    }
                    expanded.push((src_tok.clone(), prof));
                }
            }
            return Ok(expanded);
        }

        Ok(results)
    }

    /// ONVIF Media2 (`tr2:GetProfiles` + `tr2:GetStreamUri`) fallback used by newer NVRs/DVRs.
    pub async fn get_media2_profiles_and_streams(
        &self,
        media2_xaddr: &str,
        transport: StreamTransport,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<Vec<(String, StreamProfile)>> {
        let xml = self
            .soap_call(
                media2_xaddr,
                "<tr2:GetProfiles><tr2:Type>All</tr2:Type></tr2:GetProfiles>",
                creds,
            )
            .await?;
        let profiles = extract_elements(&xml, "Profiles")?;
        let mut results = Vec::new();
        let proto = match transport {
            StreamTransport::Udp => "UDP",
            StreamTransport::Tcp | StreamTransport::Auto => "RtspOverHttp",
        };
        let _ = proto;

        for (idx, prof) in profiles.into_iter().enumerate() {
            let token = prof
                .attr("token")
                .map(str::to_string)
                .unwrap_or_else(|| format!("profile2_{idx}"));
            let name = find_first_text(&prof.inner_xml, "Name").unwrap_or_else(|| token.clone());
            let source_token = extract_elements(&prof.inner_xml, "VideoSource")
                .ok()
                .and_then(|v| v.first().and_then(|c| c.attr("token").map(str::to_string)))
                .unwrap_or_default();

            let body = format!(
                r#"<tr2:GetStreamUri><tr2:Protocol>RTSP</tr2:Protocol><tr2:ProfileToken>{}</tr2:ProfileToken></tr2:GetStreamUri>"#,
                xml_escape(&token)
            );
            let rtsp_uri = self
                .soap_call(media2_xaddr, &body, creds)
                .await
                .ok()
                .and_then(|x| find_first_text(&x, "Uri"))
                .unwrap_or_default();
            if rtsp_uri.is_empty() {
                continue;
            }

            let channel_key = infer_channel_key(&source_token, &token, &name, &rtsp_uri);
            let kind = infer_stream_kind(&token, &name, &rtsp_uri, idx);
            results.push((
                channel_key,
                StreamProfile {
                    id: Uuid::new_v4(),
                    token,
                    name,
                    kind,
                    rtsp_uri,
                    codec: VideoCodec::H264,
                    width: 0,
                    height: 0,
                    fps: 25.0,
                    bitrate_kbps: 0,
                    audio_enabled: false,
                },
            ));
        }
        Ok(results)
    }

    pub async fn get_stream_uri(
        &self,
        media_xaddr: &str,
        profile_token: &str,
        transport: StreamTransport,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<String> {
        let proto = match transport {
            StreamTransport::Udp => "UDP",
            StreamTransport::Tcp | StreamTransport::Auto => "RTSP",
        };
        let token_esc = xml_escape(profile_token);
        let body = format!(
            r#"<trt:GetStreamUri><trt:StreamSetup><tt:Stream>RTP-Unicast</tt:Stream><tt:Transport><tt:Protocol>{proto}</tt:Protocol></tt:Transport></trt:StreamSetup><trt:ProfileToken>{token_esc}</trt:ProfileToken></trt:GetStreamUri>"#
        );
        let xml = self.soap_call(media_xaddr, &body, creds).await?;
        find_first_text(&xml, "Uri")
            .ok_or_else(|| RcError::Protocol("missing Uri in ONVIF GetStreamUri response".into()))
    }

    pub async fn fetch_remote_config(
        &self,
        endpoints: &OnvifServiceEndpoints,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<RemoteDeviceConfig> {
        let info = self
            .get_device_information(&endpoints.device_xaddr, creds)
            .await?;
        let mut cfg = RemoteDeviceConfig {
            device_name: format!("{} {}", info.manufacturer, info.model)
                .trim()
                .to_string(),
            manufacturer: info.manufacturer,
            model: info.model,
            firmware: info.firmware_version,
            serial: info.serial_number,
            ..Default::default()
        };

        if let Ok(net_xml) = self
            .soap_call(
                &endpoints.device_xaddr,
                "<tds:GetNetworkInterfaces/>",
                creds,
            )
            .await
        {
            cfg.dhcp_enabled = find_first_text(&net_xml, "DHCP").map(|s| s == "true");
            cfg.ip_address = find_first_text(&net_xml, "Address");
            cfg.prefix_length =
                find_first_text(&net_xml, "PrefixLength").and_then(|s| s.parse::<u8>().ok());
        }

        if let Ok(gw_xml) = self
            .soap_call(
                &endpoints.device_xaddr,
                "<tds:GetNetworkDefaultGateway/>",
                creds,
            )
            .await
        {
            cfg.gateway = find_first_text(&gw_xml, "IPv4Address");
        }

        if let Ok(dns_xml) = self
            .soap_call(&endpoints.device_xaddr, "<tds:GetDNS/>", creds)
            .await
        {
            let dns_list = find_all_texts(&dns_xml, "IPv4Address");
            cfg.dns_primary = dns_list.first().cloned();
            cfg.dns_secondary = dns_list.get(1).cloned();
        }

        if let Ok(ntp_xml) = self
            .soap_call(&endpoints.device_xaddr, "<tds:GetNTP/>", creds)
            .await
        {
            cfg.ntp_enabled = find_first_text(&ntp_xml, "FromDHCP").map(|s| s == "true");
            cfg.ntp_server = find_first_text(&ntp_xml, "DNSname")
                .or_else(|| find_first_text(&ntp_xml, "IPv4Address"));
        }

        if let Some(img_xaddr) = &endpoints.imaging_xaddr
            && let Ok(img_xml) = self
                .soap_call(
                    img_xaddr,
                    "<timg:GetImagingSettings><timg:VideoSourceToken>VideoSource_1</timg:VideoSourceToken></timg:GetImagingSettings>",
                    creds,
                )
                .await
            {
                cfg.brightness = find_first_text(&img_xml, "Brightness").and_then(|s| s.parse().ok());
                cfg.contrast = find_first_text(&img_xml, "Contrast").and_then(|s| s.parse().ok());
                cfg.saturation =
                    find_first_text(&img_xml, "ColorSaturation").and_then(|s| s.parse().ok());
            }

        Ok(cfg)
    }

    pub async fn set_imaging_settings(
        &self,
        imaging_xaddr: &str,
        video_source_token: &str,
        brightness: f32,
        contrast: f32,
        saturation: f32,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<()> {
        let token = xml_escape(video_source_token);
        let body = format!(
            r#"<timg:SetImagingSettings><timg:VideoSourceToken>{token}</timg:VideoSourceToken><timg:ImagingSettings><tt:Brightness>{brightness:.1}</tt:Brightness><tt:Contrast>{contrast:.1}</tt:Contrast><tt:ColorSaturation>{saturation:.1}</tt:ColorSaturation></timg:ImagingSettings></timg:SetImagingSettings>"#
        );
        self.soap_call(imaging_xaddr, &body, creds).await?;
        Ok(())
    }

    pub async fn set_ntp(
        &self,
        device_xaddr: &str,
        ntp_server: &str,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<()> {
        let server_esc = xml_escape(ntp_server);
        let body = format!(
            r#"<tds:SetNTP><tds:FromDHCP>false</tds:FromDHCP><tds:NTPManual><tt:Type>DNS</tt:Type><tt:DNSname>{server_esc}</tt:DNSname></tds:NTPManual></tds:SetNTP>"#
        );
        self.soap_call(device_xaddr, &body, creds).await?;
        Ok(())
    }

    pub async fn system_reboot(
        &self,
        device_xaddr: &str,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<String> {
        let xml = self
            .soap_call(device_xaddr, "<tds:SystemReboot/>", creds)
            .await?;
        Ok(find_first_text(&xml, "Message").unwrap_or_else(|| "Reboot initiated".into()))
    }

    /// Search remote recordings via ONVIF Profile G (`FindRecordings` + `GetRecordingSearchResults` + `GetReplayUri`).
    #[allow(clippy::too_many_arguments)]
    pub async fn search_profile_g_recordings(
        &self,
        search_xaddr: &str,
        replay_xaddr: &str,
        device_id: Uuid,
        channel_id: Uuid,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<Vec<RecordingSegment>> {
        let start_s = start.format("%Y-%m-%dT%H:%M:%SZ");
        let end_s = end.format("%Y-%m-%dT%H:%M:%SZ");
        let find_body = r#"<tse:FindRecordings><tse:Scope><tt:IncludedSources><tt:Type>http://www.onvif.org/ver10/schema/Receiver</tt:Type></tt:IncludedSources></tse:Scope><tse:MaxMatches>128</tse:MaxMatches><tse:KeepAliveTime>PT30S</tse:KeepAliveTime></tse:FindRecordings>"#.to_string();
        let find_xml = self.soap_call(search_xaddr, &find_body, creds).await?;
        let search_token = find_first_text(&find_xml, "SearchToken")
            .ok_or_else(|| RcError::Protocol("missing SearchToken in FindRecordings".into()))?;

        let results_body = format!(
            r#"<tse:GetRecordingSearchResults><tse:SearchToken>{}</tse:SearchToken><tse:MinResults>1</tse:MinResults><tse:MaxResults>128</tse:MaxResults><tse:WaitTime>PT3S</tse:WaitTime></tse:GetRecordingSearchResults>"#,
            xml_escape(&search_token)
        );
        let results_xml = self.soap_call(search_xaddr, &results_body, creds).await?;
        let recordings = extract_elements(&results_xml, "RecordingInformation")?;

        let mut segments = Vec::new();
        for rec in recordings {
            let rec_token = find_first_text(&rec.inner_xml, "RecordingToken").unwrap_or_default();
            if rec_token.is_empty() {
                continue;
            }
            let earliest = find_first_text(&rec.inner_xml, "EarliestRecording")
                .and_then(|s| parse_onvif_datetime(&s))
                .unwrap_or(start);
            let latest = find_first_text(&rec.inner_xml, "LatestRecording")
                .and_then(|s| parse_onvif_datetime(&s))
                .unwrap_or(end);

            let replay_body = format!(
                r#"<trp:GetReplayUri><trp:StreamSetup><tt:Stream>RTP-Unicast</tt:Stream><tt:Transport><tt:Protocol>RTSP</tt:Protocol></tt:Transport></trp:StreamSetup><trp:RecordingToken>{}</trp:RecordingToken></trp:GetReplayUri>"#,
                xml_escape(&rec_token)
            );
            let remote_uri = self
                .soap_call(replay_xaddr, &replay_body, creds)
                .await
                .ok()
                .and_then(|x| find_first_text(&x, "Uri"));

            if remote_uri.is_some() && latest >= start && earliest <= end {
                segments.push(RecordingSegment {
                    id: Uuid::new_v4(),
                    device_id,
                    channel_id,
                    source: RecordingSource::RemoteOnvifProfileG,
                    start_time: earliest.max(start),
                    end_time: latest.min(end),
                    file_path: None,
                    remote_uri,
                    codec: format!("ONVIF-G ({start_s}..{end_s})"),
                    size_bytes: 0,
                    has_motion: false,
                });
            }
        }
        Ok(segments)
    }
}

fn parse_onvif_datetime(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S")
                .ok()
                .map(|ndt| ndt.and_utc())
        })
}

/// Determine a stable channel grouping key from RTSP URI channel numbers, ONVIF SourceToken, or profile token.
fn infer_channel_key(
    source_token: &str,
    profile_token: &str,
    profile_name: &str,
    uri: &str,
) -> String {
    if let Some(ch) = extract_channel_num_from_uri(uri) {
        return format!("ch_{ch:03}");
    }
    if !source_token.is_empty() && source_token != "VideoSource_1" && source_token != "000" {
        return source_token.to_string();
    }
    if let Some(ch) = extract_channel_num_from_text(profile_token)
        .or_else(|| extract_channel_num_from_text(profile_name))
    {
        return format!("ch_{ch:03}");
    }
    if !source_token.is_empty() {
        return source_token.to_string();
    }
    "ch_001".to_string()
}

fn infer_stream_kind(token: &str, name: &str, uri: &str, fallback_idx: usize) -> StreamKind {
    let combined = format!("{token} {name} {uri}").to_ascii_lowercase();
    if combined.contains("sub")
        || combined.contains("subtype=1")
        || combined.contains("extra")
        || combined.contains("minor")
    {
        StreamKind::Sub
    } else if combined.contains("third") || combined.contains("subtype=2") {
        StreamKind::Third
    } else if combined.contains("main")
        || combined.contains("subtype=0")
        || combined.contains("major")
    {
        StreamKind::Main
    } else if let Some(pos) = combined.find("/streaming/channels/") {
        let rest = &combined[pos + "/streaming/channels/".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(code) = digits.parse::<u32>() {
            return match code % 100 {
                2 => StreamKind::Sub,
                3..=99 => StreamKind::Third,
                _ => StreamKind::Main,
            };
        }
        StreamKind::Main
    } else if fallback_idx == 1 {
        StreamKind::Sub
    } else {
        StreamKind::Main
    }
}

fn extract_channel_num_from_uri(uri: &str) -> Option<u32> {
    let lower = uri.to_ascii_lowercase();
    // Hikvision/HiLook: /Streaming/Channels/101, 201, 301
    if let Some(pos) = lower.find("/streaming/channels/") {
        let rest = &lower[pos + "/streaming/channels/".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(code) = digits.parse::<u32>()
            && code >= 100
        {
            return Some(code / 100);
        }
    }
    // Dahua / CP Plus / generic: channel=2
    for key in ["channel=", "camera=", "chn="] {
        if let Some(pos) = lower.find(key) {
            let rest = &lower[pos + key.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(ch) = digits.parse::<u32>()
                && ch > 0
            {
                return Some(ch);
            }
        }
    }
    // Uniview: /unicast/c2/s0/live
    if let Some(pos) = lower.find("/unicast/c") {
        let rest = &lower[pos + "/unicast/c".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(ch) = digits.parse::<u32>()
            && ch > 0
        {
            return Some(ch);
        }
    }
    // Reolink: h264Preview_02_main
    if let Some(pos) = lower.find("preview_") {
        let rest = &lower[pos + "preview_".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(ch) = digits.parse::<u32>()
            && ch > 0
        {
            return Some(ch);
        }
    }
    // Generic /ch1, /ch02, /channel3
    for prefix in ["/ch", "/channel"] {
        if let Some(pos) = lower.find(prefix) {
            let rest = &lower[pos + prefix.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(ch) = digits.parse::<u32>()
                && ch > 0
            {
                return Some(ch);
            }
        }
    }
    None
}

fn extract_channel_num_from_text(text: &str) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    for prefix in ["channel", "ch", "cam", "video"] {
        if let Some(pos) = lower.find(prefix) {
            let rest = lower[pos + prefix.len()..].trim_start_matches(['_', '-', ' ']);
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u32>()
                && (1..=128).contains(&n)
            {
                return Some(n);
            }
        }
    }
    None
}

fn rewrite_rtsp_channel(uri: &str, ch_num: u32) -> String {
    let lower = uri.to_ascii_lowercase();
    if let Some(pos) = lower.find("channel=") {
        let after = &uri[pos + "channel=".len()..];
        let len: usize = after
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .map(|c| c.len_utf8())
            .sum();
        if len > 0 {
            return format!(
                "{}{ch_num}{}",
                &uri[..pos + "channel=".len()],
                &after[len..]
            );
        }
    }
    if let Some(pos) = lower.find("/streaming/channels/") {
        let after = &uri[pos + "/streaming/channels/".len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(code) = digits.parse::<u32>() {
            let sub = (code % 100).max(1);
            let new_code = ch_num * 100 + sub;
            return format!(
                "{}{new_code}{}",
                &uri[..pos + "/streaming/channels/".len()],
                &after[digits.len()..]
            );
        }
    }
    uri.to_string()
}
