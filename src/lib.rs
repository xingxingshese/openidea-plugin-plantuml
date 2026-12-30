pub mod completion;
pub mod config;
pub mod encoding;
pub mod host;
pub mod openidea_bridge;
pub mod protocol;
pub mod renderer;
pub mod sanitize;
pub mod syntax;

use serde_json::json;

use crate::completion::CompletionItem;
use crate::config::{PluginSettings, RenderFormat, RenderMode};
use crate::host::{EditorDocument, HostBridge, NotificationLevel};
use crate::protocol::{HostToWebMessage, WebToHostMessage};
use crate::renderer::{RenderFailure, RenderOutcome, RenderRequest};

pub const PREVIEW_VIEW_ID: &str = "plantuml.preview";
pub const CMD_OPEN_PREVIEW: &str = "plantuml.open-preview";
pub const CMD_REFRESH_PREVIEW: &str = "plantuml.refresh-preview";
pub const CMD_EXPORT_SVG: &str = "plantuml.export-svg";
pub const CMD_EXPORT_PNG: &str = "plantuml.export-png";
pub const CMD_SWITCH_TO_SERVER: &str = "plantuml.switch-to-server";

#[derive(Debug, Clone)]
struct PendingDocumentChange {
    document: EditorDocument,
    generation: u64,
    due_at_ms: u64,
}

/// Core stateful controller for `openidea-plugin-plantuml`.
///
/// Manages:
/// 1. Debounced document change tracking (`debounceMs`).
/// 2. Monotonic generation IDs to cancel / discard out-of-order render responses.
/// 3. Dual-backend rendering orchestration (local `plantuml.jar` pipe & HTTP PlantUML Server).
/// 4. Bidirectional `web/preview.html` messaging and SVG/PNG export commands.
/// 5. Basic PlantUML keyword and `!theme` completions.
#[derive(Debug, Default)]
pub struct PlantUmlPlugin {
    pending: Option<PendingDocumentChange>,
    latest_generation: u64,
    last_applied_generation: u64,
    last_document: Option<EditorDocument>,
}

impl PlantUmlPlugin {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn latest_generation(&self) -> u64 {
        self.latest_generation
    }

    pub fn last_applied_generation(&self) -> u64 {
        self.last_applied_generation
    }

    pub fn has_pending_render(&self) -> bool {
        self.pending.is_some()
    }

    /// Checks whether a file path has a supported PlantUML file extension.
    pub fn is_plantuml_path(path: &str) -> bool {
        let lower = path.trim().to_ascii_lowercase();
        lower.ends_with(".puml")
            || lower.ends_with(".plantuml")
            || lower.ends_with(".iuml")
            || lower.ends_with(".wsd")
    }

    /// Checks whether a document's actual language ID or file path belongs to PlantUML.
    pub fn is_plantuml_document(doc: &EditorDocument) -> bool {
        doc.language_id.eq_ignore_ascii_case("plantuml") || Self::is_plantuml_path(&doc.path)
    }

    /// Handles an editor buffer change event:
    /// - Immediately increments `latest_generation` so any in-flight older render is cancelled/ignored.
    /// - Schedules a debounced render at `now_ms + settings.debounce_ms`.
    pub fn on_document_changed(&mut self, host: &dyn HostBridge, doc: EditorDocument) -> Option<u64> {
        if !Self::is_plantuml_document(&doc) {
            return None;
        }

        let settings = host.read_settings().unwrap_or_default().normalized();
        self.latest_generation += 1;
        let generation = self.latest_generation;
        self.last_document = Some(doc.clone());
        self.pending = Some(PendingDocumentChange {
            document: doc,
            generation,
            due_at_ms: host.now_ms().saturating_add(settings.debounce_ms),
        });
        Some(generation)
    }

    /// Polls the debounce timer. When `host.now_ms() >= due_at_ms`, dispatches the latest
    /// pending render and returns its generation ID.
    pub fn tick(&mut self, host: &dyn HostBridge) -> Option<u64> {
        let is_due = self
            .pending
            .as_ref()
            .map(|p| host.now_ms() >= p.due_at_ms)
            .unwrap_or(false);

        if !is_due {
            return None;
        }

        let pending = self.pending.take()?;
        self.render_generation_sync(host, &pending.document, pending.generation);
        Some(pending.generation)
    }

    /// Starts an explicit render immediately (bypassing debounce), e.g. on Refresh or Preview Ready.
    ///
    /// Ignores non-PlantUML documents so unrelated files are never cached or sent to any backend.
    pub fn render_immediately(&mut self, host: &dyn HostBridge, doc: EditorDocument) -> Option<u64> {
        if !Self::is_plantuml_document(&doc) {
            return None;
        }
        self.pending = None;
        self.latest_generation += 1;
        let generation = self.latest_generation;
        self.last_document = Some(doc.clone());
        self.render_generation_sync(host, &doc, generation);
        Some(generation)
    }

