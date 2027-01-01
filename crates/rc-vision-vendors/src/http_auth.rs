use rc_vision_core::{DeviceCredentials, RcError, RcResult};
pub use rc_vision_core::{build_digest_header, md5_hex, sha256_hex};
use reqwest::{Client, Method, Response};

/// Send an HTTP request with automatic Basic / RFC 2617 / RFC 7616 Digest challenge handling.
pub async fn send_authenticated(
    client: &Client,
    method: Method,
    url: &str,
    body: Option<String>,
    content_type: Option<&str>,
    creds: Option<&DeviceCredentials>,
) -> RcResult<Response> {
    let mut req = client.request(method.clone(), url);
    if let Some(ct) = content_type {
        req = req.header("Content-Type", ct);
    }
    if let Some(ref b) = body {
        req = req.body(b.clone());
    }

    let first = req
        .send()
        .await
        .map_err(|e| RcError::Network(format!("HTTP request to {url} failed: {e}")))?;

    if first.status().as_u16() != 401 {
        return Ok(first);
    }

    let Some(creds) = creds else {
        return Err(RcError::AuthRequired {
            target: url.to_string(),
        });
    };

    let final_url = first.url().clone();
    // Prefer Digest when multiple WWW-Authenticate headers are present (common on DVRs/NVRs).
    let digest_challenge = first
        .headers()
        .get_all("www-authenticate")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.trim_start().to_ascii_lowercase().starts_with("digest "))
        .map(str::to_string);

    let uri_path = match final_url.query() {
        Some(q) => format!("{}?{q}", final_url.path()),
        None => final_url.path().to_string(),
    };

    let mut retry = client.request(method.clone(), final_url);
    if let Some(ct) = content_type {
        retry = retry.header("Content-Type", ct);
    }
    if let Some(b) = body {
        retry = retry.body(b);
    }

    if let Some(challenge) = digest_challenge {
        let auth_header = build_digest_header(
            method.as_str(),
            &uri_path,
            &creds.username,
            creds.password.expose(),
            &challenge,
        )?;
        retry = retry.header("Authorization", auth_header);
    } else {
        retry = retry.basic_auth(&creds.username, Some(creds.password.expose()));
    }

    let second = retry.send().await.map_err(|e| {
        RcError::Network(format!("authenticated HTTP request to {url} failed: {e}"))
    })?;

    if second.status().as_u16() == 401 || second.status().as_u16() == 403 {
        return Err(RcError::AuthFailed {
            target: url.to_string(),
            reason: format!("HTTP {}", second.status()),
        });
    }

    Ok(second)
}
