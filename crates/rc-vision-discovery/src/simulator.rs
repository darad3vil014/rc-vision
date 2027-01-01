use base64::Engine;
use quick_xml::{Reader, XmlVersion, events::Event};
use sha1::{Digest, Sha1};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// Simulated ONVIF + ISAPI camera endpoint for deterministic automated testing.
pub struct SimulatedOnvifCamera {
    pub addr: SocketAddr,
    pub rtsp_port: u16,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl SimulatedOnvifCamera {
    pub async fn start(
        expected_user: impl Into<String>,
        expected_pass: impl Into<String>,
        rtsp_port: u16,
    ) -> std::io::Result<Self> {
        Self::start_with_mode(expected_user, expected_pass, rtsp_port, false).await
    }

    pub async fn start_with_http_digest(
        expected_user: impl Into<String>,
        expected_pass: impl Into<String>,
        rtsp_port: u16,
    ) -> std::io::Result<Self> {
        Self::start_with_mode(expected_user, expected_pass, rtsp_port, true).await
    }

    async fn start_with_mode(
        expected_user: impl Into<String>,
        expected_pass: impl Into<String>,
        rtsp_port: u16,
        require_http_digest: bool,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let user = expected_user.into();
        let pass = expected_pass.into();
        let (tx, mut rx) = oneshot::channel();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    accept_res = listener.accept() => {
                        let Ok((mut stream, _)) = accept_res else { break; };
                        let u = user.clone();
                        let p = pass.clone();
                        tokio::spawn(async move {
                            let mut buf = vec![0u8; 32 * 1024];
                            let Ok(n) = stream.read(&mut buf).await else { return; };
                            if n == 0 { return; }
                            let req = String::from_utf8_lossy(&buf[..n]);
                            let (status, extra_hdr, content_type, body) =
                                handle_simulated_request(&req, addr, rtsp_port, &u, &p, require_http_digest);
                            let resp = format!(
                                "HTTP/1.1 {status}\r\n{extra_hdr}Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes()).await;
                        });
                    }
                }
            }
        });

        Ok(Self {
            addr,
            rtsp_port,
            shutdown_tx: Some(tx),
        })
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn xaddr(&self) -> String {
        format!("http://{}/onvif/device_service", self.addr)
    }
}

