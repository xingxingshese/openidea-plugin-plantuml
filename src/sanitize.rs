//! Pure-Rust SVG sanitizer executed before injecting renderer output into `web/preview.html`.
//!
//! Strips active content elements (`<script>`, `<foreignObject>`, `<iframe>`, `<object>`,
//! `<embed>`, `<applet>`, `<meta>`, `<link>`, `<base>`), inline `on*` event attributes,
//! and dangerous URI schemes (`javascript:`, `vbscript:`, `data:text/html`).

const FORBIDDEN_PAIRED_TAGS: &[&str] = &[
    "script",
    "foreignobject",
    "iframe",
    "object",
    "embed",
    "applet",
];

const FORBIDDEN_VOID_TAGS: &[&str] = &["meta", "link", "base", "embed", "iframe", "script"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedSvg {
    pub svg: String,
    pub removed_elements: usize,
    pub removed_attributes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SanitizeError {
    EmptyInput,
    MissingSvgRoot,
}

impl std::fmt::Display for SanitizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "Renderer returned empty SVG output."),
            Self::MissingSvgRoot => {
                write!(f, "Renderer output does not contain a valid <svg> root element.")
            }
        }
    }
}

impl std::error::Error for SanitizeError {}

pub fn sanitize_svg(input: &str) -> Result<SanitizedSvg, SanitizeError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(SanitizeError::EmptyInput);
    }

    let lower_check = trimmed.to_ascii_lowercase();
    if !lower_check.contains("<svg") {
        return Err(SanitizeError::MissingSvgRoot);
    }

    let mut removed_elements = 0usize;
    let mut removed_attributes = 0usize;

    // Pass 1: remove forbidden paired blocks & self-closing forbidden tags.
    let stripped_blocks = strip_forbidden_elements(trimmed, &mut removed_elements);

    // Pass 2: sanitize attributes on every remaining XML/SVG element tag.
    let sanitized = sanitize_tag_attributes(&stripped_blocks, &mut removed_attributes);

    if !sanitized.to_ascii_lowercase().contains("<svg") {
        return Err(SanitizeError::MissingSvgRoot);
    }

    Ok(SanitizedSvg {
        svg: sanitized,
        removed_elements,
        removed_attributes,
    })
}

fn strip_forbidden_elements(input: &str, removed_elements: &mut usize) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        if bytes[i] == b'<' {
            // Preserve XML comments, processing instructions, CDATA, DOCTYPE verbatim.
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    let next = i + 4 + end + 3;
                    out.push_str(&input[i..next]);
                    i = next;
                    continue;
                }
            } else if input[i..].starts_with("<?") {
                if let Some(end) = input[i + 2..].find("?>") {
                    let next = i + 2 + end + 2;
                    out.push_str(&input[i..next]);
                    i = next;
                    continue;
                }
            } else if input[i..].starts_with("<![CDATA[") {
                if let Some(end) = input[i + 9..].find("]]>") {
                    let next = i + 9 + end + 3;
                    out.push_str(&input[i..next]);
                    i = next;
                    continue;
                }
            }

            if let Some((tag_name, tag_end, is_closing, is_self_closing)) = parse_tag_header(input, i) {
                let lower_name = tag_name.to_ascii_lowercase();
                // Strip local name if namespace-prefixed (e.g. svg:script).
                let local_name = lower_name.rsplit(':').next().unwrap_or(&lower_name);

                if !is_closing && FORBIDDEN_PAIRED_TAGS.contains(&local_name) {
                    *removed_elements += 1;
                    if is_self_closing {
                        i = tag_end;
                        continue;
                    }
                    // Skip until matching closing tag (or end of input if unclosed).
                    if let Some(close_end) = find_closing_tag_end(input, tag_end, local_name) {
                        i = close_end;
                    } else {
                        i = len;
                    }
                    continue;
                }

                if !is_closing && FORBIDDEN_VOID_TAGS.contains(&local_name) {
                    *removed_elements += 1;
                    i = tag_end;
                    continue;
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn find_closing_tag_end(input: &str, start: usize, target_local: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some((tag_name, tag_end, is_closing, _)) = parse_tag_header(input, i) {
                let lower = tag_name.to_ascii_lowercase();
                let local = lower.rsplit(':').next().unwrap_or(&lower);
                if is_closing && local == target_local {
                    return Some(tag_end);
                }
            }
        }
        i += 1;
    }
    None
}

/// Parses `<tag ...>` or `</tag>` starting at `start` (which must be `<`).
/// Returns `(tag_name, exclusive_end_index, is_closing, is_self_closing)`.
fn parse_tag_header(input: &str, start: usize) -> Option<(&str, usize, bool, bool)> {
    let bytes = input.as_bytes();
    if bytes.get(start) != Some(&b'<') {
        return None;
    }

    let mut idx = start + 1;
    let is_closing = bytes.get(idx) == Some(&b'/');
    if is_closing {
        idx += 1;
    }

    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }

    let name_start = idx;
    while idx < bytes.len()
        && (bytes[idx].is_ascii_alphanumeric()
            || bytes[idx] == b':'
            || bytes[idx] == b'-'
            || bytes[idx] == b'_')
    {
        idx += 1;
    }
    if idx == name_start {
        return None;
    }
    let tag_name = &input[name_start..idx];

    // Advance to closing `>` while respecting quoted attribute values.
    let mut quote: Option<u8> = None;
    while idx < bytes.len() {
        let b = bytes[idx];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    let prev_non_ws = input[start..idx].trim_end();
                    let is_self_closing = !is_closing && prev_non_ws.ends_with('/');
                    return Some((tag_name, idx + 1, is_closing, is_self_closing));
                }
            }
        }
        idx += 1;
    }
    None
}

