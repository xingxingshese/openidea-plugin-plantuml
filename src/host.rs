use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use serde_json::Value;

use crate::config::{HostPathStyle, PluginSettings};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorDocument {
    pub path: String,
    pub language_id: String,
    pub content: String,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRequest {
    pub program: String,
    pub args: Vec<String>,
    pub stdin: Vec<u8>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessResponse {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub url: String,
    pub timeout_ms: u64,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status_code: u16,
    pub body: Vec<u8>,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    PermissionDenied(String),
    Timeout(String),
    ProcessSpawnFailed(String),
    NetworkError(String),
    IoError(String),
    InvalidArgument(String),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PermissionDenied(msg) => write!(f, "Permission denied: {msg}"),
            Self::Timeout(msg) => write!(f, "Operation timed out: {msg}"),
            Self::ProcessSpawnFailed(msg) => write!(f, "Process spawn failed: {msg}"),
            Self::NetworkError(msg) => write!(f, "Network error: {msg}"),
            Self::IoError(msg) => write!(f, "I/O error: {msg}"),
            Self::InvalidArgument(msg) => write!(f, "Invalid argument: {msg}"),
        }
    }
}

impl std::error::Error for HostError {}

/// Abstraction over OpenIDEA WIT host imports (`openidea:plugin@^1.27`).
///
/// Decoupling the host boundary allows deterministic `cargo test` execution with `MockHost`
/// while compiling cleanly against the `openidea-plugin` SDK for `wasm32-wasip2`.
pub trait HostBridge {
    fn read_settings(&self) -> Result<PluginSettings, HostError>;
    fn write_setting(&self, key: &str, value: Value) -> Result<(), HostError>;
    fn read_active_editor(&self) -> Option<EditorDocument>;
    fn write_project_file(&self, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    fn run_process(&self, request: ProcessRequest) -> Result<ProcessResponse, HostError>;
    fn http_get(&self, request: HttpRequest) -> Result<HttpResponse, HostError>;
    fn post_view_message(&self, view_id: &str, payload: &str) -> Result<(), HostError>;
    fn show_notification(&self, level: NotificationLevel, message: &str);
    fn now_ms(&self) -> u64;
    fn host_path_style(&self) -> HostPathStyle;
}

/// Deterministic in-memory mock host for unit and integration testing without OpenIDEA runtime.
#[derive(Debug)]
pub struct MockHost {
    settings: RefCell<PluginSettings>,
    active_editor: RefCell<Option<EditorDocument>>,
    now: RefCell<u64>,
    host_path_style: RefCell<HostPathStyle>,
    process_queue: RefCell<VecDeque<Result<ProcessResponse, HostError>>>,
    http_queue: RefCell<VecDeque<Result<HttpResponse, HostError>>>,
    process_calls: RefCell<Vec<ProcessRequest>>,
    http_calls: RefCell<Vec<HttpRequest>>,
    written_files: RefCell<HashMap<String, Vec<u8>>>,
    view_messages: RefCell<Vec<(String, String)>>,
    notifications: RefCell<Vec<(NotificationLevel, String)>>,
}

impl Default for MockHost {
    fn default() -> Self {
        Self {
            settings: RefCell::new(PluginSettings::default()),
            active_editor: RefCell::new(None),
            now: RefCell::new(0),
            host_path_style: RefCell::new(HostPathStyle::Posix),
            process_queue: RefCell::new(VecDeque::new()),
            http_queue: RefCell::new(VecDeque::new()),
            process_calls: RefCell::new(Vec::new()),
            http_calls: RefCell::new(Vec::new()),
            written_files: RefCell::new(HashMap::new()),
            view_messages: RefCell::new(Vec::new()),
            notifications: RefCell::new(Vec::new()),
        }
    }
}

impl MockHost {
    pub fn new(settings: PluginSettings) -> Self {
        Self {
            settings: RefCell::new(settings),
            ..Self::default()
        }
    }

