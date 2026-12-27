use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use wasm_bindgen::prelude::*;

const SOURCE: &str = include_str!("../xray.schema.json");
static SCHEMA: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(SOURCE).unwrap());

#[wasm_bindgen]
pub fn schema() -> String {
    SOURCE.into()
}

#[wasm_bindgen(js_name = XrayGetVersion)]
pub fn version() -> String {
    let release: Value = serde_json::from_str(include_str!("../xray-version.json"))
        .expect("invalid xray-version.json");
    release["version"]
        .as_str()
        .and_then(|tag| tag.strip_prefix('v'))
        .expect("expected an Xray release tag starting with v")
        .into()
}

#[derive(Debug, Serialize)]
struct Issue {
    path: Vec<Value>,
    message: String,
}

#[wasm_bindgen]
pub fn validate(input: &str) -> String {
    serde_json::to_string(&diagnostics(input)).unwrap()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(js_name = XrayParseConfig, unchecked_return_type = "string | null")]
pub fn parse_config(input: &str) -> JsValue {
    let issues = diagnostics(input);
    if issues.is_empty() {
        return JsValue::NULL;
    }
    let messages = issues
        .into_iter()
        .map(|issue| {
            let path = issue
                .path
                .iter()
                .map(|part| match part {
                    Value::String(key) => key.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(".");
            if path.is_empty() {
                issue.message
            } else {
                format!("{path}: {}", issue.message)
            }
        })
        .collect::<Vec<_>>();
    JsValue::from_str(&messages.join("\n"))
}

fn diagnostics(input: &str) -> Vec<Issue> {
    match serde_json::from_str(input) {
        Ok(config) => check(&config, &SCHEMA, &mut Vec::new(), None),
        Err(error) => vec![Issue {
            path: vec![],
            message: error.to_string(),
        }],
    }
}

// Only declared struct fields are folded. Keys in maps (hosts, headers, env) are data.
fn field<'a>(object: &'a Value, name: &str) -> Option<(&'a String, &'a Value)> {
    object
        .as_object()?
        .iter()
        .rev()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
}

fn string<'a>(object: &'a Value, name: &str) -> &'a str {
    field(object, name)
        .and_then(|(_, v)| v.as_str())
        .unwrap_or_default()
}

fn matches_type(value: &Value, kind: &str) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        _ => false,
    }
}

