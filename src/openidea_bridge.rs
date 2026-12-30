//! Real OpenIDEA WASM Component (`wasm32-wasip2`) adapter binding `PlantUmlPlugin`
//! to `openidea_plugin::{Plugin, Views, Providers, SyntaxProvider}`.

use std::time::{SystemTime, UNIX_EPOCH};

use openidea_plugin::host as sdk_host;
use openidea_plugin::providers::{
    CompletionItem as SdkCompletionItem, CompletionKind as SdkCompletionKind,
    Document as SdkProviderDocument, Providers,
};
use openidea_plugin::syntax::{Fold, SyntaxProvider, Token};
use openidea_plugin::views::{Body, View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    Context, Error as SdkError, Event, EventKind, HttpRequest as SdkHttpRequest, Invocation,
    NotificationLevel as SdkNotificationLevel, Plugin, Position, register_plugin,
};
use serde_json::Value;

use crate::completion::CompletionKind;
use crate::config::{HostPathStyle, PluginSettings, RenderMode};
use crate::host::{
    EditorDocument, HostBridge, HostError, HttpRequest, HttpResponse, NotificationLevel,
    ProcessRequest, ProcessResponse,
};
use crate::{PREVIEW_VIEW_ID, PlantUmlPlugin};

const STORAGE_RENDER_MODE_OVERRIDE: &str = "override.renderMode";
const DEBOUNCE_TIMER_ID: &str = "plantuml-debounce";
const PLANTUML_GLOBS: &[&str] = &["**/*.puml", "**/*.plantuml", "**/*.iuml", "**/*.wsd"];

/// Bridges our testable `HostBridge` trait directly to OpenIDEA's WIT host imports.
pub struct OpenIdeaHost<'a> {
    ctx: &'a Invocation<'a>,
}

impl<'a> OpenIdeaHost<'a> {
    pub fn new(ctx: &'a Invocation<'a>) -> Self {
        Self { ctx }
    }

    fn map_sdk_error(err: SdkError) -> HostError {
        match err {
            SdkError::Denied(cap) => HostError::PermissionDenied(cap),
            SdkError::Cancelled => HostError::Timeout("Operation cancelled or timed out".to_string()),
            SdkError::NotFound(msg) => HostError::IoError(msg),
            SdkError::Invalid(msg) => HostError::InvalidArgument(msg),
            SdkError::Stale => HostError::IoError("Document or file changed concurrently".to_string()),
            SdkError::Failed(msg) => {
                let lower = msg.to_ascii_lowercase();
                if lower.contains("timed out") || lower.contains("timeout") {
                    HostError::Timeout(msg)
                } else {
                    HostError::NetworkError(msg)
                }
            }
        }
    }

    fn run_local_png_via_plugin_dir(
        &self,
        request: &ProcessRequest,
    ) -> Result<ProcessResponse, HostError> {
        let plugin_dir = sdk_host::fs::plugin_dir().map_err(Self::map_sdk_error)?;
        let sep = if plugin_dir.contains('\\') { '\\' } else { '/' };
        let base = plugin_dir.trim_end_matches(['/', '\\']);
        let input_path = format!("{base}{sep}export.puml");
        let output_path = format!("{base}{sep}export.png");

        let source_text = String::from_utf8_lossy(&request.stdin);
        sdk_host::fs::write_file(&input_path, &source_text).map_err(Self::map_sdk_error)?;

        // Replace `-pipe` with `-o <plugin_dir> <input_path>` so PlantUML writes raw PNG bytes
        // directly to the plugin's private directory without UTF-8 stdout corruption.
        let mut file_args = Vec::with_capacity(request.args.len() + 3);
        for arg in &request.args {
            if arg != "-pipe" {
                file_args.push(arg.clone());
            }
        }
        file_args.push("-o".to_string());
        file_args.push(base.to_string());
        file_args.push(input_path);

        let output = match self.ctx.project() {
            Some(project) => project.run_process(&request.program, &file_args, None),
            None => sdk_host::run_process(&request.program, &file_args, None),
        }
        .map_err(|e| match e {
            SdkError::Denied(c) => HostError::PermissionDenied(c),
            SdkError::Cancelled => HostError::Timeout("Local java process timed out".to_string()),
            other => HostError::ProcessSpawnFailed(other.to_string()),
        })?;

        let exit_code = output.status.unwrap_or(-1);
        if exit_code != 0 {
            return Ok(ProcessResponse {
                exit_code,
                stdout: Vec::new(),
                stderr: output.stderr,
            });
        }

        let png_bytes = sdk_host::fs::read_bytes(&output_path).map_err(Self::map_sdk_error)?;
        Ok(ProcessResponse {
            exit_code: 0,
            stdout: png_bytes,
            stderr: output.stderr,
        })
    }
}

