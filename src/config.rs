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

    pub fn has_trusted_local_jar(&self, host_style: HostPathStyle) -> bool {
        is_trusted_absolute_path_for_host(&self.plantuml_jar_path, host_style)
    }

    pub fn has_trusted_dot_path(&self, host_style: HostPathStyle) -> bool {
        is_trusted_absolute_path_for_host(&self.dot_path, host_style)
    }

    pub fn is_valid_server_url(&self) -> bool {
        let url = self.server_url.trim();
        url.starts_with("https://") || url.starts_with("http://")
    }
}

/// Path syntax of the execution host where `java` runs (local desktop or remote SSH host).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPathStyle {
    /// Linux / macOS / Unix execution host: absolute paths start with `/` and never use Windows drive letters or `\`.
    Posix,
    /// Windows execution host: absolute paths start with `<Drive>:\` or `<Drive>:/`.
    Windows,
    /// Execution host style could not be determined unambiguously (fail closed).
    Unknown,
}

impl HostPathStyle {
    /// Infers the host path style from an authoritative absolute host path (such as `Project::root()`).
    pub fn detect_from_absolute_path(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
            return Self::Unknown;
        }
        if is_windows_drive_absolute_prefix(trimmed) {
            Self::Windows
        } else if trimmed.starts_with('/') && !trimmed.contains('\\') {
            Self::Posix
        } else {
            Self::Unknown
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Posix => "POSIX (Linux/macOS)",
            Self::Windows => "Windows",
            Self::Unknown => "unknown",
        }
    }
}

fn is_windows_drive_absolute_prefix(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    bytes.len() >= 4
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Validates that a configured executable or JAR path is a trusted absolute local path
/// matching the execution host's OS path style (`host_style`).
///
/// Rejects:
/// - empty paths or ASCII control characters
/// - UNC / network share paths (`\\server\share\...`, `//server/share/...`)
/// - relative paths (`plantuml.jar`, `./plantuml.jar`, `tools/plantuml.jar`, `C:plantuml.jar`, `\plantuml.jar`)
/// - `.` and `..` traversal segments
/// - OS-mismatched paths (e.g. `C:/tools/plantuml.jar` on a POSIX host, or `/opt/plantuml.jar` on a Windows host)
/// - any path when `host_style` is `HostPathStyle::Unknown` (fail closed)
pub fn is_trusted_absolute_path_for_host(raw: &str, host_style: HostPathStyle) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return false;
    }

    match host_style {
        HostPathStyle::Posix => {
            // On POSIX, backslashes and Windows drive prefixes (e.g. `C:/...`) are relative paths!
            if !trimmed.starts_with('/') || trimmed.contains('\\') {
                return false;
            }
            let remainder = &trimmed[1..];
            if remainder.trim().is_empty() {
                return false;
            }
            let mut has_component = false;
            for segment in remainder.split('/') {
                if segment.is_empty() {
                    continue;
                }
                if segment == "." || segment == ".." {
                    return false;
                }
                has_component = true;
            }
            has_component
        }
        HostPathStyle::Windows => {
            // On Windows, `/opt/plantuml.jar` is drive-relative and `\plantuml.jar` lacks a drive letter.
            if !is_windows_drive_absolute_prefix(trimmed) {
                return false;
            }
            let remainder = &trimmed[3..];
            if remainder.trim().is_empty() {
                return false;
            }
            let mut has_component = false;
            for segment in remainder.split(['/', '\\']) {
                if segment.is_empty() {
                    continue;
                }
                if segment == "." || segment == ".." {
                    return false;
                }
                has_component = true;
            }
            has_component
        }
        HostPathStyle::Unknown => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_host_path_style_from_project_roots() {
        assert_eq!(HostPathStyle::detect_from_absolute_path("/work/demo"), HostPathStyle::Posix);
        assert_eq!(HostPathStyle::detect_from_absolute_path("/Users/dev/app"), HostPathStyle::Posix);
        assert_eq!(HostPathStyle::detect_from_absolute_path(r"C:\work\demo"), HostPathStyle::Windows);
        assert_eq!(HostPathStyle::detect_from_absolute_path("D:/work/demo"), HostPathStyle::Windows);
        assert_eq!(HostPathStyle::detect_from_absolute_path("relative/dir"), HostPathStyle::Unknown);
        assert_eq!(HostPathStyle::detect_from_absolute_path(r"\\server\share"), HostPathStyle::Unknown);
        assert_eq!(HostPathStyle::detect_from_absolute_path(""), HostPathStyle::Unknown);
    }

    #[test]
    fn validates_paths_strictly_against_posix_host_style() {
        assert!(is_trusted_absolute_path_for_host(
            "/usr/local/share/plantuml.jar",
            HostPathStyle::Posix
        ));
        assert!(is_trusted_absolute_path_for_host("/opt/homebrew/bin/dot", HostPathStyle::Posix));

        for bad in [
            "",
            "plantuml.jar",
            "./plantuml.jar",
            "../plantuml.jar",
            "/",
            "/opt/../project/plantuml.jar",
            "/opt/./plantuml.jar",
            "C:/tools/plantuml.jar",
            r"C:\tools\plantuml.jar",
            r"/usr/local\plantuml.jar",
            "//fileserver/share/plantuml.jar",
            "/opt/plantuml.jar\n--evil",
        ] {
            assert!(
                !is_trusted_absolute_path_for_host(bad, HostPathStyle::Posix),
                "expected POSIX host to reject path: {bad:?}"
            );
        }
    }

    #[test]
    fn validates_paths_strictly_against_windows_host_style() {
        assert!(is_trusted_absolute_path_for_host(
            r"C:\tools\plantuml.jar",
            HostPathStyle::Windows
        ));
        assert!(is_trusted_absolute_path_for_host(
            "D:/Graphviz/bin/dot.exe",
            HostPathStyle::Windows
        ));

        for bad in [
            "",
            "plantuml.jar",
            r".\plantuml.jar",
            "C:plantuml.jar",
            r"\plantuml.jar",
            r"C:\",
            r"C:\tools\..\evil\plantuml.jar",
            "/usr/local/share/plantuml.jar",
            "/opt/bin/dot",
            r"\\fileserver\share\plantuml.jar",
            "//fileserver/share/plantuml.jar",
        ] {
            assert!(
                !is_trusted_absolute_path_for_host(bad, HostPathStyle::Windows),
                "expected Windows host to reject path: {bad:?}"
            );
        }
    }

    #[test]
    fn unknown_host_style_fails_closed() {
        assert!(!is_trusted_absolute_path_for_host(
            "/usr/local/share/plantuml.jar",
            HostPathStyle::Unknown
        ));
        assert!(!is_trusted_absolute_path_for_host(
            r"C:\tools\plantuml.jar",
            HostPathStyle::Unknown
        ));
    }
}