    /// Applies an asynchronous render completion with strict anti-out-of-order protection.
    ///
    /// Returns `true` if applied to `web/preview.html`, or `false` if dropped as stale/cancelled.
    pub fn apply_render_completion(
        &mut self,
        host: &dyn HostBridge,
        generation: u64,
        document_path: &str,
        result: Result<RenderOutcome, RenderFailure>,
    ) -> bool {
        if generation < self.latest_generation || generation <= self.last_applied_generation {
            return false;
        }

        self.last_applied_generation = generation;
        match result {
            Ok(outcome) => {
                let msg = HostToWebMessage::RenderResult {
                    request_id: generation,
                    format: outcome.format,
                    content: outcome.preview_payload,
                    backend: outcome.backend,
                    elapsed_ms: outcome.elapsed_ms,
                    document_path: document_path.to_string(),
                    warnings: outcome.warnings,
                };
                self.post_to_preview(host, &msg);
            }
            Err(failure) => {
                let msg = HostToWebMessage::RenderError {
                    request_id: generation,
                    message: failure.message,
                    details: failure.details,
                    backend: failure.backend,
                    can_switch_to_server: failure.can_switch_to_server,
                    degradation_hint: failure.degradation_hint,
                };
                self.post_to_preview(host, &msg);
            }
        }
        true
    }

    fn render_generation_sync(
        &mut self,
        host: &dyn HostBridge,
        doc: &EditorDocument,
        generation: u64,
    ) {
        if generation < self.latest_generation {
            return;
        }

        self.post_to_preview(
            host,
            &HostToWebMessage::RenderStart {
                request_id: generation,
                document_path: doc.path.clone(),
            },
        );

        let settings = host.read_settings().unwrap_or_default().normalized();
        let req = RenderRequest {
            source: doc.content.clone(),
            format: RenderFormat::Svg,
            document_path: doc.path.clone(),
        };
        let result = renderer::render_diagram(host, &settings, &req);
        self.apply_render_completion(host, generation, &doc.path, result);
    }

    /// Executes an IDE command registered in `plugin.toml`.
    pub fn execute_command(
        &mut self,
        host: &dyn HostBridge,
        command_id: &str,
    ) -> Result<(), String> {
        match command_id {
            CMD_OPEN_PREVIEW | CMD_REFRESH_PREVIEW => {
                let doc = self.resolve_target_document(host).ok_or_else(|| {
                    "No active PlantUML document to preview.".to_string()
                })?;
                self.render_immediately(host, doc);
                Ok(())
            }
            CMD_EXPORT_SVG => self.export_active_diagram(host, RenderFormat::Svg),
            CMD_EXPORT_PNG => self.export_active_diagram(host, RenderFormat::Png),
            CMD_SWITCH_TO_SERVER => self.switch_to_server_mode(host),
            other => Err(format!("Unknown PlantUML command: {other}")),
        }
    }

    /// Handles messages sent from `web/preview.html` via `openidea.postMessage(...)`.
    pub fn on_view_message(
        &mut self,
        host: &dyn HostBridge,
        view_id: &str,
        raw_json: &str,
    ) -> Result<(), String> {
        if view_id != PREVIEW_VIEW_ID {
            return Ok(());
        }
        let msg: WebToHostMessage = serde_json::from_str(raw_json)
            .map_err(|e| format!("Invalid webview message JSON: {e}"))?;

        match msg {
            WebToHostMessage::Ready | WebToHostMessage::Refresh => {
                if let Some(doc) = self.resolve_target_document(host) {
                    self.render_immediately(host, doc);
                }
                Ok(())
            }
            WebToHostMessage::ExportSvg => self.export_active_diagram(host, RenderFormat::Svg),
            WebToHostMessage::ExportPng => self.export_active_diagram(host, RenderFormat::Png),
            WebToHostMessage::SwitchToServer => self.switch_to_server_mode(host),
            WebToHostMessage::OpenSettings => Ok(()),
            WebToHostMessage::DocumentChanged {
                path,
                version,
                text,
            } => {
                // Do not fabricate `language_id = "plantuml"`: require a supported PlantUML path
                // extension before caching or rendering.
                let doc = EditorDocument {
                    path,
                    language_id: String::new(),
                    content: text,
                    version,
                };
                self.on_document_changed(host, doc);
                Ok(())
            }
        }
    }

    /// Syncs IDE light/dark theme updates into `web/preview.html`.
    pub fn on_theme_changed(&self, host: &dyn HostBridge, theme: &str) {
        let normalized = if theme.eq_ignore_ascii_case("light") {
            "light"
        } else {
            "dark"
        };
        self.post_to_preview(
            host,
            &HostToWebMessage::ThemeChanged {
                theme: normalized.to_string(),
            },
        );
    }