impl HostBridge for OpenIdeaHost<'_> {
    fn read_settings(&self) -> Result<PluginSettings, HostError> {
        let mut settings = PluginSettings::default();

        if let Some(mode_str) = sdk_host::setting_string("renderMode") {
            settings.render_mode = parse_render_mode(&mode_str);
        }
        if let Ok(Some(override_mode)) = sdk_host::storage::get(STORAGE_RENDER_MODE_OVERRIDE) {
            settings.render_mode = parse_render_mode(&override_mode);
        }
        if let Some(jar) = sdk_host::setting_string("plantumlJarPath") {
            settings.plantuml_jar_path = jar;
        }
        if let Some(dot) = sdk_host::setting_string("dotPath") {
            settings.dot_path = dot;
        }
        if let Some(url) = sdk_host::setting_string("serverUrl") {
            settings.server_url = url;
        }
        if let Some(debounce) = sdk_host::setting_number("debounceMs")
            && debounce.is_finite()
            && debounce >= 0.0
        {
            settings.debounce_ms = debounce as u64;
        }

        Ok(settings.normalized())
    }

    fn write_setting(&self, key: &str, value: Value) -> Result<(), HostError> {
        if key == "renderMode" {
            let mode_str = value.as_str().unwrap_or("server");
            sdk_host::storage::set(STORAGE_RENDER_MODE_OVERRIDE, mode_str)
                .map_err(Self::map_sdk_error)?;
            return Ok(());
        }
        let serialized = serde_json::to_string(&value)
            .map_err(|e| HostError::InvalidArgument(e.to_string()))?;
        sdk_host::storage::set(&format!("override.{key}"), &serialized)
            .map_err(Self::map_sdk_error)
    }

    fn read_active_editor(&self) -> Option<EditorDocument> {
        if let Some(editor) = self.ctx.editor()
            && let Ok(doc) = editor.document()
        {
            return Some(EditorDocument {
                path: editor.path(),
                language_id: editor.language(),
                content: doc.text,
                version: doc.version,
            });
        }

        if let Some(project) = self.ctx.project()
            && let Ok(open) = sdk_host::open_editors()
        {
            for ed in open {
                let candidate = EditorDocument {
                    path: ed.path.clone(),
                    language_id: ed.language.clone(),
                    content: String::new(),
                    version: 0,
                };
                if PlantUmlPlugin::is_plantuml_document(&candidate)
                    && let Ok(doc) = project.document(&ed.path)
                {
                    return Some(EditorDocument {
                        path: ed.path,
                        language_id: ed.language,
                        content: doc.text,
                        version: doc.version,
                    });
                }
            }
        }
        None
    }

    fn write_project_file(&self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        if let Ok(text) = std::str::from_utf8(bytes) {
            if let Some(project) = self.ctx.project().or_else(|| sdk_host::project_of(path)) {
                return project
                    .write_file(path, text)
                    .map_err(Self::map_sdk_error);
            }
        }

        // Binary files (PNG) cannot be written through text-only `Project::write_file`;
        // write into the plugin's private dir or surface `InvalidArgument` so the caller
        // falls back to `window.openidea.saveFile` in `web/preview.html`.
        Err(HostError::InvalidArgument(
            "Binary file writes use the preview native Save dialog (`window.openidea.saveFile`)."
                .to_string(),
        ))
    }

    fn run_process(&self, request: ProcessRequest) -> Result<ProcessResponse, HostError> {
        let is_png = request.args.iter().any(|a| a == "-tpng");
        if is_png {
            return self.run_local_png_via_plugin_dir(&request);
        }

        let stdin_str = String::from_utf8_lossy(&request.stdin).into_owned();
        let output = match self.ctx.project() {
            Some(project) => project.run_process(&request.program, &request.args, Some(&stdin_str)),
            None => sdk_host::run_process(&request.program, &request.args, Some(&stdin_str)),
        }
        .map_err(|e| match e {
            SdkError::Denied(c) => HostError::PermissionDenied(c),
            SdkError::Cancelled => HostError::Timeout("Local java process timed out".to_string()),
            other => HostError::ProcessSpawnFailed(other.to_string()),
        })?;

        Ok(ProcessResponse {
            exit_code: output.status.unwrap_or(-1),
            stdout: output.stdout.into_bytes(),
            stderr: output.stderr,
        })
    }

    fn http_get(&self, request: HttpRequest) -> Result<HttpResponse, HostError> {
        let mut sdk_req = SdkHttpRequest::get(&request.url);
        sdk_req.headers = request.headers;
        sdk_req.timeout_ms = Some(request.timeout_ms.min(u32::MAX as u64) as u32);

        let resp = sdk_host::fetch(&sdk_req).map_err(Self::map_sdk_error)?;
        let content_type = resp
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.clone());

        Ok(HttpResponse {
            status_code: resp.status,
            body: resp.body,
            content_type,
        })
    }

    fn post_view_message(&self, view_id: &str, payload: &str) -> Result<(), HostError> {
        sdk_host::post_view_message(view_id, payload).map_err(Self::map_sdk_error)
    }

    fn show_notification(&self, level: NotificationLevel, message: &str) {
        let sdk_level = match level {
            NotificationLevel::Info => SdkNotificationLevel::Info,
            NotificationLevel::Warning => SdkNotificationLevel::Warning,
            NotificationLevel::Error => SdkNotificationLevel::Error,
        };
        sdk_host::notify(sdk_level, "PlantUML", message);
    }

    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn host_path_style(&self) -> HostPathStyle {
        // Prefer the active project's absolute root because `project.run_process("java", ...)`
        // executes on that project's machine (including remote SSH hosts).
        if let Some(project) = self.ctx.project()
            && let Ok(root) = project.root()
        {
            let style = HostPathStyle::detect_from_absolute_path(&root);
            if style != HostPathStyle::Unknown {
                return style;
            }
        }

        if let Ok(projects) = sdk_host::projects() {
            for project in projects {
                if let Ok(root) = project.root() {
                    let style = HostPathStyle::detect_from_absolute_path(&root);
                    if style != HostPathStyle::Unknown {
                        return style;
                    }
                }
            }
        }

        if let Ok(plugin_dir) = sdk_host::fs::plugin_dir() {
            let style = HostPathStyle::detect_from_absolute_path(&plugin_dir);
            if style != HostPathStyle::Unknown {
                return style;
            }
        }

        HostPathStyle::Unknown
    }
}

