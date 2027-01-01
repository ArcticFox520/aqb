use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

const PROBE_IMAGE_PNG: &[u8] = include_bytes!("../assets/probe-42.png");

pub(crate) fn probe_image_data_url() -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(PROBE_IMAGE_PNG))
}

pub(crate) fn json_schema_format() -> Value {
    json!({
        "type": "json_schema",
        "json_schema": {
            "name": "aqb_probe",
            "strict": true,
            "schema": {
                "type": "object",
                "properties": {
                    "ok": {"type": "boolean"},
                    "value": {"type": "integer"}
                },
                "required": ["ok", "value"],
                "additionalProperties": false
            }
        }
    })
}

pub(crate) fn json_object_format() -> Value {
    json!({"type": "json_object"})
}
