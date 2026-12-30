use openidea_plugin_plantuml::config::{
    HostPathStyle, PluginSettings, RenderBackendKind, RenderFormat, RenderMode,
};
use openidea_plugin_plantuml::host::{
    EditorDocument, HostError, HttpResponse, MockHost, ProcessResponse,
};
use openidea_plugin_plantuml::protocol::HostToWebMessage;
use openidea_plugin_plantuml::renderer::RenderOutcome;
use openidea_plugin_plantuml::{
    derive_export_path, PlantUmlPlugin, CMD_EXPORT_PNG, CMD_EXPORT_SVG, PREVIEW_VIEW_ID,
};

fn sample_doc(version: u64, content: &str) -> EditorDocument {
    EditorDocument {
        path: "diagrams/auth.puml".to_string(),
        language_id: "plantuml".to_string(),
        content: content.to_string(),
        version,
    }
}

fn parse_view_messages(host: &MockHost) -> Vec<HostToWebMessage> {
    host.recorded_view_messages()
        .into_iter()
        .filter(|(view_id, _)| view_id == PREVIEW_VIEW_ID)
        .map(|(_, payload)| {
            serde_json::from_str::<HostToWebMessage>(&payload)
                .expect("view message should deserialize cleanly")
        })
        .collect()
}

#[test]
fn debounces_rapid_edits_and_cancels_out_of_order_renders() {
    let settings = PluginSettings {
        render_mode: RenderMode::Local,
        plantuml_jar_path: "/opt/plantuml.jar".to_string(),
        debounce_ms: 300,
        ..PluginSettings::default()
    };
    let host = MockHost::new(settings);
    let mut plugin = PlantUmlPlugin::new();

    host.set_now_ms(1_000);
    let g1 = plugin
        .on_document_changed(&host, sample_doc(1, "@startuml\nA -> B\n@enduml"))
        .expect("plantuml change should schedule");
    assert_eq!(g1, 1);

    // Advance 200ms (< 300ms debounce): must NOT render yet.
    host.advance_ms(200);
    assert_eq!(plugin.tick(&host), None);
    assert!(host.recorded_process_calls().is_empty());

    // Second edit arrives at t=1200 -> bumps generation to 2 and resets timer to t=1500.
    let g2 = plugin
        .on_document_changed(&host, sample_doc(2, "@startuml\nA -> C\n@enduml"))
        .expect("second change should schedule");
    assert_eq!(g2, 2);

    // Simulate an out-of-order async result arriving late for generation 1: must be dropped!
    let stale_applied = plugin.apply_render_completion(
        &host,
        g1,
        "diagrams/auth.puml",
        Ok(RenderOutcome {
            format: RenderFormat::Svg,
            raw_bytes: b"<svg>stale</svg>".to_vec(),
            preview_payload: "<svg>stale</svg>".to_string(),
            backend: RenderBackendKind::Local,
            elapsed_ms: 12,
            warnings: vec![],
        }),
    );
    assert!(!stale_applied, "stale generation 1 must be ignored");
    assert!(host.recorded_view_messages().is_empty());

    // At t=1499 still debouncing; at t=1500 renders ONLY generation 2.
    host.set_now_ms(1_499);
    assert_eq!(plugin.tick(&host), None);

    host.push_process_result(Ok(ProcessResponse {
        exit_code: 0,
        stdout: b"<svg><text>A -> C</text></svg>".to_vec(),
        stderr: String::new(),
    }));
    host.set_now_ms(1_500);
    assert_eq!(plugin.tick(&host), Some(2));

    let calls = host.recorded_process_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "java");
    assert_eq!(calls[0].stdin, b"@startuml\nA -> C\n@enduml");

    let messages = parse_view_messages(&host);
    assert!(messages.iter().any(|m| matches!(
        m,
        HostToWebMessage::RenderResult { request_id: 2, content, .. } if content.contains("A -> C")
    )));
}