impl Drop for SimulatedOnvifCamera {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

fn handle_simulated_request(
    req: &str,
    addr: SocketAddr,
    rtsp_port: u16,
    expected_user: &str,
    expected_pass: &str,
    require_http_digest: bool,
) -> (&'static str, &'static str, &'static str, String) {
    let first_line = req.lines().next().unwrap_or_default();
    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
    let body = req.split("\r\n\r\n").nth(1).unwrap_or_default();

    if path.starts_with("/ISAPI/System/deviceInfo") {
        if !check_basic_auth(req, expected_user, expected_pass) {
            return (
                "401 Unauthorized",
                "",
                "text/plain",
                "Unauthorized".to_string(),
            );
        }
        return (
            "200 OK",
            "",
            "application/xml",
            r#"<DeviceInfo><deviceName>SimCam</deviceName><model>DS-2CD2143-SIM</model><serialNumber>SIM998877</serialNumber><firmwareVersion>V5.7.9</firmwareVersion><deviceType>IPCamera</deviceType></DeviceInfo>"#.to_string(),
        );
    }

    if path.starts_with("/ISAPI/ContentMgmt/Storage/hdd") {
        return (
            "200 OK",
            "",
            "application/xml",
            r#"<hddList><hdd><id>1</id><hddName>HDD1</hddName><status>ok</status><capacity>2048000</capacity><freeSpace>512000</freeSpace></hdd></hddList>"#.to_string(),
        );
    }

    if require_http_digest && !check_http_digest_auth(req, path, expected_user, expected_pass) {
        return (
            "401 Unauthorized",
            "WWW-Authenticate: Digest realm=\"DVR\", nonce=\"simnonce1234\", qop=\"auth\"\r\n",
            "text/plain",
            "HTTP 401 Unauthorized".to_string(),
        );
    }

    // ONVIF SOAP actions:
    if !verify_ws_security(body, expected_user, expected_pass) {
        let fault = r#"<?xml version="1.0" encoding="UTF-8"?><s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"><s:Body><s:Fault><s:Code><s:Value>s:Sender</s:Value><s:Subcode><s:Value>ter:NotAuthorized</s:Value></s:Subcode></s:Code><s:Reason><s:Text xml:lang="en">Sender not Authorized</s:Text></s:Reason></s:Fault></s:Body></s:Envelope>"#;
        return (
            "401 Unauthorized",
            "",
            "application/soap+xml; charset=utf-8",
            fault.to_string(),
        );
    }

    let base = format!("http://{addr}");
    let response_xml = if body.contains("GetServices") {
        format!(
            r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:tds="http://www.onvif.org/ver10/device/wsdl"><s:Body><tds:GetServicesResponse><tds:Service><tds:Namespace>http://www.onvif.org/ver10/media/wsdl</tds:Namespace><tds:XAddr>{base}/onvif/media_service</tds:XAddr></tds:Service><tds:Service><tds:Namespace>http://www.onvif.org/ver20/imaging/wsdl</tds:Namespace><tds:XAddr>{base}/onvif/imaging_service</tds:XAddr></tds:Service><tds:Service><tds:Namespace>http://www.onvif.org/ver10/search/wsdl</tds:Namespace><tds:XAddr>{base}/onvif/search_service</tds:XAddr></tds:Service><tds:Service><tds:Namespace>http://www.onvif.org/ver10/replay/wsdl</tds:Namespace><tds:XAddr>{base}/onvif/replay_service</tds:XAddr></tds:Service></tds:GetServicesResponse></s:Body></s:Envelope>"#
        )
    } else if body.contains("GetDeviceInformation") {
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:tds="http://www.onvif.org/ver10/device/wsdl"><s:Body><tds:GetDeviceInformationResponse><tds:Manufacturer>Hikvision</tds:Manufacturer><tds:Model>DS-2CD2143-SIM</tds:Model><tds:FirmwareVersion>V5.7.9</tds:FirmwareVersion><tds:SerialNumber>SIM998877</tds:SerialNumber><tds:HardwareId>HW-SIM-01</tds:HardwareId></tds:GetDeviceInformationResponse></s:Body></s:Envelope>"#.to_string()
    } else if body.contains("GetProfiles") {
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:trt="http://www.onvif.org/ver10/media/wsdl" xmlns:tt="http://www.onvif.org/ver10/schema"><s:Body><trt:GetProfilesResponse><trt:Profiles token="MainProfile"><tt:Name>MainStream</tt:Name><tt:VideoSourceConfiguration><tt:SourceToken>VideoSource_1</tt:SourceToken></tt:VideoSourceConfiguration><tt:VideoEncoderConfiguration><tt:Encoding>H264</tt:Encoding><tt:Resolution><tt:Width>1920</tt:Width><tt:Height>1080</tt:Height></tt:Resolution><tt:RateControl><tt:FrameRateLimit>30</tt:FrameRateLimit><tt:BitrateLimit>4096</tt:BitrateLimit></tt:RateControl></tt:VideoEncoderConfiguration></trt:Profiles><trt:Profiles token="SubProfile"><tt:Name>SubStream</tt:Name><tt:VideoSourceConfiguration><tt:SourceToken>VideoSource_1</tt:SourceToken></tt:VideoSourceConfiguration><tt:VideoEncoderConfiguration><tt:Encoding>H264</tt:Encoding><tt:Resolution><tt:Width>640</tt:Width><tt:Height>480</tt:Height></tt:Resolution><tt:RateControl><tt:FrameRateLimit>15</tt:FrameRateLimit><tt:BitrateLimit>512</tt:BitrateLimit></tt:RateControl></tt:VideoEncoderConfiguration></trt:Profiles></trt:GetProfilesResponse></s:Body></s:Envelope>"#.to_string()
    } else if body.contains("GetStreamUri") {
        let token = if body.contains("SubProfile") {
            "sub"
        } else {
            "main"
        };
        format!(
            r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:trt="http://www.onvif.org/ver10/media/wsdl" xmlns:tt="http://www.onvif.org/ver10/schema"><s:Body><trt:GetStreamUriResponse><trt:MediaUri><tt:Uri>rtsp://127.0.0.1:{rtsp_port}/{token}</tt:Uri></trt:MediaUri></trt:GetStreamUriResponse></s:Body></s:Envelope>"#
        )
    } else if body.contains("FindRecordings") {
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:tse="http://www.onvif.org/ver10/search/wsdl"><s:Body><tse:FindRecordingsResponse><tse:SearchToken>search_tok_1</tse:SearchToken></tse:FindRecordingsResponse></s:Body></s:Envelope>"#.to_string()
    } else if body.contains("GetRecordingSearchResults") {
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:tse="http://www.onvif.org/ver10/search/wsdl" xmlns:tt="http://www.onvif.org/ver10/schema"><s:Body><tse:GetRecordingSearchResultsResponse><tse:ResultList><tt:RecordingInformation><tt:RecordingToken>rec_001</tt:RecordingToken><tt:EarliestRecording>2026-12-29T10:00:00Z</tt:EarliestRecording><tt:LatestRecording>2026-12-29T10:15:00Z</tt:LatestRecording></tt:RecordingInformation></tse:ResultList></tse:GetRecordingSearchResultsResponse></s:Body></s:Envelope>"#.to_string()
    } else if body.contains("GetReplayUri") {
        format!(
            r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:trp="http://www.onvif.org/ver10/replay/wsdl"><s:Body><trp:GetReplayUriResponse><trp:Uri>rtsp://127.0.0.1:{rtsp_port}/replay/rec_001</trp:Uri></trp:GetReplayUriResponse></s:Body></s:Envelope>"#
        )
    } else {
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"><s:Body/></s:Envelope>"#
            .to_string()
    };

    (
        "200 OK",
        "",
        "application/soap+xml; charset=utf-8",
        response_xml,
    )
}

fn check_http_digest_auth(req: &str, path: &str, user: &str, pass: &str) -> bool {
    for line in req.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("authorization")
            && v.trim_start().to_ascii_lowercase().starts_with("digest ")
        {
            let auth = v.trim();
            if !auth.contains(&format!(r#"username="{user}""#)) {
                return false;
            }
            let ha1 = rc_vision_core::md5_hex(format!("{user}:DVR:{pass}").as_bytes());
            let ha2 = rc_vision_core::md5_hex(format!("POST:{path}").as_bytes());
            if let Some(nc) = extract_hdr_field(auth, "nc")
                && let Some(cnonce) = extract_hdr_field(auth, "cnonce")
                && let Some(resp) = extract_hdr_field(auth, "response")
            {
                let expected = rc_vision_core::md5_hex(
                    format!("{ha1}:simnonce1234:{nc}:{cnonce}:auth:{ha2}").as_bytes(),
                );
                return expected == resp;
            }
        }
    }
    false
}

fn extract_hdr_field<'a>(hdr: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let pos = hdr.find(&needle)?;
    let rest = &hdr[pos + needle.len()..];
    if let Some(quoted) = rest.strip_prefix('"') {
        quoted.split('"').next()
    } else {
        rest.split(',').next().map(str::trim)
    }
}

