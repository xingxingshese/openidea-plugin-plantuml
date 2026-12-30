use serde::{Deserialize, Serialize};

pub const DEFAULT_SERVER_URL: &str = "https://www.plantuml.com/plantuml";
pub const DEFAULT_DEBOUNCE_MS: u64 = 300;
pub const MIN_DEBOUNCE_MS: u64 = 50;
pub const MAX_DEBOUNCE_MS: u64 = 5_000;
pub const DEFAULT_HTTP_TIMEOUT_MS: u64 = 15_000;
pub const DEFAULT_PROCESS_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RenderMode {
    Auto,
    Local,
    Server,
}

impl Default for RenderMode {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RenderFormat {
    Svg,
    Png,
}

impl RenderFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
        }
    }

    pub fn cli_flag(self) -> &'static str {
        match self {
            Self::Svg => "-tsvg",
            Self::Png => "-tpng",
        }
    }

    pub fn file_extension(self) -> &'static str {
        self.as_str()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RenderBackendKind {
    Local,
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSettings {
    #[serde(rename = "renderMode", default)]
    pub render_mode: RenderMode,

    #[serde(rename = "plantumlJarPath", default)]
    pub plantuml_jar_path: String,

    #[serde(rename = "dotPath", default)]
    pub dot_path: String,

    #[serde(rename = "serverUrl", default = "default_server_url")]
    pub server_url: String,

    #[serde(rename = "debounceMs", default = "default_debounce_ms")]
    pub debounce_ms: u64,

    #[serde(rename = "httpTimeoutMs", default = "default_http_timeout_ms")]
    pub http_timeout_ms: u64,

    #[serde(rename = "processTimeoutMs", default = "default_process_timeout_ms")]
    pub process_timeout_ms: u64,
}

fn default_server_url() -> String {
    DEFAULT_SERVER_URL.to_string()
}

fn default_debounce_ms() -> u64 {
    DEFAULT_DEBOUNCE_MS
}

fn default_http_timeout_ms() -> u64 {
    DEFAULT_HTTP_TIMEOUT_MS
}

fn default_process_timeout_ms() -> u64 {
    DEFAULT_PROCESS_TIMEOUT_MS
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self {
            render_mode: RenderMode::Auto,
            plantuml_jar_path: String::new(),
            dot_path: String::new(),
            server_url: default_server_url(),
            debounce_ms: default_debounce_ms(),
            http_timeout_ms: default_http_timeout_ms(),
            process_timeout_ms: default_process_timeout_ms(),
        }
    }
}

impl PluginSettings {
    pub fn normalized(mut self) -> Self {
        self.plantuml_jar_path = self.plantuml_jar_path.trim().to_string();
        self.dot_path = self.dot_path.trim().to_string();
        self.server_url = self.server_url.trim().trim_end_matches('/').to_string();
        if self.server_url.is_empty() {
            self.server_url = default_server_url();
        }
        self.debounce_ms = self.debounce_ms.clamp(MIN_DEBOUNCE_MS, MAX_DEBOUNCE_MS);
        if self.http_timeout_ms == 0 {
            self.http_timeout_ms = DEFAULT_HTTP_TIMEOUT_MS;
        }
        if self.process_timeout_ms == 0 {
            self.process_timeout_ms = DEFAULT_PROCESS_TIMEOUT_MS;
        }
        self
    }

    pub fn has_local_jar(&self) -> bool {
        !self.plantuml_jar_path.trim().is_empty()
    }

    pub fn has_dot_path(&self) -> bool {
        !self.dot_path.trim().is_empty()
    }

    pub fn has_trusted_local_jar(&self) -> bool {
        is_trusted_absolute_path(&self.plantuml_jar_path)
    }

    pub fn has_trusted_dot_path(&self) -> bool {
        is_trusted_absolute_path(&self.dot_path)
    }

    pub fn is_valid_server_url(&self) -> bool {
        let url = self.server_url.trim();
        url.starts_with("https://") || url.starts_with("http://")
    }
}

/// Validates that a configured executable or JAR path is a trusted absolute local path.
///
/// Rejects:
/// - empty paths
/// - relative paths (`plantuml.jar`, `./plantuml.jar`, `tools/plantuml.jar`)
/// - Windows drive-relative paths (`C:plantuml.jar`) and root-relative paths (`\plantuml.jar`)
/// - UNC / network share paths (`\\server\share\...`, `//server/share/...`)
/// - paths containing `..` parent traversal segments or ASCII control characters
pub fn is_trusted_absolute_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return false;
    }

    let bytes = trimmed.as_bytes();

    // Reject UNC / network paths (`\\server\...` or `//server/...`).
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return false;
    }

    let is_posix_abs = bytes[0] == b'/' && bytes.len() > 1;
    let is_windows_abs = bytes.len() >= 4
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');

    if !is_posix_abs && !is_windows_abs {
        return false;
    }

    let remainder = if is_windows_abs {
        &trimmed[3..]
    } else {
        &trimmed[1..]
    };

    if remainder.trim().is_empty() {
        return false;
    }

    let mut has_component = false;
    for segment in remainder.split(['/', '\\']) {
        if segment.is_empty() {
            continue;
        }
        if segment == ".." || segment == "." {
            return false;
        }
        has_component = true;
    }

    has_component
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_posix_and_windows_absolute_paths() {
        assert!(is_trusted_absolute_path("/usr/local/share/plantuml.jar"));
        assert!(is_trusted_absolute_path("/opt/homebrew/bin/dot"));
        assert!(is_trusted_absolute_path(r"C:\tools\plantuml.jar"));
        assert!(is_trusted_absolute_path("D:/Graphviz/bin/dot.exe"));
    }

    #[test]
    fn rejects_relative_traversal_and_unc_paths() {
        for bad in [
            "",
            "   ",
            "plantuml.jar",
            "./plantuml.jar",
            r".\plantuml.jar",
            "tools/plantuml.jar",
            "../plantuml.jar",
            "C:plantuml.jar",
            r"\plantuml.jar",
            "/",
            "C:\\",
            "/opt/../project/plantuml.jar",
            r"C:\tools\..\evil\plantuml.jar",
            r"\\fileserver\share\plantuml.jar",
            "//fileserver/share/plantuml.jar",
            "/opt/plantuml.jar\n--evil",
        ] {
            assert!(
                !is_trusted_absolute_path(bad),
                "expected path to be rejected as untrusted/relative: {bad:?}"
            );
        }
    }
}