fn parse_render_mode(value: &str) -> RenderMode {
    match value.trim().to_ascii_lowercase().as_str() {
        "local" => RenderMode::Local,
        "server" => RenderMode::Server,
        _ => RenderMode::Auto,
    }
}

/// Top-level OpenIDEA WASM Component plugin exported via `register_plugin!`.
#[derive(Default)]
pub struct OpenIdeaPlantUml {
    core: PlantUmlPlugin,
}

impl OpenIdeaPlantUml {
    fn schedule_debounce(&self, host: &OpenIdeaHost<'_>) {
        let debounce_ms = host
            .read_settings()
            .map(|s| s.debounce_ms)
            .unwrap_or(crate::config::DEFAULT_DEBOUNCE_MS);
        let _ = sdk_host::schedule(DEBOUNCE_TIMER_ID, debounce_ms.min(u32::MAX as u64) as u32);
    }

    /// Resolves a path's actual editor language (never fabricating `"plantuml"`) and returns
    /// `Some(EditorDocument)` only if the file has a supported PlantUML extension or its open
    /// editor reports language `"plantuml"`. Non-diagram files are rejected BEFORE reading their
    /// content from the project or editor.
    fn read_plantuml_path_document(ctx: &Invocation<'_>, path: &str) -> Option<EditorDocument> {
        let actual_language = Self::detect_open_editor_language(ctx, path);
        let is_plantuml = actual_language
            .as_deref()
            .is_some_and(|lang| lang.eq_ignore_ascii_case("plantuml"))
            || PlantUmlPlugin::is_plantuml_path(path);

        if !is_plantuml {
            return None;
        }

        if let Some(editor) = ctx.editor()
            && Self::paths_match(&editor.path(), path)
            && let Ok(doc) = editor.document()
        {
            return Some(EditorDocument {
                path: editor.path(),
                language_id: editor.language(),
                content: doc.text,
                version: doc.version,
            });
        }

        let project = ctx.project().or_else(|| sdk_host::project_of(path))?;
        let doc = project.document(path).ok().or_else(|| {
            project.read_file(path).ok().map(|text| openidea_plugin::Document {
                version: 0,
                text,
            })
        })?;
        Some(EditorDocument {
            path: path.to_string(),
            language_id: actual_language.unwrap_or_default(),
            content: doc.text,
            version: doc.version,
        })
    }

    fn detect_open_editor_language(ctx: &Invocation<'_>, path: &str) -> Option<String> {
        if let Some(editor) = ctx.editor()
            && Self::paths_match(&editor.path(), path)
        {
            return Some(editor.language());
        }
        if let Ok(open) = sdk_host::open_editors() {
            for ed in open {
                if Self::paths_match(&ed.path, path) {
                    return Some(ed.language);
                }
            }
        }
        None
    }

    fn paths_match(a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        let norm_a = a.replace('\\', "/");
        let norm_b = b.replace('\\', "/");
        if cfg!(windows) {
            norm_a.eq_ignore_ascii_case(&norm_b)
        } else {
            norm_a == norm_b
        }
    }
}

