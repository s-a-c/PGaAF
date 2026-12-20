use pgaaf_foundation::{DiscoveredOperation, DiscoveryEnvelope, TypeCatalog};
use serde_json::{Map, Value, json};

/// Converts a `DiscoveredOperation`'s `arg_specs` into a JSON Schema object backed by `TypeCatalog`.
/// Excludes `idempotency_key` when `exclude_idempotency_key` is `true` (HTTP passes it via header).
pub fn op_args_to_json_schema(
    op: &DiscoveredOperation,
    catalog: &TypeCatalog,
    exclude_idempotency_key: bool,
) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();

    for spec in &op.arg_specs {
        if exclude_idempotency_key && spec.name == "idempotency_key" {
            continue;
        }
        let schema = if let Some(elem) = spec.type_ref.trim().strip_suffix("[]") {
            if catalog.contains(elem) {
                json!({ "type": "array", "items": { "$ref": format!("#/components/schemas/{elem}") } })
            } else {
                catalog.to_json_schema(&spec.type_ref)
            }
        } else if catalog.contains(&spec.type_ref) {
            json!({ "$ref": format!("#/components/schemas/{}", spec.type_ref.trim()) })
        } else {
            catalog.to_json_schema(&spec.type_ref)
        };
        properties.insert(spec.name.clone(), schema);
        if spec.required {
            required.push(Value::String(spec.name.clone()));
        }
    }

    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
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
        add_operation_paths(&mut paths, op, &envelope.type_catalog);
    }

    let mut schemas = envelope
        .type_catalog
        .defs_for_operations(&envelope.operations);
    schemas.insert(
        "ProblemDetails".to_string(),
        json!({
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
        }),
    );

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
            "schemas": schemas,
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

fn add_operation_paths(
    paths: &mut Map<String, Value>,
    op: &DiscoveredOperation,
    catalog: &TypeCatalog,
) {
    match op.primitive.as_str() {
        "command" => {
            let path = format!("/v3/commands/{}", op.contract_id);
            let body_schema = op_args_to_json_schema(op, catalog, true);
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

#[cfg(test)]
mod tests {
    use super::op_args_to_json_schema;
    use pgaaf_foundation::{DiscoveredOperation, OperationArgSpec, TypeCatalog, TypeCatalogEntry};
    use serde_json::{Map, json};

    #[test]
    fn op_args_to_json_schema_projects_refs_defaults_and_idempotency_flag() {
        let mut catalog = TypeCatalog::new();
        let mut facets = Map::new();
        facets.insert("minimum".into(), json!(0));
        facets.insert("maximum".into(), json!(4));
        catalog.insert(
            "desk.work_priority",
            TypeCatalogEntry {
                kind: "domain".into(),
                base: Some("smallint".into()),
                enum_labels: None,
                facets,
            },
        );
        let op = DiscoveredOperation {
            contract_id: "desk.create_work_item".into(),
            schema: "desk".into(),
            proc: "create_work_item".into(),
            primitive: "command".into(),
            summary: String::new(),
            args: String::new(),
            arg_specs: vec![
                OperationArgSpec {
                    name: "idempotency_key".into(),
                    type_ref: "text".into(),
                    required: true,
                },
                OperationArgSpec {
                    name: "priority".into(),
                    type_ref: "desk.work_priority".into(),
                    required: false,
                },
                OperationArgSpec {
                    name: "item_id".into(),
                    type_ref: "uuid".into(),
                    required: true,
                },
            ],
            returns: "runtime.strict_command_receipt_v1".into(),
            idempotent: true,
            read_only: false,
            is_resource: false,
            resource_key_columns: vec![],
            is_task: true,
            mcp_tier: "core".into(),
        };

        let excluded = op_args_to_json_schema(&op, &catalog, true);
        assert_eq!(excluded["required"], json!(["item_id"]));
        assert_eq!(
            excluded["properties"]["priority"],
            json!({"$ref": "#/components/schemas/desk.work_priority"})
        );
        assert_eq!(
            excluded["properties"]["item_id"],
            json!({"type": "string", "format": "uuid"})
        );
        assert!(excluded["properties"].get("idempotency_key").is_none());

        let included = op_args_to_json_schema(&op, &catalog, false);
        assert_eq!(included["required"], json!(["idempotency_key", "item_id"]));
        assert_eq!(
            included["properties"]["idempotency_key"],
            json!({"type": "string"})
        );
    }
}