#[test]
fn local_backend_passes_dot_path_and_sanitizes_svg_before_injection() {
    let settings = PluginSettings {
        render_mode: RenderMode::Local,
        plantuml_jar_path: "C:\\tools\\plantuml.jar".to_string(),
        dot_path: "C:\\Graphviz\\bin\\dot.exe".to_string(),
        ..PluginSettings::default()
    };
    let host = MockHost::new(settings);
    host.set_host_path_style(HostPathStyle::Windows);
    let mut plugin = PlantUmlPlugin::new();

    let unsafe_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" onload="evil()">
        <script>alert('xss')</script>
        <g onclick="steal()"><rect width="40" height="20"/></g>
        <a xlink:href="javascript:alert(1)"><text>Bad</text></a>
    </svg>"#;

    host.push_process_result(Ok(ProcessResponse {
        exit_code: 0,
        stdout: unsafe_svg.as_bytes().to_vec(),
        stderr: String::new(),
    }));

    plugin.render_immediately(&host, sample_doc(1, "@startuml\nAlice -> Bob\n@enduml"));

    let calls = host.recorded_process_calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].args.contains(&"-jar".to_string()));
    assert!(calls[0].args.contains(&"C:\\tools\\plantuml.jar".to_string()));
    assert!(calls[0].args.contains(&"-tsvg".to_string()));
    assert!(calls[0].args.contains(&"-pipe".to_string()));
    assert!(calls[0].args.contains(&"-graphvizdot".to_string()));
    assert!(calls[0].args.contains(&"C:\\Graphviz\\bin\\dot.exe".to_string()));

    let messages = parse_view_messages(&host);
    let render_res = messages
        .into_iter()
        .find_map(|m| match m {
            HostToWebMessage::RenderResult {
                content, warnings, ..
            } => Some((content, warnings)),
            _ => None,
        })
        .expect("RenderResult should be posted");

    assert!(!render_res.0.contains("<script"));
    assert!(!render_res.0.contains("onload"));
    assert!(!render_res.0.contains("onclick"));
    assert!(!render_res.0.contains("javascript:"));
    assert!(render_res.0.contains("<rect width=\"40\" height=\"20\"/>"));
    assert!(
        !render_res.1.is_empty(),
        "sanitizer warning should be included in warnings"
    );
}

