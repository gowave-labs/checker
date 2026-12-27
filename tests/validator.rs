use serde_json::{Value, json};

fn cases() -> Vec<(bool, Value)> {
    let outbound =
        |stream: Value| json!({"outbounds":[{"protocol":"freedom","streamSettings":stream}]});
    let tls = |fingerprint: &str| {
        outbound(json!({"security":"tls","tlsSettings":{"fingerprint":fingerprint}}))
    };
    let masque = |stream: Value| {
        json!({"outbounds":[{
            "protocol":"masque","settings":{"address":"example.com","port":443},"streamSettings":stream
        }]})
    };
    vec![
        (true, json!({"log":{"loglevel":"warning"}})),
        (true, json!({"LOG":{"LoGLeVeL":"warning"}})),
        (
            true,
            json!({"inbounds":[{
                "port":443,"protocol":"masque","streamSettings":{"method":"masque","security":"tls"},
                "settings":{"address":["10.0.0.1/24"]}
            }]}),
        ),
        (true, masque(json!({"method":"masque","security":"tls"}))),
        (true, masque(json!({"network":"masque","security":"tls"}))),
        (true, outbound(json!({"network":"unknown","method":"raw"}))),
        (true, json!({})),
        (true, outbound(json!({"network":"kcp","kcpSettings":{}}))),
        (
            true,
            outbound(json!({"network":"xhttp","xhttpSettings":{}})),
        ),
        (true, tls("chrome")),
        (true, tls("randomized")),
        (
            true,
            json!({"routing":{"rules":[{"type":"field","ip":["geoip:cn"],"outboundTag":"direct"}]}}),
        ),
        (
            true,
            json!({"api":{"tag":"api","services":["HandlerService","StatsService","RoutingService"]}}),
        ),
        (
            true,
            json!({"outbounds":[{
                "protocol":"vless","streamSettings":{"security":"tls"},
                "settings":{"vnext":[{"address":"example.com","port":443,"users":[{"id":"user","encryption":"none"}]}]}
            }]}),
        ),
        (
            false,
            json!({"outbounds":[{"protocol":"vless","settings":{"vnext":[]}}]}),
        ),
        (false, json!({"routing":{"rules":[{"network":"tcp"}]}})),
        (false, masque(json!({"method":"masque"}))),
        (false, outbound(json!({"method":"masque","security":"tls"}))),
        (false, outbound(json!({"network":"raw","method":"bad"}))),
        (false, json!({"log":{"loglevel":5}})),
        (false, tls("unknown-fingerprint")),
        (false, outbound(json!({"network":"unknown"}))),
        (false, json!({"outbounds":[{"protocol":"unknown"}]})),
    ]
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn configurations_match_expected_results() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let reference = std::env::var_os("XRAY_BIN");
    for (valid, config) in cases() {
        let input = config.to_string();
        let issues = gowave_checker::validate(&input);
        assert_eq!(issues == "[]", valid, "{input}: {issues}");
        if let Some(binary) = &reference {
            let mut child = Command::new(binary)
                .args(["run", "-test", "-config", "stdin:"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("start XRAY_BIN");
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            let output = child.wait_with_output().unwrap();
            assert_eq!(
                output.status.code(),
                Some(if valid { 0 } else { 23 }),
                "{input}: {output:?}"
            );
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    // Exercise the shipped ES module, including its loader and JS return types.
    #[wasm_bindgen(raw_module = "/dist/checker.js")]
    extern "C" {
        #[wasm_bindgen(js_name=default)]
        async fn init();
        #[wasm_bindgen(js_name=XrayParseConfig)]
        fn parse(input: &str) -> JsValue;
        #[wasm_bindgen(js_name=XrayGetVersion)]
        fn version() -> String;
        fn schema() -> String;
        fn validate(input: &str) -> String;
    }

    #[wasm_bindgen_test]
    async fn distribution() {
        init().await;
        assert_eq!(
            version(),
            include_str!("../xray-version.txt")
                .trim()
                .trim_start_matches('v')
        );
        assert_eq!(schema(), include_str!("../xray.schema.json"));
        assert_eq!(schema(), include_str!("../dist/xray.schema.json"));
    }

    #[wasm_bindgen_test]
    async fn diagnostics_preserve_original_spelling() {
        init().await;
        let input = r#"{"LOG":{"LogLevel":5}}"#;
        let issues: Value = serde_json::from_str(&validate(input)).unwrap();
        assert_eq!(issues[0]["path"], json!(["LOG", "LogLevel"]));
        assert!(
            parse(input)
                .as_string()
                .unwrap()
                .starts_with("LOG.LogLevel:")
        );
        assert!(parse("{").is_string());
    }

    #[wasm_bindgen_test]
    async fn browser_api() {
        init().await;
        for (valid, config) in cases() {
            let input = config.to_string();
            let result = parse(&input);
            assert_eq!(result.is_null(), valid, "{input}: {result:?}");
            assert_eq!(result.is_string(), !valid, "{input}");
            assert_eq!(validate(&input) == "[]", valid, "{input}");
        }
    }

    #[wasm_bindgen_test]
    async fn gowave_schema_extensions_and_aliases() {
        init().await;
        let schema: Value = serde_json::from_str(&schema()).unwrap();
        let definitions = &schema["definitions"];
        assert_eq!(schema["$ref"], "#/definitions/Config");
        assert_eq!(
            definitions["Config"]["properties"]["geodata"]["$ref"],
            "#/definitions/GeodataObject"
        );
        let log = &definitions["LogObject"]["properties"];
        assert_eq!(log["loglevel"]["$ref"], "#/definitions/LogLevel");
        assert_eq!(log["loglevel"], log["logLevel"]);
        let stream = &definitions["StreamSettingsObject"]["properties"];
        assert_eq!(stream["method"]["$ref"], "#/definitions/Transport");
        assert_eq!(stream["method"]["$ref"], stream["network"]["$ref"]);
        assert!(
            definitions["Transport"]["enum"]
                .as_array()
                .unwrap()
                .contains(&json!("masque"))
        );
    }
}