fn sanitize_tag_attributes(input: &str, removed_attributes: &mut usize) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        if bytes[i] == b'<' {
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    let next = i + 4 + end + 3;
                    out.push_str(&input[i..next]);
                    i = next;
                    continue;
                }
            } else if input[i..].starts_with("<?") {
                if let Some(end) = input[i + 2..].find("?>") {
                    let next = i + 2 + end + 2;
                    out.push_str(&input[i..next]);
                    i = next;
                    continue;
                }
            } else if input[i..].starts_with("<![CDATA[") {
                if let Some(end) = input[i + 9..].find("]]>") {
                    let next = i + 9 + end + 3;
                    out.push_str(&input[i..next]);
                    i = next;
                    continue;
                }
            }

            if let Some((tag_name, tag_end, is_closing, is_self_closing)) = parse_tag_header(input, i) {
                if is_closing {
                    out.push_str(&input[i..tag_end]);
                    i = tag_end;
                    continue;
                }

                let inner_start = i + 1 + tag_name.len();
                let inner_end = if is_self_closing {
                    input[i..tag_end - 1].trim_end().len() + i - 1
                } else {
                    tag_end - 1
                };
                let attrs_raw = if inner_start < inner_end {
                    &input[inner_start..inner_end]
                } else {
                    ""
                };

                let clean_attrs = filter_attributes(attrs_raw, removed_attributes);
                out.push('<');
                out.push_str(tag_name);
                if !clean_attrs.is_empty() {
                    out.push(' ');
                    out.push_str(&clean_attrs);
                }
                if is_self_closing {
                    out.push_str("/>");
                } else {
                    out.push('>');
                }
                i = tag_end;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn filter_attributes(raw: &str, removed_attributes: &mut usize) -> String {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut kept: Vec<String> = Vec::new();

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len || bytes[i] == b'/' {
            break;
        }

        let name_start = i;
        while i < len
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let name = &raw[name_start..i];
        if name.is_empty() {
            i += 1;
            continue;
        }

        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }

        let mut value_raw: Option<&str> = None;
        let mut full_val_slice: Option<&str> = None;
        if i < len && bytes[i] == b'=' {
            i += 1;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                let slice_start = i;
                i += 1;
                let val_start = i;
                while i < len && bytes[i] != q {
                    i += 1;
                }
                let val_end = i;
                if i < len {
                    i += 1;
                }
                value_raw = Some(&raw[val_start..val_end]);
                full_val_slice = Some(&raw[slice_start..i]);
            } else {
                let val_start = i;
                while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                value_raw = Some(&raw[val_start..i]);
                full_val_slice = Some(&raw[val_start..i]);
            }
        }

        let lower_name = name.to_ascii_lowercase();
        let drop_event_attr = lower_name.starts_with("on");
        let drop_uri_attr = matches!(
            lower_name.as_str(),
            "href" | "xlink:href" | "src" | "formaction" | "action"
        ) && value_raw.map(is_dangerous_uri).unwrap_or(false);

        if drop_event_attr || drop_uri_attr {
            *removed_attributes += 1;
            continue;
        }

        match full_val_slice {
            Some(v) => kept.push(format!("{name}={v}")),
            None => kept.push(name.to_string()),
        }
    }

    kept.join(" ")
}

fn is_dangerous_uri(value: &str) -> bool {
    let normalized: String = value
        .chars()
        .filter(|c| !c.is_ascii_control() && !c.is_ascii_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();

    normalized.starts_with("javascript:")
        || normalized.starts_with("vbscript:")
        || normalized.starts_with("data:text/html")
        || normalized.starts_with("data:application/xhtml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_script_foreign_object_and_event_handlers() {
        let dirty = r#"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)">
            <script>alert('xss')</script>
            <foreignObject><body><img src=x onerror=alert(2)></body></foreignObject>
            <g onclick="evil()"><rect width="10" height="10" fill="red"/></g>
            <a xlink:href="javascript:alert(3)"><text>Click</text></a>
            <a href="https://plantuml.com"><text>Safe Link</text></a>
        </svg>"#;

        let res = sanitize_svg(dirty).expect("valid svg root");
        assert!(res.removed_elements >= 2);
        assert!(res.removed_attributes >= 3);
        assert!(!res.svg.contains("<script"));
        assert!(!res.svg.contains("foreignObject"));
        assert!(!res.svg.contains("onload"));
        assert!(!res.svg.contains("onclick"));
        assert!(!res.svg.contains("javascript:"));
        assert!(res.svg.contains("https://plantuml.com"));
        assert!(res.svg.contains("<rect width=\"10\" height=\"10\" fill=\"red\"/>"));
    }

    #[test]
    fn rejects_non_svg_payload() {
        assert_eq!(sanitize_svg("   "), Err(SanitizeError::EmptyInput));
        assert_eq!(
            sanitize_svg("<html><body>502 Bad Gateway</body></html>"),
            Err(SanitizeError::MissingSvgRoot)
        );
    }
}