impl Plugin for OpenIdeaPlantUml {
    fn activate(&mut self, _ctx: &Context) -> Result<(), SdkError> {
        let _ = sdk_host::subscribe_paths("document-changed", PLANTUML_GLOBS);
        let _ = sdk_host::subscribe_paths("file-opened", PLANTUML_GLOBS);
        let _ = sdk_host::subscribe_paths("file-saved", PLANTUML_GLOBS);
        let _ = sdk_host::subscribe(EventKind::EditorFocused);
        let _ = sdk_host::subscribe(EventKind::SettingsChanged);
        Ok(())
    }

    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, SdkError> {
        let host = OpenIdeaHost::new(ctx);
        if id == crate::CMD_OPEN_PREVIEW {
            let _ = sdk_host::reveal_view(PREVIEW_VIEW_ID);
        }
        self.core
            .execute_command(&host, id)
            .map(|()| None)
            .map_err(SdkError::Failed)
    }

    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        let host = OpenIdeaHost::new(ctx);
        for event in events {
            match event {
                Event::DocumentChanged(dc) => {
                    let full_path = match &dc.project {
                        Some(root) if !dc.path.starts_with('/') && !dc.path.contains(':') => {
                            let sep = if root.contains('\\') { '\\' } else { '/' };
                            format!("{}{}{}", root.trim_end_matches(['/', '\\']), sep, dc.path)
                        }
                        _ => dc.path.clone(),
                    };
                    if let Some(doc) = Self::read_plantuml_path_document(ctx, &full_path)
                        && self.core.on_document_changed(&host, doc).is_some()
                    {
                        self.schedule_debounce(&host);
                    }
                }
                Event::Timer(id) if id == DEBOUNCE_TIMER_ID => {
                    let _ = self.core.tick(&host);
                }
                Event::FileOpened(path) | Event::FileSaved(path) => {
                    if let Some(doc) = Self::read_plantuml_path_document(ctx, path) {
                        let _ = self.core.render_immediately(&host, doc);
                    }
                }
                Event::EditorFocused(Some(path)) => {
                    if let Some(doc) = Self::read_plantuml_path_document(ctx, path) {
                        let _ = self.core.render_immediately(&host, doc);
                    }
                }
                Event::Other { kind, data } if kind == "settings-changed" => {
                    // If user explicitly updated renderMode in Settings, drop session override.
                    if data.contains("renderMode") {
                        let _ = sdk_host::storage::delete(STORAGE_RENDER_MODE_OVERRIDE);
                    }
                    self.core.on_settings_changed(&host);
                }
                _ => {}
            }
        }
    }
}

impl Views for OpenIdeaPlantUml {
    fn render(
        &mut self,
        _view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, SdkError> {
        Ok(View::new(Body::Message(
            "PlantUML Preview uses web/preview.html.".to_string(),
        )))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), SdkError> {
        let ViewEvent::Message(raw_json) = event else {
            return Ok(());
        };
        if raw_json.contains("\"open-settings\"") {
            let _ = sdk_host::open_settings(None);
            return Ok(());
        }

        let host = OpenIdeaHost::new(ctx);
        let had_pending_before = self.core.has_pending_render();
        self.core
            .on_view_message(&host, view, &raw_json)
            .map_err(SdkError::Failed)?;

        if self.core.has_pending_render() && !had_pending_before {
            self.schedule_debounce(&host);
        } else if self.core.has_pending_render() {
            // Re-arm timer on every subsequent document change pushed from preview.html.
            self.schedule_debounce(&host);
        }
        Ok(())
    }
}

impl Providers for OpenIdeaPlantUml {
    fn completion(
        &mut self,
        doc: &SdkProviderDocument,
        at: Position,
        _trigger: Option<&str>,
    ) -> Vec<SdkCompletionItem> {
        self.core
            .on_complete(&doc.text, at.line as usize, at.character as usize)
            .into_iter()
            .map(|item| {
                let kind = match item.kind {
                    CompletionKind::Keyword => SdkCompletionKind::Keyword,
                    CompletionKind::Snippet => SdkCompletionKind::Snippet,
                    CompletionKind::Theme => SdkCompletionKind::Value,
                    CompletionKind::Directive => SdkCompletionKind::Keyword,
                };
                let is_snippet = item.insert_text.contains("$0") || item.insert_text.contains("${");
                let mut out = SdkCompletionItem::new(&item.label, kind);
                out.detail = Some(item.detail);
                out.insert_text = item.insert_text;
                out.snippet = is_snippet;
                out
            })
            .collect()
    }
}

impl SyntaxProvider for OpenIdeaPlantUml {
    fn highlights(&mut self, _language: &str, text: &str) -> Vec<Token> {
        crate::syntax::lex_highlights(text)
    }

    fn folding(&mut self, _language: &str, text: &str) -> Vec<Fold> {
        crate::syntax::compute_folds(text)
    }
}

register_plugin!(OpenIdeaPlantUml, providers, views, syntax);