    /// Reloads settings after user edits them in OpenIDEA Settings and re-renders.
    pub fn on_settings_changed(&mut self, host: &dyn HostBridge) {
        let settings = host.read_settings().unwrap_or_default().normalized();
        self.notify_config_updated(host, &settings);
        if let Some(doc) = self.resolve_target_document(host) {
            self.render_immediately(host, doc);
        }
    }

    /// Provides PlantUML keyword / directive / `!theme` completions.
    pub fn on_complete(&self, source: &str, line: usize, character: usize) -> Vec<CompletionItem> {
        completion::provide_completions(source, line, character)
    }

    fn switch_to_server_mode(&mut self, host: &dyn HostBridge) -> Result<(), String> {
        host.write_setting("renderMode", json!("server"))
            .map_err(|e| format!("Failed to update renderMode setting: {e}"))?;
        let settings = host.read_settings().unwrap_or_else(|_| PluginSettings {
            render_mode: RenderMode::Server,
            ..PluginSettings::default()
        });
        self.notify_config_updated(host, &settings);
        host.show_notification(
            NotificationLevel::Info,
            &format!(
                "PlantUML render mode switched to Server ({}).",
                settings.server_url
            ),
        );
        if let Some(doc) = self.resolve_target_document(host) {
            self.render_immediately(host, doc);
        }
        Ok(())
    }

    fn export_active_diagram(
        &mut self,
        host: &dyn HostBridge,
        format: RenderFormat,
    ) -> Result<(), String> {
        let doc = self.resolve_target_document(host).ok_or_else(|| {
            let err = "No active PlantUML document to export.".to_string();
            self.post_to_preview(
                host,
                &HostToWebMessage::ExportResult {
                    ok: false,
                    format,
                    output_path: None,
                    error: Some(err.clone()),
                },
            );
            err
        })?;

        let settings = host.read_settings().unwrap_or_default().normalized();
        let req = RenderRequest {
            source: doc.content.clone(),
            format,
            document_path: doc.path.clone(),
        };

        match renderer::render_diagram(host, &settings, &req) {
            Ok(outcome) => {
                let output_path = derive_export_path(&doc.path, format);
                match host.write_project_file(&output_path, &outcome.raw_bytes) {
                    Ok(()) => {
                        self.post_to_preview(
                            host,
                            &HostToWebMessage::ExportResult {
                                ok: true,
                                format,
                                output_path: Some(output_path.clone()),
                                error: None,
                            },
                        );
                        host.show_notification(
                            NotificationLevel::Info,
                            &format!("Exported PlantUML diagram to {output_path}"),
                        );
                        Ok(())
                    }
                    Err(_) => {
                        // Fallback to OpenIDEA's native webview Save File dialog
                        // (`window.openidea.saveFile`) when `project.write` is not granted
                        // or when exporting binary PNG bytes.
                        let file_name = output_path
                            .rsplit(['/', '\\'])
                            .next()
                            .unwrap_or(&output_path)
                            .to_string();
                        self.post_to_preview(
                            host,
                            &HostToWebMessage::ExportDownload {
                                format,
                                file_name,
                                content: outcome.preview_payload,
                            },
                        );
                        Ok(())
                    }
                }
            }
            Err(failure) => {
                let err_text = match failure.degradation_hint {
                    Some(hint) => format!("{} {}", failure.message, hint),
                    None => failure.message,
                };
                self.post_to_preview(
                    host,
                    &HostToWebMessage::ExportResult {
                        ok: false,
                        format,
                        output_path: None,
                        error: Some(err_text.clone()),
                    },
                );
                host.show_notification(NotificationLevel::Error, &err_text);
                Err(err_text)
            }
        }
    }

    fn resolve_target_document(&self, host: &dyn HostBridge) -> Option<EditorDocument> {
        host.read_active_editor()
            .filter(Self::is_plantuml_document)
            .or_else(|| self.last_document.clone())
    }

    fn notify_config_updated(&self, host: &dyn HostBridge, settings: &PluginSettings) {
        self.post_to_preview(
            host,
            &HostToWebMessage::ConfigUpdated {
                render_mode: settings.render_mode,
                debounce_ms: settings.debounce_ms,
            },
        );
    }

    fn post_to_preview(&self, host: &dyn HostBridge, msg: &HostToWebMessage) {
        if let Ok(serialized) = serde_json::to_string(msg) {
            let _ = host.post_view_message(PREVIEW_VIEW_ID, &serialized);
        }
    }
}

/// Derives an export path alongside the PlantUML source file, e.g.:
/// `diagrams/auth.puml` -> `diagrams/auth.svg` / `diagrams/auth.png`.
pub fn derive_export_path(source_path: &str, format: RenderFormat) -> String {
    let ext = format.file_extension();
    if let Some(dot_idx) = source_path.rfind('.') {
        let last_sep = source_path.rfind(['/', '\\']);
        if last_sep.map(|sep| dot_idx > sep).unwrap_or(true) {
            return format!("{}.{}", &source_path[..dot_idx], ext);
        }
    }
    format!("{source_path}.{ext}")
}