fn check_basic_auth(req: &str, user: &str, pass: &str) -> bool {
    for line in req.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("authorization")
            && let Some(b64) = v.trim().strip_prefix("Basic ")
            && let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
        {
            let pair = String::from_utf8_lossy(&decoded);
            return pair == format!("{user}:{pass}");
        }
    }
    false
}

fn verify_ws_security(xml: &str, user: &str, pass: &str) -> bool {
    let Some(u) = extract_xml_value(xml, "Username") else {
        return false;
    };
    if u != user {
        return false;
    }
    let Some(digest_b64) = extract_xml_value(xml, "Password") else {
        return false;
    };
    let Some(nonce_b64) = extract_xml_value(xml, "Nonce") else {
        return false;
    };
    let Some(created) = extract_xml_value(xml, "Created") else {
        return false;
    };
    let Ok(nonce) = base64::engine::general_purpose::STANDARD.decode(nonce_b64) else {
        return false;
    };
    let mut hasher = Sha1::new();
    hasher.update(nonce);
    hasher.update(created.as_bytes());
    hasher.update(pass.as_bytes());
    let expected = base64::engine::general_purpose::STANDARD.encode(hasher.finalize());
    expected == digest_b64
}

fn extract_xml_value(xml: &str, tag: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut inside = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let raw = e.name();
                if raw.as_ref().rsplit(':').next().unwrap_or(raw.as_ref()) == tag {
                    inside = true;
                }
            }
            Ok(Event::End(_)) if inside => inside = false,
            Ok(Event::Text(t)) if inside => {
                return Some(t.xml_content(XmlVersion::Implicit1_0).into_owned());
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    None
}
