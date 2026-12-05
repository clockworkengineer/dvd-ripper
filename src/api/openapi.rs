//! Embedded OpenAPI 3.0 JSON specification for the DVD Ripper Appliance REST API.

/// Raw OpenAPI 3.0 JSON specification document served at `/api/openapi.json`.
pub const OPENAPI_V3_JSON: &str = r#"{
  "openapi": "3.0.0",
  "info": {
    "title": "DVD Ripper Appliance REST API",
    "version": "1.0.0",
    "description": "High-performance automated DVD ripping appliance REST API for Home Assistant & media server integration."
  },
  "paths": {
    "/api/status": {
      "get": {
        "summary": "Get current DVD appliance status",
        "responses": { "200": { "description": "Appliance status JSON" } }
      }
    },
    "/api/events": {
      "get": {
        "summary": "Server-Sent Events (SSE) live status stream",
        "responses": { "200": { "description": "text/event-stream" } }
      }
    },
    "/api/openapi.json": {
      "get": {
        "summary": "OpenAPI v3 JSON specification",
        "responses": { "200": { "description": "OpenAPI 3.0 specification JSON" } }
      }
    },
    "/api/history": {
      "get": {
        "summary": "Get ripping history log",
        "responses": { "200": { "description": "History records array" } }
      }
    },
    "/api/history/clear": {
      "post": {
        "summary": "Clear persistent DVD ripping history",
        "responses": { "200": { "description": "Ripping history cleared confirmation" } }
      }
    },
    "/api/disc-cache": {
      "get": {
        "summary": "List persistent disc fingerprint cache entries",
        "responses": { "200": { "description": "Cached disc entries array" } }
      }
    },
    "/api/search": {
      "get": {
        "summary": "Search IMDb/OMDb metadata candidates",
        "parameters": [{ "name": "q", "in": "query", "required": true, "schema": { "type": "string" } }],
        "responses": { "200": { "description": "Search candidates array" } }
      }
    },
    "/api/select": {
      "post": {
        "summary": "Select IMDb candidate by ID",
        "parameters": [{ "name": "imdb_id", "in": "query", "required": true, "schema": { "type": "string" } }],
        "responses": { "200": { "description": "Selection status" } }
      }
    },
    "/api/rip": {
      "post": {
        "summary": "Trigger DVD ripping process",
        "parameters": [
          { "name": "drive", "in": "query", "required": false, "schema": { "type": "string" } },
          { "name": "iso", "in": "query", "required": false, "schema": { "type": "boolean" }, "description": "Dump exact 1:1 ISO disc image" }
        ],
        "responses": { "200": { "description": "Job trigger response" } }
      }
    },
    "/api/cancel": {
      "post": {
        "summary": "Cancel active DVD ripping process",
        "responses": { "200": { "description": "Cancellation response" } }
      }
    },
    "/api/eject": {
      "post": {
        "summary": "Eject DVD optical tray",
        "responses": { "200": { "description": "Tray ejection response" } }
      }
    },
    "/api/acoustic": {
      "post": {
        "summary": "Configure optical drive acoustic and rotational speed profile (silent/balanced/turbo)",
        "responses": { "200": { "description": "Acoustic profile status response" } }
      }
    },
    "/api/queue/list": {
      "get": {
        "summary": "List queued ripping jobs",
        "responses": { "200": { "description": "Queued jobs array" } }
      }
    },
    "/api/queue/add": {
      "post": {
        "summary": "Enqueue a new ripping job",
        "responses": { "200": { "description": "Enqueue response" } }
      }
    },
    "/api/queue/remove": {
      "post": {
        "summary": "Remove job from queue",
        "responses": { "200": { "description": "Removal status" } }
      }
    },
    "/api/boxset": {
      "get": {
        "summary": "List TV boxset multi-disc tracking state",
        "responses": { "200": { "description": "Boxsets array" } }
      }
    },
    "/api/boxset/reset": {
      "post": {
        "summary": "Reset TV boxset episode tracker for a show/season",
        "parameters": [
          { "name": "show", "in": "query", "required": true, "schema": { "type": "string" } },
          { "name": "season", "in": "query", "required": false, "schema": { "type": "integer", "default": 1 } }
        ],
        "responses": { "200": { "description": "Reset status confirmation" } }
      }
    },
    "/api/thumbnail": {
      "get": {
        "summary": "Generate thumbnail frame image from DVD title",
        "parameters": [
          { "name": "title", "in": "query", "required": false, "schema": { "type": "integer", "default": 1 } },
          { "name": "time", "in": "query", "required": false, "schema": { "type": "number", "default": 120.0 } },
          { "name": "drive", "in": "query", "required": false, "schema": { "type": "string" } }
        ],
        "responses": {
          "200": {
            "description": "Thumbnail JPEG image bytes",
            "content": { "image/jpeg": {} }
          }
        }
      }
    },
    "/api/benchmark": {
      "post": {
        "summary": "Run optical drive read speed benchmark",
        "parameters": [
          { "name": "drive", "in": "query", "required": false, "schema": { "type": "string" } }
        ],
        "responses": { "200": { "description": "Drive benchmark performance metrics report" } }
      }
    },
    "/api/pool/status": {
      "get": {
        "summary": "List all optical drives in pool and their status",
        "responses": { "200": { "description": "Drive pool statuses array" } }
      }
    },
    "/api/drives": {
      "get": {
        "summary": "Detect and list physical optical drive letters",
        "responses": { "200": { "description": "Drive letters array" } }
      }
    },
    "/api/health": {
      "get": {
        "summary": "Appliance health check and status",
        "responses": { "200": { "description": "Appliance health status JSON" } }
      }
    }
  }
}"#;

/// Returns the OpenAPI v3 JSON specification string.
pub fn generate_openapi_spec() -> &'static str {
    OPENAPI_V3_JSON
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_openapi_spec_is_valid_v3_json_with_core_paths() {
        let raw = generate_openapi_spec();
        let doc: serde_json::Value = serde_json::from_str(raw).expect("OpenAPI JSON must be valid");
        assert_eq!(doc["openapi"], "3.0.0");
        assert!(doc["info"]["title"].as_str().is_some());
        let paths = doc["paths"].as_object().expect("paths must be an object");
        for expected in [
            "/api/status",
            "/api/events",
            "/api/openapi.json",
            "/api/history",
            "/api/rip",
            "/api/cancel",
            "/api/eject",
            "/api/health",
        ] {
            assert!(
                paths.contains_key(expected),
                "Missing expected OpenAPI path: {}",
                expected
            );
        }
    }
}