// Evaluate the subset of Draft 7 used by the bundled schema, keeping source
// spelling in paths so Monaco can locate errors even under mixed-case keys.
fn check(
    value: &Value,
    schema: &Value,
    path: &mut Vec<Value>,
    protocol: Option<&str>,
) -> Vec<Issue> {
    let reference = schema["$ref"].as_str().unwrap_or_default();
    let schema = match reference.strip_prefix('#') {
        Some(pointer) => SCHEMA.pointer(pointer).expect("local schema reference"),
        None => schema,
    };
    if let Some(options) = schema["anyOf"].as_array() {
        let mut best = None;
        for option in options {
            if let Some(names) = option["x-protocols"].as_array() {
                if names.iter().any(|name| name.as_str() == protocol) {
                    return check(value, option, path, None);
                }
                continue;
            }
            let errors = check(value, option, path, None);
            if errors.is_empty() {
                return errors;
            }
            if best
                .as_ref()
                .is_none_or(|old: &Vec<Issue>| errors[0].path.len() > old[0].path.len())
            {
                best = Some(errors);
            }
        }
        // Unknown protocols are diagnosed on the protocol field.
        return best.unwrap_or_default();
    }

    let issue = |message| Issue {
        path: path.clone(),
        message,
    };
    if let Some(kind) = schema["type"].as_str()
        && !matches_type(value, kind)
    {
        return vec![issue(format!("Expected {kind}"))];
    }
    if let Some(choices) = schema["enum"].as_array()
        && !choices.contains(value)
        && !(schema["x-ignoreCase"] == true
            && value
                .as_str()
                .is_some_and(|s| choices.contains(&json!(s.to_ascii_lowercase()))))
    {
        return vec![issue(format!(
            "Unknown value {value}. Expected one of {}",
            schema["enum"]
        ))];
    }
    if let Some(expected) = schema.get("const")
        && expected != value
    {
        return vec![issue(format!("Expected {expected}"))];
    }
    if let Some(n) = value.as_f64()
        && (schema["minimum"].as_f64().is_some_and(|min| n < min)
            || schema["maximum"].as_f64().is_some_and(|max| n > max))
    {
        return vec![issue(format!(
            "Expected {} to {}",
            schema["minimum"], schema["maximum"]
        ))];
    }
    let mut errors = vec![];
    if let Some(required) = schema["required"].as_array() {
        for name in required.iter().filter_map(Value::as_str) {
            if field(value, name).is_none() {
                errors.push(issue(format!("Missing required property {name}")));
            }
        }
    }
    if let (Some(items), Some(rule)) = (value.as_array(), schema.get("items")) {
        if schema["minItems"]
            .as_u64()
            .is_some_and(|min| (items.len() as u64) < min)
            || schema["maxItems"]
                .as_u64()
                .is_some_and(|max| (items.len() as u64) > max)
        {
            errors.push(issue(if schema["minItems"] == schema["maxItems"] {
                format!("Expected exactly {} item(s)", schema["minItems"])
            } else {
                format!("Expected at least {} item(s)", schema["minItems"])
            }));
        }
        for (index, item) in items.iter().enumerate() {
            path.push(json!(index));
            errors.extend(check(item, rule, path, None));
            path.pop();
        }
    }
    if let Some(object) = value.as_object() {
        if reference == "#/definitions/RuleObject"
            && string(value, "outboundTag").is_empty()
            && string(value, "balancerTag").is_empty()
        {
            errors.push(Issue {
                path: path.clone(),
                message: "Routing rule requires outboundTag or balancerTag".into(),
            });
        }
        let endpoint = matches!(
            reference,
            "#/definitions/InboundObject" | "#/definitions/OutboundObject"
        );
        let protocol = string(value, "protocol").to_ascii_lowercase();
        if endpoint {
            errors.extend(endpoint_errors(
                value,
                &protocol,
                reference == "#/definitions/InboundObject",
                path,
            ));
        }
        for (key, child) in object {
            path.push(json!(key));
            if let Some((name, rule)) = field(&schema["properties"], key) {
                let selector = (endpoint && name == "settings").then_some(protocol.as_str());
                let overridden = reference == "#/definitions/StreamSettingsObject"
                    && name == "network"
                    && field(value, "method").is_some()
                    && child.is_string();
                // Xray decodes both strings, then replaces network with method.
                if !overridden {
                    errors.extend(check(child, rule, path, selector));
                }
            } else if schema["additionalProperties"] == false {
                errors.push(Issue {
                    path: path.clone(),
                    message: format!("Unknown property {key}"),
                });
            }
            path.pop();
        }
    }
    errors
}

