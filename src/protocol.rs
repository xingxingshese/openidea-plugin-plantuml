use serde::{Deserialize, Serialize};

use crate::config::{RenderBackendKind, RenderFormat, RenderMode};

/// Messages sent from the Rust WASM plugin to `web/preview.html`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum HostToWebMessage {
    ThemeChanged {
        theme: String,
    },
    RenderStart {
        #[serde(rename = "requestId")]
        request_id: u64,
        #[serde(rename = "documentPath")]
        document_path: String,
    },
    RenderResult {
        #[serde(rename = "requestId")]
        request_id: u64,
        format: RenderFormat,
        content: String,
        backend: RenderBackendKind,
        #[serde(rename = "elapsedMs")]
        elapsed_ms: u64,
        #[serde(rename = "documentPath")]
        document_path: String,
        warnings: Vec<String>,
    },
    RenderError {
        #[serde(rename = "requestId")]
        request_id: u64,
        message: String,
        details: Option<String>,
        backend: RenderBackendKind,
        #[serde(rename = "canSwitchToServer")]
        can_switch_to_server: bool,
        #[serde(rename = "degradationHint")]
        degradation_hint: Option<String>,
    },
    ConfigUpdated {
        #[serde(rename = "renderMode")]
        render_mode: RenderMode,
        #[serde(rename = "debounceMs")]
        debounce_ms: u64,
    },
    ExportResult {
        ok: bool,
        format: RenderFormat,
        #[serde(rename = "outputPath")]
        output_path: Option<String>,
        error: Option<String>,
    },
    /// Delivers rendered export payload to `web/preview.html` so it can open
    /// OpenIDEA's native `window.openidea.saveFile` dialog (especially for binary PNG).
    ExportDownload {
        format: RenderFormat,
        #[serde(rename = "fileName")]
        file_name: String,
        /// UTF-8 SVG text or standard Base64-encoded PNG bytes.
        content: String,
    },
}

/// Messages sent from `web/preview.html` back to the Rust WASM plugin via `openidea.postMessage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum WebToHostMessage {
    Ready,
    Refresh,
    ExportSvg,
    ExportPng,
    SwitchToServer,
    OpenSettings,
    /// Document update pushed from `window.openidea.document.onChange` in split preview.
    DocumentChanged {
        path: String,
        version: u64,
        text: String,
    },
}
