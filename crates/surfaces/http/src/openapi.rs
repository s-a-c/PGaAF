use pgaaf_foundation::{DiscoveredOperation, DiscoveryEnvelope};
use serde_json::{Map, Value, json};

/// Converts a PostgreSQL `pg_get_function_identity_arguments` string into a JSON Schema object.
/// Excludes `p_idempotency_key` because commands pass it via the `Idempotency-Key` HTTP header.
pub fn parse_pg_args_to_json_schema(args: &str, exclude_idempotency_key: bool) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();

    for raw_arg in args.split(',') {
        let trimmed = raw_arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let raw_name = parts.next().unwrap_or_default().trim();
        let raw_type = parts.next().unwrap_or("text").trim().to_ascii_lowercase();
        if raw_name.is_empty() {
            continue;
        }
        if exclude_idempotency_key && raw_name == "p_idempotency_key" {
            continue;
        }
        let field_name = raw_name.strip_prefix("p_").unwrap_or(raw_name).to_string();
        let schema = pg_type_to_json_schema(&raw_type);
        properties.insert(field_name.clone(), schema);
        required.push(Value::String(field_name));
    }

    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

fn pg_type_to_json_schema(pg_type: &str) -> Value {
    match pg_type {
        "smallint" | "integer" | "bigint" | "int2" | "int4" | "int8" => json!({"type": "integer"}),
        "boolean" | "bool" => json!({"type": "boolean"}),
        "uuid" => json!({"type": "string", "format": "uuid"}),
        "jsonb" | "json" => json!({"type": "object"}),
        _ => json!({"type": "string"}),
    }
}

/// Projects a live `DiscoveryEnvelope` from `runtime.discover_surface(...)` into an OpenAPI 3.1.0 document.
pub fn project_openapi_3_1(envelope: &DiscoveryEnvelope, server_url: &str) -> Value {
    let mut paths = Map::new();

    paths.insert(
        "/.well-known/oauth-protected-resource".to_string(),
        json!({
            "get": {
                "operationId": "oauthProtectedResourceMetadata",
                "summary": "RFC 9728 OAuth 2.0 Protected Resource Metadata",
                "responses": {
                    "200": {
                        "description": "Protected resource metadata",
                        "content": { "application/json": { "schema": { "type": "object" } } }
                    }
                }
            }
        }),
    );

    paths.insert(
        "/v3/surface".to_string(),
        json!({
            "get": {
                "operationId": "discoverSurface",
                "summary": "Discover authorized surface contracts and error catalog",
                "security": [{ "bearerAuth": [] }],
                "responses": {
                    "200": {
                        "description": "DiscoveryEnvelope",
                        "content": { "application/json": { "schema": { "type": "object" } } }
                    },
                    "default": { "$ref": "#/components/responses/ProblemError" }
                }
            }
        }),
    );

    for op in &envelope.operations {
        add_operation_paths(&mut paths, op);
    }

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "PGaAF v3 Gateway API",
            "version": envelope.schema_version,
            "x-pgaaf-policy-epoch": envelope.policy_epoch
        },
        "servers": [{ "url": server_url }],
        "paths": paths,
        "components": {
            "securitySchemes": {
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "bearerFormat": "JWT"
                }
            },
            "schemas": {
                "ProblemDetails": {
                    "type": "object",
                    "required": ["type", "title", "status", "detail", "correlation_id"],
                    "properties": {
                        "type": { "type": "string" },
                        "title": { "type": "string" },
                        "status": { "type": "integer" },
                        "cli_exit_code": { "type": "integer" },
                        "mcp_is_error": { "type": "boolean" },
                        "retryable": { "type": "boolean" },
                        "detail": { "type": "string" },
                        "correlation_id": { "type": "string" }
                    }
                }
            },
            "responses": {
                "ProblemError": {
                    "description": "RFC 9457 redacted problem details",
                    "content": {
                        "application/problem+json": {
                            "schema": { "$ref": "#/components/schemas/ProblemDetails" }
                        }
                    }
                }
            }
        }
    })
}