    pub fn set_host_path_style(&self, style: HostPathStyle) {
        *self.host_path_style.borrow_mut() = style;
    }

    pub fn set_settings(&self, settings: PluginSettings) {
        *self.settings.borrow_mut() = settings;
    }

    pub fn current_settings(&self) -> PluginSettings {
        self.settings.borrow().clone()
    }

    pub fn set_active_editor(&self, doc: Option<EditorDocument>) {
        *self.active_editor.borrow_mut() = doc;
    }

    pub fn set_now_ms(&self, now_ms: u64) {
        *self.now.borrow_mut() = now_ms;
    }

    pub fn advance_ms(&self, delta: u64) -> u64 {
        let mut now = self.now.borrow_mut();
        *now += delta;
        *now
    }

    pub fn push_process_result(&self, res: Result<ProcessResponse, HostError>) {
        self.process_queue.borrow_mut().push_back(res);
    }

    pub fn push_http_result(&self, res: Result<HttpResponse, HostError>) {
        self.http_queue.borrow_mut().push_back(res);
    }

    pub fn recorded_process_calls(&self) -> Vec<ProcessRequest> {
        self.process_calls.borrow().clone()
    }

    pub fn recorded_http_calls(&self) -> Vec<HttpRequest> {
        self.http_calls.borrow().clone()
    }

    pub fn recorded_view_messages(&self) -> Vec<(String, String)> {
        self.view_messages.borrow().clone()
    }

    pub fn clear_view_messages(&self) {
        self.view_messages.borrow_mut().clear();
    }

    pub fn recorded_notifications(&self) -> Vec<(NotificationLevel, String)> {
        self.notifications.borrow().clone()
    }

    pub fn written_file(&self, path: &str) -> Option<Vec<u8>> {
        self.written_files.borrow().get(path).cloned()
    }
}

impl HostBridge for MockHost {
    fn read_settings(&self) -> Result<PluginSettings, HostError> {
        Ok(self.settings.borrow().clone().normalized())
    }

    fn write_setting(&self, key: &str, value: Value) -> Result<(), HostError> {
        let mut current = serde_json::to_value(&*self.settings.borrow())
            .map_err(|e| HostError::InvalidArgument(e.to_string()))?;
        if let Some(obj) = current.as_object_mut() {
            obj.insert(key.to_string(), value);
        }
        let updated: PluginSettings = serde_json::from_value(current)
            .map_err(|e| HostError::InvalidArgument(e.to_string()))?;
        *self.settings.borrow_mut() = updated.normalized();
        Ok(())
    }

    fn read_active_editor(&self) -> Option<EditorDocument> {
        self.active_editor.borrow().clone()
    }

    fn write_project_file(&self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.written_files
            .borrow_mut()
            .insert(path.to_string(), bytes.to_vec());
        Ok(())
    }

    fn run_process(&self, request: ProcessRequest) -> Result<ProcessResponse, HostError> {
        self.process_calls.borrow_mut().push(request);
        self.process_queue
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| {
                Err(HostError::ProcessSpawnFailed(
                    "No mocked process response queued".to_string(),
                ))
            })
    }

    fn http_get(&self, request: HttpRequest) -> Result<HttpResponse, HostError> {
        self.http_calls.borrow_mut().push(request);
        self.http_queue
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| {
                Err(HostError::NetworkError(
                    "No mocked HTTP response queued".to_string(),
                ))
            })
    }

    fn post_view_message(&self, view_id: &str, payload: &str) -> Result<(), HostError> {
        self.view_messages
            .borrow_mut()
            .push((view_id.to_string(), payload.to_string()));
        Ok(())
    }

    fn show_notification(&self, level: NotificationLevel, message: &str) {
        self.notifications
            .borrow_mut()
            .push((level, message.to_string()));
    }

    fn now_ms(&self) -> u64 {
        *self.now.borrow()
    }

    fn host_path_style(&self) -> HostPathStyle {
        *self.host_path_style.borrow()
    }
}
