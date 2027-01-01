pub mod client;
pub mod ws_security;
pub mod xml;

pub use client::{OnvifClient, OnvifDeviceInfo, OnvifServiceEndpoints};
pub use ws_security::{build_ws_security_header, wrap_soap_envelope, xml_escape};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml::{check_soap_fault, extract_elements, find_first_text};
    use rc_vision_core::DeviceCredentials;

    #[test]
    fn ws_security_header_escapes_username_and_redacts_password() {
        let creds = DeviceCredentials::new("ops&<admin>", "MySecretPass!");
        let header = build_ws_security_header(&creds);
        assert!(header.contains("ops&amp;&lt;admin&gt;"));
        assert!(!header.contains("MySecretPass!"));
        assert!(header.contains("PasswordDigest"));
    }

    #[test]
    fn xml_parser_handles_malformed_and_namespaced_responses() {
        let xml = r#"
        <s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope">
          <s:Body>
            <trt:GetProfilesResponse>
              <trt:Profiles token="main_01">
                <tt:Name>MainStream</tt:Name>
                <tt:VideoEncoderConfiguration>
                  <tt:Encoding>H265</tt:Encoding>
                  <tt:Resolution><tt:Width>3840</tt:Width><tt:Height>2160</tt:Height></tt:Resolution>
                </tt:VideoEncoderConfiguration>
              </trt:Profiles>
            </trt:GetProfilesResponse>
          </s:Body>
        </s:Envelope>"#;

        let profiles = extract_elements(xml, "Profiles").expect("extract");
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].attr("token"), Some("main_01"));
        assert_eq!(
            find_first_text(&profiles[0].inner_xml, "Encoding").as_deref(),
            Some("H265")
        );
        assert_eq!(
            find_first_text(&profiles[0].inner_xml, "Width").as_deref(),
            Some("3840")
        );

        let fault = r#"<s:Fault><s:Code><s:Subcode><s:Value>ter:NotAuthorized</s:Value></s:Subcode></s:Code><s:Reason><s:Text>Unauthorized</s:Text></s:Reason></s:Fault>"#;
        let err = check_soap_fault(fault, "192.168.1.10").expect_err("auth error");
        assert!(matches!(err, rc_vision_core::RcError::AuthFailed { .. }));

        let broken = "<s:Envelope><unclosed>";
        assert!(extract_elements(broken, "Profiles").is_ok());
    }
}
