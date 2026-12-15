//! MCP（Model Context Protocol）门面：在应用进程内、复用同一个 CoolapkClient。
//!
//! 只实现 Streamable HTTP 传输里 MCP 客户端实际用到的子集：POST /mcp 上的
//! initialize / ping / tools/list / tools/call 与通知。不启用服务器到客户端的 SSE 流
//! （GET 返回 405），也不维护会话状态，因此内存占用只有工具表本身。
//!
//! 安全模型与 REST 接口一致：仅监听 127.0.0.1、校验 Host 与 Origin、必须携带
//! Authorization: Bearer <token>；工具按授权范围过滤，调用复用同一套限流与审计。

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};

use super::http::{authorize_tcp, ApiError, Auth, BridgeCtx};
use super::tools;

/// 支持协商的 MCP 协议版本，新的在前。
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const LATEST_PROTOCOL_VERSION: &str = "2025-06-18";
/// 发帖支持最多 9 张、单张 8 MB、合计 20 MB 的 base64 图片，膨胀后约 27 MB，
/// 因此请求体上限放宽到 32 MiB；平板端更推荐用 imagePaths 传本机路径。
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

pub fn build_router(ctx: Arc<BridgeCtx>) -> Router {
    Router::new()
        .route("/mcp", post(handle_post).get(handle_get).delete(handle_delete))
        // axum 默认 body 上限 2 MB，发帖图片必须显式放宽，否则大图在进入 handler 前就被 413。
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(ctx)
}

async fn handle_get(State(ctx): State<Arc<BridgeCtx>>, headers: HeaderMap) -> Response {
    if let Err(error) = authorize_tcp(&ctx, &headers) {
        return error.into_response();
    }
    // 不提供服务端主动推送流；MCP 客户端收到 405 会退回纯请求/响应模式。
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST, DELETE")], "").into_response()
}

async fn handle_delete(State(ctx): State<Arc<BridgeCtx>>, headers: HeaderMap) -> Response {
    if let Err(error) = authorize_tcp(&ctx, &headers) {
        return error.into_response();
    }
    // 无会话状态，收到会话结束请求直接确认。
    StatusCode::NO_CONTENT.into_response()
}

async fn handle_post(State(ctx): State<Arc<BridgeCtx>>, headers: HeaderMap, body: Bytes) -> Response {
    let auth = match authorize_tcp(&ctx, &headers) {
        Ok(auth) => auth,
        Err(error) => return error.into_response(),
    };
    if !is_json_content_type(&headers) {
        return rpc_error(None, -32600, "Content-Type 必须为 application/json");
    }
    if body.len() > MAX_BODY_BYTES {
        return rpc_error(None, -32600, "请求体过大");
    }
    let payload: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(_) => return rpc_error(None, -32700, "JSON 解析失败"),
    };
    let Value::Object(request) = payload else {
        return rpc_error(None, -32600, "只接受单个 JSON-RPC 对象");
    };
    if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return rpc_error(request.get("id").cloned(), -32600, "jsonrpc 必须为 2.0");
    }
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return rpc_error(request.get("id").cloned(), -32600, "缺少 method");
    };
    let Some(id) = request.get("id").cloned() else {
        // 通知（notifications/initialized 等）不需要响应。
        return StatusCode::ACCEPTED.into_response();
    };
    let params = request.get("params").cloned().unwrap_or(Value::Null);

    match method {
        "initialize" => rpc_result(id, initialize_result(&params)),
        "ping" => rpc_result(id, json!({})),
        "tools/list" => rpc_result(id, tools_list(&auth)),
        "tools/call" => tools_call(&ctx, &auth, id, &params).await,
        "resources/list" => rpc_result(id, json!({ "resources": [] })),
        "prompts/list" => rpc_result(id, json!({ "prompts": [] })),
        other => rpc_error(Some(id), -32601, format!("不支持的方法：{other}")),
    }
}

fn is_json_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| value.to_ascii_lowercase().contains("application/json"))
}

fn initialize_result(params: &Value) -> Value {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(LATEST_PROTOCOL_VERSION);
    let version = if PROTOCOL_VERSIONS.contains(&requested) {
        requested
    } else {
        LATEST_PROTOCOL_VERSION
    };
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "coolapk-desktop",
            "title": "酷安桌面端本地接口",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "instructions": "通过本机酷安桌面客户端访问当前登录账号：只读动态、评论、用户、话题与搜索。所有调用都在本机完成，受授权范围、限流与审计约束；需要人工验证码时返回 captcha_required，请在应用内处理。",
    })
}

fn tools_list(auth: &Auth) -> Value {
    tools::mcp_tools(auth)
}

async fn tools_call(ctx: &BridgeCtx, auth: &Auth, id: Value, params: &Value) -> Response {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return rpc_result(id, tool_error(ApiError::bad_request("arguments 必须是 JSON 对象")));
    }
    match tools::execute_with_audit(ctx, auth, &name, &args, "MCP").await {
        Ok(value) => rpc_result(
            id,
            json!({
                "content": [{ "type": "text", "text": json!({ "code": 200, "data": value, "message": "" }).to_string() }],
                "isError": false,
            }),
        ),
        Err(error) => rpc_result(id, tool_error(error)),
    }
}

fn tool_error(error: ApiError) -> Value {
    let mut payload = json!({
        "code": error.status_code(),
        "message": error.message(),
        "retryable": error.retryable(),
    });
    if let Some(code) = error.error_code() {
        payload["error"] = json!(code);
    }
    if let Some(retry_after) = error.retry_after() {
        payload["retryAfter"] = json!(retry_after);
    }
    json!({
        "content": [{ "type": "text", "text": payload.to_string() }],
        "isError": true,
    })
}

fn rpc_result(id: Value, result: Value) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn rpc_error(id: Option<Value>, code: i64, message: impl Into<String>) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "error": { "code": code, "message": message.into() },
    }))
    .into_response()
}