fn add_operation_paths(paths: &mut Map<String, Value>, op: &DiscoveredOperation) {
    match op.primitive.as_str() {
        "command" => {
            let path = format!("/v3/commands/{}", op.contract_id);
            let body_schema = parse_pg_args_to_json_schema(&op.args, true);
            paths.insert(
                path,
                json!({
                    "post": {
                        "operationId": op.contract_id,
                        "summary": op.summary,
                        "security": [{ "bearerAuth": [] }],
                        "parameters": [{
                            "name": "Idempotency-Key",
                            "in": "header",
                            "required": true,
                            "schema": { "type": "string" }
                        }],
                        "requestBody": {
                            "required": true,
                            "content": {
                                "application/json": { "schema": body_schema }
                            }
                        },
                        "responses": {
                            "200": {
                                "description": "Command receipt (idempotent replay)",
                                "headers": {
                                    "X-Pg-Commit-Token": {
                                        "schema": { "type": "string" }
                                    }
                                },
                                "content": { "application/json": { "schema": { "type": "object" } } }
                            },
                            "201": {
                                "description": "Command receipt (new commit)",
                                "headers": {
                                    "X-Pg-Commit-Token": {
                                        "schema": { "type": "string" }
                                    }
                                },
                                "content": { "application/json": { "schema": { "type": "object" } } }
                            },
                            "202": {
                                "description": "Command task accepted (derived Task with event)",
                                "headers": {
                                    "X-Pg-Commit-Token": {
                                        "schema": { "type": "string" }
                                    }
                                },
                                "content": { "application/json": { "schema": { "type": "object" } } }
                            },
                            "default": { "$ref": "#/components/responses/ProblemError" }
                        }
                    }
                }),
            );
        }
        "query" => {
            let query_path = format!("/v3/queries/{}", op.contract_id);
            paths.insert(
                query_path,
                json!({
                    "get": {
                        "operationId": op.contract_id,
                        "summary": op.summary,
                        "security": [{ "bearerAuth": [] }],
                        "parameters": [{
                            "name": "X-Pg-After-Token",
                            "in": "header",
                            "required": false,
                            "schema": { "type": "string" }
                        }],
                        "responses": {
                            "200": {
                                "description": "Query result",
                                "content": { "application/json": { "schema": { "type": "object" } } }
                            },
                            "default": { "$ref": "#/components/responses/ProblemError" }
                        }
                    }
                }),
            );
            if op.is_resource && !op.resource_key_columns.is_empty() {
                let resource_path = format!("/v3/resources/{}/{{key}}", op.contract_id);
                paths.insert(
                    resource_path,
                    json!({
                        "get": {
                            "operationId": format!("{}_resource", op.contract_id),
                            "summary": format!("Read resource for {}", op.contract_id),
                            "security": [{ "bearerAuth": [] }],
                            "parameters": [
                                {
                                    "name": "key",
                                    "in": "path",
                                    "required": true,
                                    "schema": { "type": "string" }
                                },
                                {
                                    "name": "X-Pg-After-Token",
                                    "in": "header",
                                    "required": false,
                                    "schema": { "type": "string" }
                                }
                            ],
                            "responses": {
                                "200": {
                                    "description": "Resource representation",
                                    "content": { "application/json": { "schema": { "type": "object" } } }
                                },
                                "default": { "$ref": "#/components/responses/ProblemError" }
                            }
                        }
                    }),
                );
            }
        }
        "event" => {
            let event_path = format!("/v3/events/{}", op.contract_id);
            paths.insert(
                event_path,
                json!({
                    "get": {
                        "operationId": op.contract_id,
                        "summary": op.summary,
                        "security": [{ "bearerAuth": [] }],
                        "responses": {
                            "200": {
                                "description": "Server-Sent Events stream",
                                "content": { "text/event-stream": { "schema": { "type": "string" } } }
                            },
                            "default": { "$ref": "#/components/responses/ProblemError" }
                        }
                    }
                }),
            );
        }
        _ => {}
    }
}
