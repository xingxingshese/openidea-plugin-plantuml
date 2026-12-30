# OpenIDEA PlantUML Integration (`xingxingshese.plantuml`)

An **OpenIDEA** WebAssembly Component (`wasm32-wasip2`) plugin inspired by IntelliJ IDEA's native **PlantUML Integration**.

## Features
- **Language & Syntax Support**: `.puml`, `.plantuml`, `.iuml`, `.wsd` recognition (`languages/plantuml.toml`), `'` line comments, `/' ... '/` block comments, PlantUML syntax highlighting & code folding (`SyntaxProvider` in `src/syntax.rs`).
- **Live Split Preview**: Sandboxed `web/preview.html` custom editor (`layout = "split"`) using OpenIDEA native `--openidea-*` theme variables, `window.openidea.theme` / `onThemeChange`, `window.openidea.document` live change sync, mouse-wheel zoom, drag-to-pan, fit/reset controls, and a collapsible diagnostic log drawer.
- **Debounce & Out-of-Order Cancellation**: Editor changes are debounced by `debounceMs` (default `300 ms`) via OpenIDEA native timers (`host::schedule`) and guarded by a monotonic generation counter so stale renders never overwrite newer edits.
- **Dual Rendering Backends**:
  - **Local (`local` / `auto` primary)**: Runs `java -Djava.awt.headless=true -jar <plantumlJarPath> -tsvg -pipe -charset UTF-8` (and appends `-graphvizdot <dotPath>` when configured); for local binary PNG export, renders via `host::fs::plugin_dir()` to avoid UTF-8 stdout corruption. Both `plantumlJarPath` and `dotPath` must be trusted absolute local paths — relative paths, `..` traversal segments, and network shares are rejected before launching `java`.
  - **HTTP Server (`server` / `auto` fallback)**: Encodes only PlantUML diagrams (`.puml`, `.plantuml`, `.iuml`, `.wsd`, or editors whose language is `plantuml`) via RFC 1951 raw Deflate + PlantUML custom 64-char Base64 (`0-9A-Za-z-_`) and requests `<serverUrl>/svg/<encoded>` or `/png/<encoded>`. Unrelated project files are ignored before reading, caching, or rendering. When local rendering fails in `auto` mode, the preview banner offers a one-click **Switch to Server Mode** action.
- **SVG Security & Robustness**: Both the Rust plugin (`src/sanitize.rs`) and `web/preview.html` sanitize rendered SVGs (removing `<script>`, `<foreignObject>`, `<iframe>`, `<object>`, `<embed>`, inline `on*` event attributes, and `javascript:` / `vbscript:` / `data:text/html` URIs). Network timeouts and non-200 HTTP responses produce explicit status-aware degradation hints.
- **SVG / PNG Export (`plantuml.export-svg`, `plantuml.export-png`)**:
  - **SVG export (`plantuml.export-svg`)**: When the optional `project.write` capability is granted, the sanitized `.svg` is written directly beside the source file in the open project (e.g. `diagrams/auth.puml` → `diagrams/auth.svg`) via `Project::write_file`. If `project.write` is not granted (or writing fails), export falls back to OpenIDEA's native Save File dialog (`window.openidea.saveFile`) in `web/preview.html`.
  - **PNG export (`plantuml.export-png`)**: Because OpenIDEA's `Project::write_file` writes UTF-8 text only, binary PNG exports use OpenIDEA's native Save File dialog (`window.openidea.saveFile`) in `web/preview.html` and do not require `project.write`.
- **Developer Experience**: Keyword, directive, and built-in `!theme` completion (`Providers::completion`) plus PlantUML syntax highlighting and folding.

## Capabilities & Security
- **Required**:
  - `project.read`, `editor.read`, `events`: Read open PlantUML diagrams and react to PlantUML file/editor/settings events (subscriptions for `document-changed`, `file-opened`, and `file-saved` are scoped to `*.puml`, `*.plantuml`, `*.iuml`, `*.wsd`, and handlers verify the file's actual language or extension before reading or rendering).
  - `storage`: Persist one-click Server fallback mode override across idle reclaim.
- **Optional**:
  - `process:java`: Run local `java -jar <plantumlJarPath>` rendering. Both `plantumlJarPath` and `dotPath` are validated against the execution host's OS path style (inferred from the absolute project root, with fail-closed behavior if ambiguous): relative paths, OS-mismatched paths (such as `C:/tools/plantuml.jar` on Linux/macOS or `/opt/plantuml.jar` on Windows), `..` traversal, and UNC shares are rejected before starting `java`.
  - `net:plantuml.com`, `net:*.plantuml.com`, `net:setting:serverUrl`, `net.http:setting:serverUrl`: Render diagrams via the public or user-configured PlantUML Server.
  - `project.write`: Write exported `.svg` files directly alongside the `.puml` source inside the open project. Without this grant, SVG export degrades cleanly to the native Save File dialog (`window.openidea.saveFile`).

## Prerequisites (Aligned with Official `l0ng-ai/openidea`)
1. **Rust toolchain `>= 1.96`** (`edition = "2024"`) with the WASI Preview 2 component target:
   ```bash
   rustc --version   # requires >= 1.96
   rustup target add wasm32-wasip2
   ```
2. **OpenIDEA plugin CLI (`openidea-plugin` from `l0ng-ai/openidea`, Plugin API `openidea:plugin@1.27+`)**:
   ```bash
   cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin
   ```
3. **Optional local rendering runtime**:
   - Java 11+ (for local `plantuml.jar`)
   - Graphviz `dot` (optional, configured via absolute `dotPath`)

## Build, Test & Link
```bash
# 1. Run Rust unit & MockHost integration tests
cargo test

# 2. Build WebAssembly component (dist/plugin.wasm)
openidea-plugin build
# Equivalent direct Cargo command:
# cargo build --release --target wasm32-wasip2

# 3. Validate manifest, schema, webview assets, and WASM imports/exports
openidea-plugin check

# 4. Link local plugin into OpenIDEA for live testing
openidea-plugin link
```
