# OpenIDEA PlantUML Integration (`openidea-plugin-plantuml`)

An **OpenIDEA** WebAssembly Component (`wasm32-wasip2`) plugin inspired by IntelliJ IDEA's native **PlantUML Integration**.

## Features
- **Language & Syntax Support**: `.puml`, `.plantuml`, `.iuml`, `.wsd` recognition (`languages/plantuml.toml`), `'` line comments, `/' ... '/` block comments, PlantUML syntax highlighting & code folding (`SyntaxProvider` in `src/syntax.rs`).
- **Live Split Preview**: Sandboxed `web/preview.html` custom editor (`layout = "split"`) using OpenIDEA native `--openidea-*` theme variables, `window.openidea.theme` / `onThemeChange`, `window.openidea.document` live change sync, mouse-wheel zoom, drag-to-pan, fit/reset controls, collapsible diagnostic log drawer, and `window.openidea.saveFile` export dialog support.
- **Debounce & Out-of-Order Cancellation**: Editor changes are debounced by `debounceMs` (default `300 ms`) via OpenIDEA native timers (`host::schedule`) and guarded by a monotonic generation counter so stale renders never overwrite newer edits.
- **Dual Rendering Backends**:
  - **Local (`local` / `auto` primary)**: Runs `java -Djava.awt.headless=true -jar <plantumlJarPath> -tsvg -pipe -charset UTF-8` (and appends `-graphvizdot <dotPath>` when configured); for local binary PNG export, renders via `host::fs::plugin_dir()` to avoid UTF-8 stdout corruption.
  - **HTTP Server (`server` / `auto` fallback)**: Encodes source text via RFC 1951 raw Deflate + PlantUML custom 64-char Base64 (`0-9A-Za-z-_`) and requests `<serverUrl>/svg/<encoded>` or `/png/<encoded>`. When local rendering fails in `auto` mode, the preview banner offers a one-click **Switch to Server Mode** action.
- **SVG Security & Robustness**: Both the Rust plugin (`src/sanitize.rs`) and `web/preview.html` sanitize rendered SVGs (removing `<script>`, `<foreignObject>`, `<iframe>`, `<object>`, `<embed>`, inline `on*` event attributes, and `javascript:` / `vbscript:` / `data:text/html` URIs). Network timeouts and non-200 HTTP responses produce explicit status-aware degradation hints.
- **Developer Experience**: Keyword, directive, and built-in `!theme` completion (`Providers::completion`) plus `plantuml.export-svg` and `plantuml.export-png` export commands.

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
   - Graphviz `dot` (optional, configured via `dotPath`)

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

## Publishing to the Official OpenIDEA Community Registry (`l0ng-ai/openidea-plugins`)
Per [`l0ng-ai/openidea-plugins`](https://github.com/l0ng-ai/openidea-plugins):
1. Set `id = "<publisher>.plantuml"` in `plugin.toml` (where `<publisher>` is your publisher prefix; `openidea.*` is reserved for `l0ng-ai/openidea` examples).
2. Generate an Ed25519 signing key once (keep the `.key` file secret and outside Git):
   ```bash
   openidea-plugin keygen <publisher>.key
   ```
3. Build, check, and sign-pack the `.oiplugin` archive:
   ```bash
   openidea-plugin build
   openidea-plugin check
   openidea-plugin pack . --key <publisher>.key --publisher <publisher>
   ```
4. Upload `<publisher>.plantuml-0.1.0.oiplugin` as a GitHub Release asset on your repository and record its SHA-256 checksum.
5. Open a pull request to `l0ng-ai/openidea-plugins` adding:
   - `publishers/<publisher>.toml` (first time only: `name`, `owners`, `keys`, `revoked-keys`)
   - `plugins/<publisher>.plantuml.toml` (`repository` + `[[versions]]` with `version`, `package` URL, and `sha256`).
