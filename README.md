# Gowave Checker

Gowave Checker validates Xray JSON configurations locally in WebAssembly.
Rust embeds [the schema](xray.schema.json) and checks cross-field rules. The
module has no runtime dependencies on Xray-Core, Go, geodata or a UI framework.

## Build and verification

Use stable Rust, just and the wasm-bindgen CLI matching Cargo.toml.
Browser tests need Chrome or Chromium and a matching ChromeDriver on PATH.

```sh
rustup target add wasm32-unknown-unknown
rustup component add rustfmt clippy
cargo install wasm-bindgen-cli --version 0.2.122 --locked
just check test
just build
```

`just check` and `just test` both build the module first. Running them together
builds it once. `just test` runs native Rust tests and uses wasm-bindgen-test
to load the built ES module in a headless browser. For native tests alone,
run `cargo test --locked`. Use `just fix` to format Rust and the justfile.
Keep direct dependencies pinned and update Cargo.lock with Cargo.toml.

## Browser API

Serve the contents of `dist/` together. The generated ES module loads
`checker_bg.wasm` relative to its URL. TypeScript declarations and the standalone
`xray.schema.json` are included.

```ts
import init, { XrayParseConfig, XrayGetVersion, schema, validate } from './dist/checker.js'

await init()
const input = '{"log":{"loglevel":"warning"}}'
const error = XrayParseConfig(input)
const issues = JSON.parse(validate(input))
const target = XrayGetVersion()
const xraySchema = JSON.parse(schema())
```

- `XrayParseConfig` returns `null` on success or a human-readable error string.
- `validate` returns a JSON array encoded as a string. Each issue has a `message`
  and a `path` of original field names and numeric array indices.
- `XrayGetVersion` reports the reference Xray version.
- `schema` returns the embedded schema as JSON text.

The Gowave frontend's existing Go loader must switch to the ES module initializer.
If it already fetches the Wasm bytes for progress reporting, pass
`await init({ module_or_path: bytes })`. Import the parser directly or assign
`window.XrayParseConfig = XrayParseConfig` after initialization. The module
does not install browser globals. Update the frontend's pinned asset hashes
when switching builds.

For Monaco, keep schema completions and syntax diagnostics and set
`schemaValidation: 'ignore'` for Xray configurations. Use the paths from
`validate` for markers. Plain JSON Schema matches keys case-sensitively.
The checker accepts mixed-case ASCII field names and preserves map keys.
In `streamSettings`, `method` takes precedence over `network`. MASQUE
requires the matching protocol, transport and TLS.

## Compatibility

The evaluator supports the Draft 7 subset used here, including local references,
object properties, required fields, closed objects, array and numeric bounds,
types, enum, const and anyOf. `x-protocols` selects a settings branch and
`x-ignoreCase` marks case-insensitive enum values. Closed objects flag unknown
fields even where Go would ignore them. Some settings are open objects.
The checker cannot verify external files, certificates or geodata.

Edit the schema directly and keep semantic rules in `src/lib.rs`.
[`xray-version.json`](xray-version.json) pins the GitHub repository, release
tag, Linux x64 archive and its SHA-256 checksum. Update the tag and checksum
together. `XrayGetVersion()` omits the tag's leading `v`.
CI verifies the archive before extraction and compares the shared cases in `tests/validator.rs`
with the official executable using `xray run -test`. To run this locally,
use `XRAY_BIN=/path/to/xray just test` with the matching `geoip.dat` beside
the executable. Without that variable the tests run entirely offline.

The schema adapts the Russian configuration reference by
[Xray-docs-next contributors](https://github.com/XTLS/Xray-docs-next)
with changes for aliases, types and protocol dispatch. The adapted schema
is licensed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
