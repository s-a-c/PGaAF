# pgaaf-surface-mcp (`src`)

## Overview
Implements the Model Context Protocol (MCP `2026-07-28`) JSON-RPC 2.0 server surface (`pgaaf-surface-mcp`) for PGaAF. It manages principal- and epoch-bound MCP sessions with per-session causal-token tracking, enforces the `4_000`-token budget on core `tools/list` responses with progressive extended-tier discovery (`pgaaf_discover_tools`, `pgaaf_invoke_tool`), exposes `pgaaf://` resources, and executes asynchronous MCP Tasks (`tasks/get`, `tasks/list`, `tasks/result`, `tasks/cancel`) with caller-scoped `notifications/tasks/status` broadcasts and immediate policy-epoch eviction.

## Interface
- Constants & surface identity (`lib.rs`):
  - `MCP_PROTOCOL_VERSION` (`"2026-07-28"`), `MCP_CORE_TOKEN_CAP` (`4_000`)
  - `surface_id() -> &'static str` (returns `"mcp"`)
  - `is_mcp_error(err: &ProblemDetails) -> bool`
  - `accepts_envelope(env: &SurfaceEnvelope) -> bool`
- Public types (`types.rs`, re-exported at crate root):
  - `CAUSAL_TOKEN_META_KEY` (`"pgaaf.causalToken"`)
  - `McpSession`
  - `McpDispatchResult { response: Value, session_id: Option<String>, http_status: u16 }`
  - `McpTaskStatus` (`Working`, `Completed`, `Failed`, `Cancelled` — methods `as_str`, `is_terminal`)
  - `ScopedTaskNotification` (`matches_auth`)
- Server (`lib.rs`):
  - `McpServer::new(backend: Arc<dyn SurfaceBackend>) -> Self`
  - `async fn McpServer::handle_jsonrpc(&self, auth: &AuthContext, session_id: Option<&str>, request: Value) -> McpDispatchResult` supporting JSON-RPC methods: `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/read`, `tasks/get`, `tasks/list`, `tasks/result`, `tasks/cancel`
  - `McpServer::subscribe_task_notifications(&self) -> broadcast::Receiver<ScopedTaskNotification>`
  - `McpServer::subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)>`
  - `async fn McpServer::evict_principal_below_epoch(&self, principal_id: PrincipalId, min_epoch: i64) -> usize`
  - `async fn McpServer::active_session_count(&self) -> usize`
  - `async fn McpServer::close_session(&self, session_id: &str) -> bool`

## Invariants
- `#![forbid(unsafe_code)]` is enforced at crate root.
- When `session_id` is provided on non-`initialize` requests, the session must exist and match `(auth.principal_id, auth.tenant_id, auth.app_instance_id)` with `session.policy_epoch >= auth.policy_epoch`. Otherwise it returns HTTP `401` with JSON-RPC error `-32001`.
- `tools/list` queries the `"core"` tier, keeps `command` and `query` operations, and appends `pgaaf_discover_tools` and `pgaaf_invoke_tool` `[lib.rs:McpServer::handle_tools_list]`.
- `tools/list` fails with HTTP `500` / `-32603` when `estimate_mcp_tokens` exceeds `MCP_CORE_TOKEN_CAP` (`4_000`) `[lib.rs:McpServer::handle_tools_list]`.
- `operation_to_mcp_tool` emits `#/$defs/` references (including `T[]` items) and sets `execution.taskSupport = "optional"` when `op.is_task` is `true` `[types.rs:operation_to_mcp_tool]`.
- `tools/call` authorizes via `backend.discover(auth, "mcp", 3, "all")`, strips `idempotency_key` and `_meta` from command payloads, and defaults `IdempotencyKey` to UUIDv7 `[lib.rs:McpServer::handle_tools_call]`.
- `tools/call` rejects `params.task` with HTTP `400` / `-32602` on queries and on commands where `is_task` is `false` `[lib.rs:McpServer::handle_tools_call]`.
- `tool_error_result` returns HTTP `503` when `err.problem.status == 503` and HTTP `200` otherwise `[types.rs:tool_error_result]`.
- Causal tokens flow through `_meta["pgaaf.causalToken"]` (explicit request token overrides session-cached token). Successful commands update the session's `causal_token` for subsequent queries and `resources/read`.
- `resources/read` requires URIs matching `pgaaf://<schema>/<proc>[/<key>]` (2 or 3 path segments).
- MCP Tasks are strictly scoped to `(tenant_id, app_instance_id, principal_id)` with `task.policy_epoch >= auth.policy_epoch`, clamp TTL to `[1_000, 3_600_000]` ms (default `60_000` ms), prune expired terminal tasks on task operations, disallow cancelling tasks already in a terminal status (`409`), and `tasks/result` awaits the task's `watch` channel until a terminal status is reached (returning HTTP `409` / JSON-RPC `-32000` when `Cancelled`).
- `evict_principal_below_epoch` removes matching sessions, aborts and marks matching tasks `Cancelled`, signals their `watch` channels, removes matching tasks from the in-memory `tasks` table, and broadcasts `(principal_id, min_epoch)` on `policy_evictions`.

## Side Effects
- Maintains in-memory `RwLock<HashMap<...>>` tables for active `McpSession`s and `McpTaskRecord`s.
- Spawns background Tokio tasks (`tokio::spawn`) for async `tools/call` requests with `params.task`, calling `SurfaceBackend::execute_command` and updating session causal tokens upon completion.
- Broadcasts `ScopedTaskNotification` messages on `task_notifications` (capacity 128) and `(PrincipalId, i64)` eviction notices on `policy_evictions` (capacity 64).
- Calls `SurfaceBackend::discover`, `SurfaceBackend::execute_command`, and `SurfaceBackend::execute_query`.

## Verification
- Run: `cargo test -p pgaaf-surface-mcp`
