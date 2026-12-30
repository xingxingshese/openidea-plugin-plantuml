use crate::config::{PluginSettings, RenderBackendKind, RenderFormat, RenderMode};
use crate::encoding;
use crate::host::{HostBridge, HostError, HttpRequest, ProcessRequest};
use crate::sanitize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderRequest {
    pub source: String,
    pub format: RenderFormat,
    pub document_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderOutcome {
    pub format: RenderFormat,
    pub raw_bytes: Vec<u8>,
    pub preview_payload: String,
    pub backend: RenderBackendKind,
    pub elapsed_ms: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderFailure {
    pub message: String,
    pub details: Option<String>,
    pub backend: RenderBackendKind,
    pub can_switch_to_server: bool,
    pub degradation_hint: Option<String>,
}

/// Dispatches rendering according to `settings.render_mode`:
/// - `Local`: always uses `java -jar <plantumlJarPath> -t<fmt> -pipe`.
/// - `Server`: encodes source and queries `<serverUrl>/<fmt>/<encoded>`.
/// - `Auto`: prefers local JAR; if local JAR is unconfigured or execution fails, returns a
///   readable failure with `can_switch_to_server = true` so the preview UI offers one-click fallback.
pub fn render_diagram(
    host: &dyn HostBridge,
    settings: &PluginSettings,
    request: &RenderRequest,
) -> Result<RenderOutcome, RenderFailure> {
    let settings = settings.clone().normalized();
    match settings.render_mode {
        RenderMode::Local => render_local(host, &settings, request, false),
        RenderMode::Auto => render_local(host, &settings, request, true),
        RenderMode::Server => render_server(host, &settings, request),
    }
}

pub fn build_local_java_args(settings: &PluginSettings, format: RenderFormat) -> Vec<String> {
    let mut args = vec![
        "-Djava.awt.headless=true".to_string(),
        "-jar".to_string(),
        settings.plantuml_jar_path.clone(),
        format.cli_flag().to_string(),
        "-pipe".to_string(),
        "-charset".to_string(),
        "UTF-8".to_string(),
    ];

    if settings.has_dot_path() {
        args.push("-graphvizdot".to_string());
        args.push(settings.dot_path.clone());
    }

    args
}

fn render_local(
    host: &dyn HostBridge,
    settings: &PluginSettings,
    request: &RenderRequest,
    allow_server_switch: bool,
) -> Result<RenderOutcome, RenderFailure> {
    let started_at = host.now_ms();

    if !settings.has_local_jar() {
        return Err(RenderFailure {
            message: "Local PlantUML JAR path (`plantumlJarPath`) is not configured.".to_string(),
            details: Some(
                "Set `plantumlJarPath` in Settings -> PlantUML to an absolute path to your local plantuml.jar file."
                    .to_string(),
            ),
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch,
            degradation_hint: if allow_server_switch {
                Some(
                    "You can switch to PlantUML Server mode with one click, or configure an absolute `plantumlJarPath` for offline rendering."
                        .to_string(),
                )
            } else {
                Some("Configure an absolute `plantumlJarPath` or change `renderMode` from `local` to `auto`/`server`.".to_string())
            },
        });
    }

    let host_style = host.host_path_style();

    if !settings.has_trusted_local_jar(host_style) {
        return Err(RenderFailure {
            message: "Rejected relative, OS-mismatched, or untrusted `plantumlJarPath` before launching Java."
                .to_string(),
            details: Some(format!(
                "Configured `plantumlJarPath` ('{}') is not a trusted absolute path for the {} execution host. Relative paths, OS-mismatched styles (such as Windows `C:/...` on POSIX or POSIX `/...` on Windows), `..` traversal, and network shares are refused to prevent executing project-local JARs.",
                settings.plantuml_jar_path,
                host_style.label()
            )),
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch,
            degradation_hint: Some(
                "Configure an absolute local path matching your execution host OS (e.g. /usr/local/share/plantuml.jar on Linux/macOS or C:\\tools\\plantuml.jar on Windows) in Settings -> PlantUML."
                    .to_string(),
            ),
        });
    }

    if settings.has_dot_path() && !settings.has_trusted_dot_path(host_style) {
        return Err(RenderFailure {
            message: "Rejected relative, OS-mismatched, or untrusted `dotPath` before launching Java."
                .to_string(),
            details: Some(format!(
                "Configured `dotPath` ('{}') is not a trusted absolute path for the {} execution host. Relative paths, OS-mismatched styles, `..` traversal, and network shares are refused to prevent executing project-local binaries.",
                settings.dot_path,
                host_style.label()
            )),
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch,
            degradation_hint: Some(
                "Configure an absolute local path to the Graphviz `dot` executable matching your execution host OS (e.g. /usr/bin/dot or C:\\Graphviz\\bin\\dot.exe), or leave `dotPath` empty."
                    .to_string(),
            ),
        });
    }

    let proc_req = ProcessRequest {
        program: "java".to_string(),
        args: build_local_java_args(settings, request.format),
        stdin: request.source.as_bytes().to_vec(),
        timeout_ms: settings.process_timeout_ms,
    };

    let response = match host.run_process(proc_req) {
        Ok(res) => res,
        Err(err) => {
            return Err(map_local_host_error(err, allow_server_switch));
        }
    };

    let elapsed_ms = host.now_ms().saturating_sub(started_at);

    if response.exit_code != 0 {
        let stderr_clean = response.stderr.trim().to_string();
        let is_syntax_error = stderr_clean.to_ascii_lowercase().contains("syntax error")
            || response.exit_code == 200;

        let message = if is_syntax_error {
            format!("PlantUML syntax error (exit code {}).", response.exit_code)
        } else {
            format!(
                "Local `java -jar` render failed with exit code {}.",
                response.exit_code
            )
        };

        let hint = if is_syntax_error {
            Some("Check the PlantUML diagram syntax in the editor and review stderr in the log panel.".to_string())
        } else if stderr_clean.to_ascii_lowercase().contains("dot")
            || stderr_clean.to_ascii_lowercase().contains("graphviz")
        {
            Some(
                "Graphviz `dot` failed. Configure `dotPath` in PlantUML settings or switch to Server mode."
                    .to_string(),
            )
        } else if allow_server_switch {
            Some(
                "Verify Java 11+ and `plantumlJarPath`, or click 'Switch to Server Mode' to render remotely."
                    .to_string(),
            )
        } else {
            Some("Verify Java 11+ and `plantumlJarPath` in Settings -> PlantUML.".to_string())
        };

        return Err(RenderFailure {
            message,
            details: if stderr_clean.is_empty() {
                None
            } else {
                Some(stderr_clean)
            },
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch && !is_syntax_error,
            degradation_hint: hint,
        });
    }

    finalize_render_bytes(
        response.stdout,
        request.format,
        RenderBackendKind::Local,
        elapsed_ms,
        allow_server_switch,
    )
}

fn map_local_host_error(err: HostError, allow_server_switch: bool) -> RenderFailure {
    match err {
        HostError::PermissionDenied(msg) => RenderFailure {
            message: "Local Java execution permission (`process:java`) was denied.".to_string(),
            details: Some(msg),
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch,
            degradation_hint: Some(
                "Approve `process:java` under Settings -> Plugins -> Permissions, or switch to Server mode."
                    .to_string(),
            ),
        },
        HostError::Timeout(msg) => RenderFailure {
            message: "Local PlantUML process timed out.".to_string(),
            details: Some(msg),
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch,
            degradation_hint: Some(
                "Large diagrams may require a faster Graphviz installation or Server mode."
                    .to_string(),
            ),
        },
        HostError::ProcessSpawnFailed(msg) => RenderFailure {
            message: "Unable to invoke local `java` runtime for PlantUML.".to_string(),
            details: Some(msg),
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch,
            degradation_hint: if allow_server_switch {
                Some(
                    "Ensure Java is installed on PATH and `plantumlJarPath` exists, or click 'Switch to Server Mode'."
                        .to_string(),
                )
            } else {
                Some("Ensure Java is installed on PATH and `plantumlJarPath` is valid.".to_string())
            },
        },
        other => RenderFailure {
            message: "Local PlantUML rendering failed.".to_string(),
            details: Some(other.to_string()),
            backend: RenderBackendKind::Local,
            can_switch_to_server: allow_server_switch,
            degradation_hint: if allow_server_switch {
                Some("Click 'Switch to Server Mode' as a fallback.".to_string())
            } else {
                None
            },
        },
    }
}

fn render_server(
    host: &dyn HostBridge,
    settings: &PluginSettings,
    request: &RenderRequest,
) -> Result<RenderOutcome, RenderFailure> {
    let started_at = host.now_ms();

    let url = encoding::build_server_url(&settings.server_url, request.format, &request.source)
        .map_err(|err| RenderFailure {
            message: "Failed to encode PlantUML diagram for server request.".to_string(),
            details: Some(err.to_string()),
            backend: RenderBackendKind::Server,
            can_switch_to_server: false,
            degradation_hint: Some(
                "Check `serverUrl` in Settings -> PlantUML (must start with http:// or https://)."
                    .to_string(),
            ),
        })?;

    let accept_header = match request.format {
        RenderFormat::Svg => "image/svg+xml",
        RenderFormat::Png => "image/png",
    };

    let http_req = HttpRequest {
        url: url.clone(),
        timeout_ms: settings.http_timeout_ms,
        headers: vec![
            ("Accept".to_string(), accept_header.to_string()),
            (
                "User-Agent".to_string(),
                "openidea-plugin-plantuml/0.1.0".to_string(),
            ),
        ],
    };

    let response = match host.http_get(http_req) {
        Ok(res) => res,
        Err(HostError::Timeout(msg)) => {
            return Err(RenderFailure {
                message: format!(
                    "PlantUML Server request timed out after {} ms.",
                    settings.http_timeout_ms
                ),
                details: Some(msg),
                backend: RenderBackendKind::Server,
                can_switch_to_server: false,
                degradation_hint: Some(
                    "Check network connectivity, point `serverUrl` to an internal PlantUML server, or configure local `plantumlJarPath` for offline rendering."
                        .to_string(),
                ),
            });
        }
        Err(HostError::PermissionDenied(msg)) => {
            return Err(RenderFailure {
                message: "Network capability for PlantUML Server was denied.".to_string(),
                details: Some(msg),
                backend: RenderBackendKind::Server,
                can_switch_to_server: false,
                degradation_hint: Some(
                    "Approve `net:https://plantuml.com` or `net.http:setting:serverUrl` under Settings -> Plugins -> Permissions."
                        .to_string(),
                ),
            });
        }
        Err(err) => {
            return Err(RenderFailure {
                message: "Network request to PlantUML Server failed.".to_string(),
                details: Some(err.to_string()),
                backend: RenderBackendKind::Server,
                can_switch_to_server: false,
                degradation_hint: Some(
                    "Verify `serverUrl` reachability or switch `renderMode` to `local` with `plantumlJarPath`."
                        .to_string(),
                ),
            });
        }
    };

    let elapsed_ms = host.now_ms().saturating_sub(started_at);

    if response.status_code != 200 {
        let body_snippet = String::from_utf8_lossy(&response.body);
        let snippet: String = body_snippet.trim().chars().take(240).collect();
        let hint = match response.status_code {
            400 => "PlantUML Server reported a syntax or malformed diagram error. Review your diagram syntax.",
            401 | 403 => "PlantUML Server rejected the request (auth/forbidden). Verify server credentials or reverse-proxy policy.",
            404 => "PlantUML Server endpoint returned 404. Ensure `serverUrl` points to the server root (e.g. https://www.plantuml.com/plantuml).",
            414 => "Encoded diagram URL exceeded server URI length limit (HTTP 414). Switch to local `plantuml.jar` mode for large diagrams.",
            429 => "Rate limited by PlantUML Server (HTTP 429). Increase `debounceMs`, use a self-hosted server, or switch to local `plantuml.jar`.",
            500..=599 => "PlantUML Server is temporarily unavailable (HTTP 5xx). Retry shortly or switch to local `plantuml.jar` mode.",
            _ => "Unexpected non-200 HTTP response from PlantUML Server. Check `serverUrl` or switch to local rendering.",
        };

        return Err(RenderFailure {
            message: format!(
                "PlantUML Server returned HTTP {} for {}",
                response.status_code, settings.server_url
            ),
            details: if snippet.is_empty() {
                None
            } else {
                Some(snippet)
            },
            backend: RenderBackendKind::Server,
            can_switch_to_server: false,
            degradation_hint: Some(hint.to_string()),
        });
    }

    finalize_render_bytes(
        response.body,
        request.format,
        RenderBackendKind::Server,
        elapsed_ms,
        false,
    )
}

fn finalize_render_bytes(
    bytes: Vec<u8>,
    format: RenderFormat,
    backend: RenderBackendKind,
    elapsed_ms: u64,
    allow_server_switch: bool,
) -> Result<RenderOutcome, RenderFailure> {
    if bytes.is_empty() {
        return Err(RenderFailure {
            message: "Renderer returned an empty response body.".to_string(),
            details: None,
            backend,
            can_switch_to_server: allow_server_switch,
            degradation_hint: Some(
                "Ensure the document contains a valid `@startuml ... @enduml` block.".to_string(),
            ),
        });
    }

    match format {
        RenderFormat::Svg => {
            let raw_text = String::from_utf8(bytes).map_err(|e| RenderFailure {
                message: "SVG output was not valid UTF-8.".to_string(),
                details: Some(e.to_string()),
                backend,
                can_switch_to_server: allow_server_switch,
                degradation_hint: None,
            })?;

            let sanitized = sanitize::sanitize_svg(&raw_text).map_err(|e| RenderFailure {
                message: "SVG output failed safety validation.".to_string(),
                details: Some(e.to_string()),
                backend,
                can_switch_to_server: allow_server_switch,
                degradation_hint: Some(
                    "The backend did not return a valid SVG document. Inspect logs for backend diagnostics."
                        .to_string(),
                ),
            })?;

            let mut warnings = Vec::new();
            if sanitized.removed_elements > 0 || sanitized.removed_attributes > 0 {
                warnings.push(format!(
                    "SVG sanitizer stripped {} unsafe element(s) and {} unsafe attribute(s) before preview injection.",
                    sanitized.removed_elements, sanitized.removed_attributes
                ));
            }

            let clean_bytes = sanitized.svg.as_bytes().to_vec();
            Ok(RenderOutcome {
                format,
                raw_bytes: clean_bytes,
                preview_payload: sanitized.svg,
                backend,
                elapsed_ms,
                warnings,
            })
        }
        RenderFormat::Png => {
            let png_magic: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            let mut warnings = Vec::new();
            if bytes.len() < 8 || bytes[..8] != png_magic {
                warnings.push("PNG output did not start with standard PNG header bytes.".to_string());
            }
            let preview_payload = encoding::encode_standard_base64(&bytes);
            Ok(RenderOutcome {
                format,
                raw_bytes: bytes,
                preview_payload,
                backend,
                elapsed_ms,
                warnings,
            })
        }
    }
}
