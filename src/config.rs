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

    pub fn is_valid_server_url(&self) -> bool {
        let url = self.server_url.trim();
        url.starts_with("https://") || url.starts_with("http://")
    }
}