#[test]
fn auto_mode_prompts_and_supports_one_click_switch_to_server_mode() {
    let settings = PluginSettings {
        render_mode: RenderMode::Auto,
        plantuml_jar_path: String::new(),
        server_url: "https://www.plantuml.com/plantuml".to_string(),
        ..PluginSettings::default()
    };
    let host = MockHost::new(settings);
    let doc = sample_doc(1, "@startuml\nBob -> Alice : hi\n@enduml");
    host.set_active_editor(Some(doc.clone()));
    let mut plugin = PlantUmlPlugin::new();

    // 1. Initial render in Auto mode without plantumlJarPath fails gracefully with switch CTA.
    plugin.render_immediately(&host, doc);
    let msgs = parse_view_messages(&host);
    assert!(msgs.iter().any(|m| matches!(
        m,
        HostToWebMessage::RenderError {
            can_switch_to_server: true,
            backend: RenderBackendKind::Local,
            ..
        }
    )));

    // 2. User clicks "Switch to Server Mode" in web/preview.html.
    host.clear_view_messages();
    host.push_http_result(Ok(HttpResponse {
        status_code: 200,
        body: b"<svg><text>Server OK</text></svg>".to_vec(),
        content_type: Some("image/svg+xml".to_string()),
    }));

    plugin
        .on_view_message(&host, PREVIEW_VIEW_ID, r#"{"type":"switch-to-server"}"#)
        .expect("switch-to-server message should succeed");

    assert_eq!(host.current_settings().render_mode, RenderMode::Server);
    let http_calls = host.recorded_http_calls();
    assert_eq!(http_calls.len(), 1);
    assert!(http_calls[0]
        .url
        .starts_with("https://www.plantuml.com/plantuml/svg/"));

    let after_msgs = parse_view_messages(&host);
    assert!(after_msgs.iter().any(|m| matches!(
        m,
        HostToWebMessage::RenderResult {
            backend: RenderBackendKind::Server,
            content,
            ..
        } if content.contains("Server OK")
    )));
}

#[test]
fn server_mode_reports_explicit_degradation_on_timeout_and_non_200() {
    let settings = PluginSettings {
        render_mode: RenderMode::Server,
        server_url: "https://plantuml.internal/plantuml".to_string(),
        ..PluginSettings::default()
    };
    let host = MockHost::new(settings);
    host.set_host_path_style(HostPathStyle::Windows);
    let mut plugin = PlantUmlPlugin::new();

    // Timeout case
    host.push_http_result(Err(HostError::Timeout("connect timed out".to_string())));
    plugin.render_immediately(&host, sample_doc(1, "@startuml\nA -> B\n@enduml"));
    let timeout_msgs = parse_view_messages(&host);
    assert!(timeout_msgs.iter().any(|m| matches!(
        m,
        HostToWebMessage::RenderError {
            message,
            degradation_hint: Some(hint),
            ..
        } if message.contains("timed out") && hint.contains("plantumlJarPath")
    )));

    // HTTP 414 URI Too Long case
    host.clear_view_messages();
    host.push_http_result(Ok(HttpResponse {
        status_code: 414,
        body: b"Request-URI Too Long".to_vec(),
        content_type: Some("text/plain".to_string()),
    }));
    plugin.render_immediately(&host, sample_doc(2, "@startuml\nA -> B\n@enduml"));
    let status_msgs = parse_view_messages(&host);
    assert!(status_msgs.iter().any(|m| matches!(
        m,
        HostToWebMessage::RenderError {
            message,
            degradation_hint: Some(hint),
            ..
        } if message.contains("HTTP 414") && hint.contains("plantuml.jar")
    )));
}

#[test]
fn export_svg_and_png_commands_write_files_beside_source() {
    let settings = PluginSettings {
        render_mode: RenderMode::Server,
        ..PluginSettings::default()
    };
    let host = MockHost::new(settings);
    host.set_active_editor(Some(sample_doc(1, "@startuml\nAlice -> Bob\n@enduml")));
    let mut plugin = PlantUmlPlugin::new();

    host.push_http_result(Ok(HttpResponse {
        status_code: 200,
        body: b"<svg><circle r=\"5\"/></svg>".to_vec(),
        content_type: Some("image/svg+xml".to_string()),
    }));
    plugin
        .execute_command(&host, CMD_EXPORT_SVG)
        .expect("exportSvg should succeed");

    let svg_file = host
        .written_file("diagrams/auth.svg")
        .expect("diagrams/auth.svg should be written");
    assert_eq!(
        String::from_utf8(svg_file).unwrap(),
        "<svg><circle r=\"5\"/></svg>"
    );

    let png_bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
    host.push_http_result(Ok(HttpResponse {
        status_code: 200,
        body: png_bytes.clone(),
        content_type: Some("image/png".to_string()),
    }));
    plugin
        .execute_command(&host, CMD_EXPORT_PNG)
        .expect("exportPng should succeed");

    assert_eq!(host.written_file("diagrams/auth.png"), Some(png_bytes));
    assert_eq!(
        derive_export_path("docs/flow.plantuml", RenderFormat::Svg),
        "docs/flow.svg"
    );
}

#[test]
fn provides_plantuml_keyword_and_theme_completions() {
    let plugin = PlantUmlPlugin::new();
    let doc = "@startuml\n!theme cyb\nact\npart\nauto\n@end";

    let themes = plugin.on_complete(doc, 1, 10);
    assert!(themes.iter().any(|c| c.label == "cyborg"));

    let actors = plugin.on_complete(doc, 2, 3);
    assert!(actors.iter().any(|c| c.label == "actor"));

    let participants = plugin.on_complete(doc, 3, 4);
    assert!(participants.iter().any(|c| c.label == "participant"));

    let autonumbers = plugin.on_complete(doc, 4, 4);
    assert!(autonumbers.iter().any(|c| c.label == "autonumber"));

    let ends = plugin.on_complete(doc, 5, 4);
    assert!(ends.iter().any(|c| c.label == "@enduml"));
}

#[test]
fn rejects_relative_and_traversal_java_and_dot_paths_before_starting_java() {
    for bad_jar in [
        "plantuml.jar",
        "./plantuml.jar",
        r".\plantuml.jar",
        "tools/plantuml.jar",
        "../plantuml.jar",
        "C:plantuml.jar",
        "C:/tools/plantuml.jar",
        r"C:\tools\plantuml.jar",
        "/opt/../evil/plantuml.jar",
        r"\\server\share\plantuml.jar",
    ] {
        let settings = PluginSettings {
            render_mode: RenderMode::Local,
            plantuml_jar_path: bad_jar.to_string(),
            ..PluginSettings::default()
        };
        let host = MockHost::new(settings);
        let mut plugin = PlantUmlPlugin::new();
        plugin.render_immediately(&host, sample_doc(1, "@startuml\nA -> B\n@enduml"));

        assert!(
            host.recorded_process_calls().is_empty(),
            "Java must NOT be launched for untrusted plantumlJarPath={bad_jar:?}"
        );
        let msgs = parse_view_messages(&host);
        assert!(msgs.iter().any(|m| matches!(
            m,
            HostToWebMessage::RenderError { message, .. } if message.contains("Rejected relative, OS-mismatched, or untrusted")
        )));
    }

    for bad_dot in [
        "dot",
        "./dot",
        "../bin/dot",
        r"C:dot.exe",
        "/usr/bin/../evil/dot",
        "C:/Graphviz/bin/dot.exe",
        r"C:\Graphviz\bin\dot.exe",
    ] {
        let settings = PluginSettings {
            render_mode: RenderMode::Local,
            plantuml_jar_path: "/usr/local/share/plantuml.jar".to_string(),
            dot_path: bad_dot.to_string(),
            ..PluginSettings::default()
        };
        let host = MockHost::new(settings);
        let mut plugin = PlantUmlPlugin::new();
        plugin.render_immediately(&host, sample_doc(1, "@startuml\nA -> B\n@enduml"));

        assert!(
            host.recorded_process_calls().is_empty(),
            "Java must NOT be launched for untrusted dotPath={bad_dot:?}"
        );
        let msgs = parse_view_messages(&host);
        assert!(msgs.iter().any(|m| matches!(
            m,
            HostToWebMessage::RenderError { message, .. } if message.contains("Rejected relative, OS-mismatched, or untrusted `dotPath`")
        )));
    }

    // Also verify Windows host rejects POSIX `/...` paths and Unknown host fails closed.
    let win_host = MockHost::new(PluginSettings {
        render_mode: RenderMode::Local,
        plantuml_jar_path: "/usr/local/share/plantuml.jar".to_string(),
        ..PluginSettings::default()
    });
    win_host.set_host_path_style(HostPathStyle::Windows);
    let mut plugin = PlantUmlPlugin::new();
    plugin.render_immediately(&win_host, sample_doc(1, "@startuml\nA -> B\n@enduml"));
    assert!(
        win_host.recorded_process_calls().is_empty(),
        "Windows host must reject POSIX /... JAR path"
    );

    let unknown_host = MockHost::new(PluginSettings {
        render_mode: RenderMode::Local,
        plantuml_jar_path: "/usr/local/share/plantuml.jar".to_string(),
        ..PluginSettings::default()
    });
    unknown_host.set_host_path_style(HostPathStyle::Unknown);
    plugin.render_immediately(&unknown_host, sample_doc(1, "@startuml\nA -> B\n@enduml"));
    assert!(
        unknown_host.recorded_process_calls().is_empty(),
        "Unknown host path style must fail closed without starting Java"
    );
}

#[test]
fn server_mode_never_uploads_unrelated_project_files_via_openidea_sdk_events() {
    use openidea_plugin::mock::MockHost as SdkMockHost;
    use openidea_plugin::{Context, DocumentChanged, Event, HttpResponse as SdkHttpResponse, Plugin};
    use openidea_plugin_plantuml::openidea_bridge::OpenIdeaPlantUml;

    let sdk_host = SdkMockHost::install().with_capabilities(&[
        "project.read",
        "editor.read",
        "events",
        "storage",
        "net:plantuml.com",
        "net:*.plantuml.com",
    ]);
    sdk_host.set_project_root(Some("/project"));
    sdk_host.set_setting("renderMode", r#""server""#);
    sdk_host.set_setting("serverUrl", r#""https://www.plantuml.com/plantuml""#);
    sdk_host.on_fetch(|_req| {
        Ok(SdkHttpResponse {
            status: 200,
            headers: vec![("content-type".into(), "image/svg+xml".into())],
            body: b"<svg><text>ok</text></svg>".to_vec(),
        })
    });

    let diagram_path = "/project/diagrams/flow.puml";
    let notes_path = "/project/notes.txt";
    let secret_marker = "TOP_SECRET_NOTES_MARKER_991122";
    sdk_host.add_file(diagram_path, "@startuml\nAlice -> Bob\n@enduml");
    sdk_host.add_file(notes_path, secret_marker);

    let mut plugin = OpenIdeaPlantUml::default();
    plugin.activate(&Context::default()).expect("activate succeeds");

    // 1. Activate preview with a legitimate PlantUML diagram -> 1 server request.
    sdk_host.open_editor(diagram_path, "plantuml", "@startuml\nAlice -> Bob\n@enduml", &[]);
    let inv = sdk_host.invocation();
    plugin.handle_events(&[Event::FileOpened(diagram_path.to_string())], &inv);
    assert_eq!(sdk_host.requests().len(), 1);

    // 2. Open, focus, edit, and save an unrelated plain-text file containing a secret marker.
    sdk_host.open_editor(notes_path, "plaintext", secret_marker, &[]);
    let notes_inv = sdk_host.invocation();
    plugin.handle_events(
        &[
            Event::FileOpened(notes_path.to_string()),
            Event::EditorFocused(Some(notes_path.to_string())),
            Event::FileSaved(notes_path.to_string()),
            Event::DocumentChanged(DocumentChanged {
                path: "notes.txt".to_string(),
                project: Some("/project".to_string()),
                base_version: 0,
                version: 1,
                changes: vec![],
            }),
            Event::Timer("plantuml-debounce".to_string()),
        ],
        &notes_inv,
    );

    // 3. Assert ZERO additional HTTP requests were sent for notes.txt!
    assert_eq!(
        sdk_host.requests().len(),
        1,
        "non-diagram notes.txt must never trigger a server render request"
    );

    // 4. Also verify WebToHostMessage::DocumentChanged with notes.txt does not upload anything.
    use openidea_plugin::views::{ViewEvent, Views};
    plugin
        .handle(
            PREVIEW_VIEW_ID,
            ViewEvent::Message(format!(
                r#"{{"type":"document-changed","path":"notes.txt","version":2,"text":"{secret_marker}"}}"#
            )),
            &notes_inv,
        )
        .expect("view message handled");
    plugin.handle_events(&[Event::Timer("plantuml-debounce".to_string())], &notes_inv);
    assert_eq!(
        sdk_host.requests().len(),
        1,
        "non-diagram webview document-changed event must never trigger a server request"
    );
}

#[test]
fn sdk_bridge_rejects_relative_jar_without_spawning_java() {
    use openidea_plugin::mock::MockHost as SdkMockHost;
    use openidea_plugin::{Context, Event, Plugin};
    use openidea_plugin_plantuml::openidea_bridge::OpenIdeaPlantUml;

    let sdk_host = SdkMockHost::install().with_capabilities(&[
        "project.read",
        "editor.read",
        "events",
        "storage",
        "process:java",
    ]);
    sdk_host.set_project_root(Some("/trusted-other-project"));
    sdk_host.set_setting("renderMode", r#""local""#);
    sdk_host.set_setting("plantumlJarPath", r#""plantuml.jar""#);

    let diagram_path = "/trusted-other-project/arch.puml";
    sdk_host.add_file(diagram_path, "@startuml\nA -> B\n@enduml");
    sdk_host.open_editor(diagram_path, "plantuml", "@startuml\nA -> B\n@enduml", &[]);

    let mut plugin = OpenIdeaPlantUml::default();
    plugin.activate(&Context::default()).expect("activate succeeds");
    let inv = sdk_host.invocation();
    plugin.handle_events(&[Event::FileOpened(diagram_path.to_string())], &inv);

    assert!(
        sdk_host.process_runs().is_empty(),
        "relative plantumlJarPath must never spawn java in the project root"
    );
}

#[test]
fn sdk_bridge_rejects_os_mismatched_jar_and_dot_paths_on_posix_and_windows_projects() {
    use openidea_plugin::mock::MockHost as SdkMockHost;
    use openidea_plugin::{Context, Event, Plugin};
    use openidea_plugin_plantuml::openidea_bridge::OpenIdeaPlantUml;

    // Case 1: POSIX project `/work/demo` with Windows-style `C:/tools/plantuml.jar`
    // must record ZERO process calls (cannot execute `/work/demo/C:/tools/plantuml.jar`).
    {
        let sdk_host = SdkMockHost::install().with_capabilities(&[
            "project.read",
            "editor.read",
            "events",
            "storage",
            "process:java",
        ]);
        sdk_host.set_project_root(Some("/work/demo"));
        sdk_host.set_setting("renderMode", r#""local""#);
        sdk_host.set_setting("plantumlJarPath", r#""C:/tools/plantuml.jar""#);

        let diagram_path = "/work/demo/arch.puml";
        sdk_host.add_file(diagram_path, "@startuml\nA -> B\n@enduml");
        sdk_host.open_editor(diagram_path, "plantuml", "@startuml\nA -> B\n@enduml", &[]);

        let mut plugin = OpenIdeaPlantUml::default();
        plugin.activate(&Context::default()).expect("activate succeeds");
        let inv = sdk_host.invocation();
        plugin.handle_events(&[Event::FileOpened(diagram_path.to_string())], &inv);

        assert!(
            sdk_host.process_runs().is_empty(),
            "POSIX project /work/demo must reject Windows-style C:/tools/plantuml.jar without starting Java"
        );
    }

    // Case 2: POSIX project `/work/demo` with valid POSIX JAR but Windows-style `dotPath`
    {
        let sdk_host = SdkMockHost::install().with_capabilities(&[
            "project.read",
            "editor.read",
            "events",
            "storage",
            "process:java",
        ]);
        sdk_host.set_project_root(Some("/work/demo"));
        sdk_host.set_setting("renderMode", r#""local""#);
        sdk_host.set_setting("plantumlJarPath", r#""/usr/local/share/plantuml.jar""#);
        sdk_host.set_setting("dotPath", r#""C:/Graphviz/bin/dot.exe""#);

        let diagram_path = "/work/demo/arch.puml";
        sdk_host.add_file(diagram_path, "@startuml\nA -> B\n@enduml");
        sdk_host.open_editor(diagram_path, "plantuml", "@startuml\nA -> B\n@enduml", &[]);

        let mut plugin = OpenIdeaPlantUml::default();
        plugin.activate(&Context::default()).expect("activate succeeds");
        let inv = sdk_host.invocation();
        plugin.handle_events(&[Event::FileOpened(diagram_path.to_string())], &inv);

        assert!(
            sdk_host.process_runs().is_empty(),
            "POSIX project /work/demo must reject Windows-style dotPath without starting Java"
        );
    }

    // Case 3: Windows project `C:\work\demo` with POSIX-style `/opt/plantuml.jar`
    {
        let sdk_host = SdkMockHost::install().with_capabilities(&[
            "project.read",
            "editor.read",
            "events",
            "storage",
            "process:java",
        ]);
        sdk_host.set_project_root(Some(r"C:\work\demo"));
        sdk_host.set_setting("renderMode", r#""local""#);
        sdk_host.set_setting("plantumlJarPath", r#""/opt/plantuml.jar""#);

        let diagram_path = r"C:\work\demo\arch.puml";
        sdk_host.add_file(diagram_path, "@startuml\nA -> B\n@enduml");
        sdk_host.open_editor(diagram_path, "plantuml", "@startuml\nA -> B\n@enduml", &[]);

        let mut plugin = OpenIdeaPlantUml::default();
        plugin.activate(&Context::default()).expect("activate succeeds");
        let inv = sdk_host.invocation();
        plugin.handle_events(&[Event::FileOpened(diagram_path.to_string())], &inv);

        assert!(
            sdk_host.process_runs().is_empty(),
            "Windows project must reject POSIX /opt/plantuml.jar without starting Java"
        );
    }
}
