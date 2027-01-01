use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use rc_vision_core::{RcError, RcResult};

/// Strip namespace prefix from an XML qualified name string (e.g. `tds:Manufacturer` -> `Manufacturer`).
pub fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Find the first text value matching any tag local name in the XML payload.
pub fn find_first_text(xml: &str, tag_local: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut in_target = false;
    let mut depth = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if !in_target && local_name(e.name().as_ref()) == tag_local {
                    in_target = true;
                    depth = 1;
                } else if in_target {
                    depth += 1;
                }
            }
            Ok(Event::End(_)) if in_target => {
                depth -= 1;
                if depth == 0 {
                    in_target = false;
                }
            }
            Ok(Event::Text(t)) if in_target => {
                let text = t.xml_content(XmlVersion::Implicit1_0).trim().to_string();
                if !text.is_empty() {
                    return Some(text);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    None
}

/// Collect all text values for a given tag local name.
pub fn find_all_texts(xml: &str, tag_local: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    let mut in_target = false;
    let mut depth = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if !in_target && local_name(e.name().as_ref()) == tag_local {
                    in_target = true;
                    depth = 1;
                } else if in_target {
                    depth += 1;
                }
            }
            Ok(Event::End(_)) if in_target => {
                depth -= 1;
                if depth == 0 {
                    in_target = false;
                }
            }
            Ok(Event::Text(t)) if in_target => {
                let s = t.xml_content(XmlVersion::Implicit1_0).trim().to_string();
                if !s.is_empty() {
                    out.push(s);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Parsed raw XML subtree for repeated elements like `<trt:Profiles token="...">...</trt:Profiles>`.
#[derive(Debug, Clone)]
pub struct XmlElementSlice {
    pub attrs: Vec<(String, String)>,
    pub inner_xml: String,
}

impl XmlElementSlice {
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// Extract repeated elements matching `tag_local` along with their attributes and inner XML.
/// Protects against malformed XML by returning `RcError::Protocol` on parser errors.
pub fn extract_elements(xml: &str, tag_local: &str) -> RcResult<Vec<XmlElementSlice>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut results = Vec::new();

    let mut capturing = false;
    let mut depth = 0usize;
    let mut start_pos = 0usize;
    let mut current_attrs: Vec<(String, String)> = Vec::new();

    loop {
        let pos_before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if !capturing && local_name(e.name().as_ref()) == tag_local {
                    capturing = true;
                    depth = 1;
                    current_attrs.clear();
                    for a in e.attributes().flatten() {
                        let k = local_name(a.key.as_ref()).to_string();
                        if let Ok(v) = a.normalized_value(XmlVersion::Implicit1_0) {
                            current_attrs.push((k, v.into_owned()));
                        }
                    }
                    start_pos = reader.buffer_position() as usize;
                } else if capturing {
                    depth += 1;
                }
            }
            Ok(Event::Empty(e)) if !capturing && local_name(e.name().as_ref()) == tag_local => {
                let mut attrs = Vec::new();
                for a in e.attributes().flatten() {
                    let k = local_name(a.key.as_ref()).to_string();
                    if let Ok(v) = a.normalized_value(XmlVersion::Implicit1_0) {
                        attrs.push((k, v.into_owned()));
                    }
                }
                results.push(XmlElementSlice {
                    attrs,
                    inner_xml: String::new(),
                });
            }
            Ok(Event::End(_)) if capturing => {
                depth -= 1;
                if depth == 0 {
                    let end_pos = pos_before.min(xml.len());
                    let inner_xml = if start_pos <= end_pos {
                        xml[start_pos..end_pos].to_string()
                    } else {
                        String::new()
                    };
                    results.push(XmlElementSlice {
                        attrs: std::mem::take(&mut current_attrs),
                        inner_xml,
                    });
                    capturing = false;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(RcError::Protocol(format!("malformed ONVIF XML: {e}")));
            }
            _ => {}
        }
    }

    Ok(results)
}

/// Detect SOAP Faults (including `NotAuthorized` / authentication errors).
pub fn check_soap_fault(xml: &str, target: &str) -> RcResult<()> {
    if find_first_text(xml, "Fault").is_some()
        || find_first_text(xml, "Reason").is_some()
        || find_first_text(xml, "faultstring").is_some()
    {
        let reason = find_first_text(xml, "Text")
            .or_else(|| find_first_text(xml, "faultstring"))
            .unwrap_or_else(|| "SOAP fault returned by device".to_string());
        let subcode = find_first_text(xml, "Value").unwrap_or_default();
        let combined = format!("{subcode} {reason}").to_ascii_lowercase();
        if combined.contains("notauthorized")
            || combined.contains("unauthorized")
            || combined.contains("auth")
            || combined.contains("sender") && combined.contains("security")
        {
            return Err(RcError::AuthFailed {
                target: target.to_string(),
                reason,
            });
        }
        return Err(RcError::Protocol(format!(
            "ONVIF fault from {target}: {reason}"
        )));
    }
    Ok(())
}