fn endpoint_errors(endpoint: &Value, protocol: &str, inbound: bool, path: &[Value]) -> Vec<Issue> {
    let mut errors = vec![];
    let mut report = |fields: &[&str], message: &str| {
        let mut path = path.to_vec();
        let mut current = endpoint;
        for name in fields {
            let Some((key, value)) = field(current, name) else {
                break;
            };
            path.push(json!(key));
            current = value;
        }
        errors.push(Issue {
            path,
            message: message.into(),
        });
    };
    if inbound
        && protocol != "tun"
        && field(endpoint, "port").is_none()
        && !string(endpoint, "listen").starts_with(['/', '@'])
    {
        report(&[], "Inbound requires a port");
    }
    let settings = field(endpoint, "settings").map_or(&Value::Null, |(_, v)| v);
    if protocol == "masque" && settings.is_null() {
        report(&[], "MASQUE requires settings");
    }
    if !inbound && protocol == "vless" {
        if field(settings, "address").is_some() {
            for key in ["id", "encryption", "port"] {
                if field(settings, key).is_none() {
                    report(&["settings"], &format!("VLESS requires {key}"));
                }
            }
        } else if field(settings, "vnext").is_none() {
            report(&["settings"], "VLESS requires address or vnext");
        }
    }
    let stream = field(endpoint, "streamSettings").map_or(&Value::Null, |(_, v)| v);
    let name = if field(stream, "method").is_some() {
        "method"
    } else {
        "network"
    };
    let transport = string(stream, name).to_ascii_lowercase();
    if protocol == "masque" {
        if transport != "masque" {
            report(
                &["streamSettings", name],
                "MASQUE requires the masque transport",
            );
        }
        if !string(stream, "security").eq_ignore_ascii_case("tls") {
            report(&["streamSettings", "security"], "MASQUE requires TLS");
        }
    }
    if transport == "masque" && protocol != "masque" {
        report(
            &["streamSettings", name],
            "MASQUE transport requires protocol masque",
        );
    }
    if string(stream, "security").eq_ignore_ascii_case("reality") {
        if !matches!(
            transport.as_str(),
            "" | "tcp" | "raw" | "xhttp" | "splithttp" | "grpc"
        ) {
            report(
                &["streamSettings", name],
                "REALITY supports only RAW, XHTTP and gRPC",
            );
        }
        if field(stream, "realitySettings").is_none() {
            report(
                &["streamSettings", "security"],
                "REALITY requires realitySettings",
            );
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(config: Value) -> Vec<Vec<Value>> {
        check(&config, &SCHEMA, &mut vec![], None)
            .into_iter()
            .map(|issue| issue.path)
            .collect()
    }

    #[test]
    fn folds_fields_but_reports_original_paths() {
        for name in ["logLevel", "loglevel", "LoGLeVeL"] {
            assert!(paths(json!({"LOG":{(name):"warning"}})).is_empty());
        }
        let errors = paths(json!({"LoG":{"LoGLevel":1,"logLevvel":"info"}}));
        assert_eq!(
            json!(errors),
            json!([["LoG", "LoGLevel"], ["LoG", "logLevvel"]])
        );
        assert!(paths(json!({"dns":{"hosts":{"LogLevel":"1.2.3.4","loglevel":"::1"}}})).is_empty());
    }

    #[test]
    fn transport_aliases_and_precedence() {
        let outbound = |stream: Value| json!({"OUTBOUNDS":[{"Protocol":"masque","SETTINGS":{"ADDRESS":"example.com","PORT":443},"StreamSettings":stream}]});
        for key in ["method", "network", "MeThOD"] {
            assert!(paths(outbound(json!({(key):"masque","security":"tls"}))).is_empty());
        }
        assert!(
            paths(outbound(
                json!({"network":"bad","method":"masque","security":"tls"})
            ))
            .is_empty()
        );
        let errors = paths(outbound(
            json!({"network":"masque","METHOD":"tcp","security":"tls"}),
        ));
        assert_eq!(
            json!(errors),
            json!([["OUTBOUNDS", 0, "StreamSettings", "METHOD"]])
        );
    }

    #[test]
    fn ports_and_protocol_specific_settings() {
        for (port, valid) in [(0, false), (1, true), (65535, true), (65536, false)] {
            assert_eq!(
                paths(json!({"inbounds":[{"port":port,"protocol":"socks"}]})).is_empty(),
                valid
            );
        }
        assert!(
            !paths(json!({"outbounds":[{"protocol":"vless","settings":{"vnext":[]}}]})).is_empty()
        );
        assert!(
            !paths(json!({"outbounds":[{"protocol":"freedom","settings":{"vnext":[]}}]}))
                .is_empty()
        );
        assert!(!paths(json!({"routing":{"rules":[{"network":"tcp"}]}})).is_empty());
    }

    #[test]
    fn invalid_documents_and_nested_errors() {
        assert_ne!(validate("{"), "[]");
        assert_ne!(validate("null"), "[]");
        let errors = paths(
            json!({"outbounds":[{"protocol":"freedom","streamSettings":{"method":"ws","security":"reality"}}]}),
        );
        assert_eq!(
            json!(errors),
            json!([
                ["outbounds", 0, "streamSettings", "method"],
                ["outbounds", 0, "streamSettings", "security"]
            ])
        );
    }
}
