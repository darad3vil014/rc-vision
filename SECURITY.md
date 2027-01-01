# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.1.x` / `main` | Yes |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** ("Report a vulnerability" under the repository's **Security** tab) or contact the repository maintainers directly. Include steps to reproduce, affected crate/module, and potential impact.

## Security Design Principles

- **Local-first operation:** RCVision contains no telemetry, analytics, or cloud control plane.
- **Credential storage:** On Linux, device credentials are stored via the OS Secret Service (`secret-service` over D-Bus) with an AES-256-GCM encrypted fallback vault (`credentials.enc`) protected by a restrictive user-only key file. On Windows and macOS, the encrypted fallback vault is used cleanly with zero plaintext storage.
- **Redaction:** Credentials and RTSP userinfo segments are redacted from UI fields, diagnostics, and `tracing` logs.
- **Authentication:** Supports HTTP Digest (MD5 and SHA-256 per RFC 7616) and ONVIF WS-Security UsernameToken without attempting password brute-forcing or bypassing device authentication.
- **TLS verification:** HTTPS connections validate certificates by default; untrusted local self-signed camera certificates require explicit per-device opt-in by the user.
