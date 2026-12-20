use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::extract::multipart::Field;
use axum::extract::{
    ConnectInfo, DefaultBodyLimit, Multipart, Path as AxumPath, Query, Request, State,
};
use axum::http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE,
    RANGE, REFERRER_POLICY,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::config::{AppState, SharedDir, StateError, VERSION};

const INDEX_HTML: &str = include_str!("../assets/index.html");
const FAVICON_SVG: &str = include_str!("../assets/icons/landrop.svg");
const DISPOSITION_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/favicon.svg", get(favicon))
        .route("/api/shares", get(api_shares))
        .route("/api/list", get(api_list))
        .route("/api/download", get(api_download))
        .route(
            "/api/upload",
            post(api_upload).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/mkdir", post(api_mkdir))
        .route("/api/admin/state", get(api_admin_state))
        .route("/api/admin/shares", post(api_admin_add))
        .route(
            "/api/admin/shares/{id}",
            axum::routing::patch(api_admin_update).delete(api_admin_remove),
        )
        .fallback(not_found)
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; \
             script-src 'self' 'unsafe-inline'; connect-src 'self'; base-uri 'none'; \
             form-action 'self'; frame-ancestors 'none'",
        ),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn favicon() -> Response {
    (
        [(CONTENT_TYPE, HeaderValue::from_static("image/svg+xml"))],
        FAVICON_SVG,
    )
        .into_response()
}

async fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "页面不存在")
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }

    fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

fn from_state_error(error: StateError) -> ApiError {
    match error {
        StateError::BadRequest(message) => ApiError::bad_request(message),
        StateError::NotFound(message) => ApiError::not_found(message),
        StateError::Conflict(message) => ApiError::conflict(message),
        StateError::Internal(message) => ApiError::internal(message),
    }
}

fn fs_error_message(error: &std::io::Error, context: &str) -> ApiError {
    match error.kind() {
        std::io::ErrorKind::NotFound => ApiError::not_found("文件或目录不存在"),
        std::io::ErrorKind::PermissionDenied => ApiError::forbidden("没有权限访问该文件或目录"),
        _ => {
            eprintln!("LanDrop: {context}: {error}");
            ApiError::internal(format!("{context}失败"))
        }
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
struct PublicShare {
    id: String,
    name: String,
    writable: bool,
}

#[derive(Debug, Serialize)]
struct PublicSharesResponse {
    shares: Vec<PublicShare>,
}

async fn api_shares(State(state): State<Arc<AppState>>) -> Json<PublicSharesResponse> {
    let shares = state
        .shares()
        .into_iter()
        .map(|share| PublicShare {
            id: share.id,
            name: share.name,
            writable: share.writable,
        })
        .collect();
    Json(PublicSharesResponse { shares })
}

#[derive(Debug, Deserialize)]
struct ShareQuery {
    id: String,
    #[serde(default)]
    path: String,
}

#[derive(Debug, Serialize)]
struct ListEntry {
    name: String,
    is_dir: bool,
    size: u64,
    modified: u64,
}

#[derive(Debug, Serialize)]
struct ListResponse {
    entries: Vec<ListEntry>,
}

async fn api_list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ShareQuery>,
) -> Result<Json<ListResponse>, ApiError> {
    let resolved = resolve_existing(&state, &query.id, &query.path).await?;
    let metadata = fs::metadata(&resolved.real)
        .await
        .map_err(|error| fs_error_message(&error, "读取目录信息"))?;
    if !metadata.is_dir() {
        return Err(ApiError::bad_request("这不是一个文件夹"));
    }

    let mut reader = fs::read_dir(&resolved.real)
        .await
        .map_err(|error| fs_error_message(&error, "读取目录"))?;
    let mut entries = Vec::new();
    loop {
        let entry = match reader.next_entry().await {
            Ok(Some(entry)) => entry,
            Ok(None) => break,
            Err(error) => return Err(fs_error_message(&error, "读取目录")),
        };
        // Non-UTF-8 names cannot be represented faithfully in JSON. Skip them
        // instead of returning a lossy name that would point at another file.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if is_upload_temp(&name) {
            continue;
        }

        let Ok(canonical) = fs::canonicalize(entry.path()).await else {
            continue;
        };
        let canonical = simplify_path(canonical);
        if !is_within(&resolved.root, &canonical) {
            continue;
        }
        let Ok(metadata) = fs::metadata(&canonical).await else {
            continue;
        };
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
            .unwrap_or(0);
        entries.push(ListEntry {
            name,
            is_dir: metadata.is_dir(),
            size: metadata.len(),
            modified,
        });
    }

    entries.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(Json(ListResponse { entries }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeResult {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

/// Parse a single HTTP byte range. Malformed or multi-range headers are ignored
/// (the full representation is returned), as permitted by RFC 9110.
pub fn parse_range(value: Option<&str>, len: u64) -> RangeResult {
    let Some(value) = value else {
        return RangeResult::Full;
    };
    let Some(spec) = value.trim().strip_prefix("bytes=") else {
        return RangeResult::Full;
    };
    let spec = spec.trim();
    if spec.is_empty() || spec.contains(',') {
        return RangeResult::Full;
    }
    let Some((start_text, end_text)) = spec.split_once('-') else {
        return RangeResult::Full;
    };
    let start_text = start_text.trim();
    let end_text = end_text.trim();

    if start_text.is_empty() {
        if end_text.is_empty() {
            return RangeResult::Full;
        }
        let Ok(suffix) = end_text.parse::<u64>() else {
            return RangeResult::Full;
        };
        if suffix == 0 || len == 0 {
            return RangeResult::Unsatisfiable;
        }
        return RangeResult::Partial {
            start: len.saturating_sub(suffix),
            end: len - 1,
        };
    }

    let Ok(start) = start_text.parse::<u64>() else {
        return RangeResult::Full;
    };
    if start >= len {
        return RangeResult::Unsatisfiable;
    }
    if end_text.is_empty() {
        return RangeResult::Partial {
            start,
            end: len - 1,
        };
    }
    let Ok(end) = end_text.parse::<u64>() else {
        return RangeResult::Full;
    };
    if end < start {
        return RangeResult::Unsatisfiable;
    }
    RangeResult::Partial {
        start,
        end: end.min(len - 1),
    }
}

async fn api_download(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ShareQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let resolved = resolve_existing(&state, &query.id, &query.path).await?;
    let metadata = fs::metadata(&resolved.real)
        .await
        .map_err(|error| fs_error_message(&error, "读取文件信息"))?;
    if metadata.is_dir() {
        return Err(ApiError::bad_request("文件夹不能直接下载"));
    }
    if !metadata.is_file() {
        return Err(ApiError::bad_request("该路径不是普通文件"));
    }

    let mut file = File::open(&resolved.real)
        .await
        .map_err(|error| fs_error_message(&error, "打开文件"))?;
    let len = file
        .metadata()
        .await
        .map_err(|error| fs_error_message(&error, "读取文件信息"))?
        .len();
    let range_header = headers.get(RANGE).and_then(|value| value.to_str().ok());
    let range = parse_range(range_header, len);

    let filename = resolved
        .candidate
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("download");
    let disposition = content_disposition(filename);

    if range == RangeResult::Unsatisfiable {
        let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
        response.headers_mut().insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes */{len}"))
                .map_err(|_| ApiError::internal("无法生成响应头"))?,
        );
        response
            .headers_mut()
            .insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        return Ok(response);
    }

    let (status, start, count) = match range {
        RangeResult::Full => (StatusCode::OK, 0, len),
        RangeResult::Partial { start, end } => {
            (StatusCode::PARTIAL_CONTENT, start, end - start + 1)
        }
        RangeResult::Unsatisfiable => unreachable!(),
    };
    if start > 0 {
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|error| fs_error_message(&error, "定位文件"))?;
    }
    let stream = ReaderStream::new(file.take(count));
    let mut response = Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/octet-stream")
        .header(CONTENT_LENGTH, count.to_string())
        .header(ACCEPT_RANGES, "bytes")
        .header(
            CONTENT_DISPOSITION,
            HeaderValue::from_str(&disposition)
                .map_err(|_| ApiError::internal("无法生成下载文件名"))?,
        )
        .body(Body::from_stream(stream))
        .map_err(|_| ApiError::internal("无法生成下载响应"))?;
    if let RangeResult::Partial { start, end } = range {
        response.headers_mut().insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{len}"))
                .map_err(|_| ApiError::internal("无法生成响应头"))?,
        );
    }
    Ok(response)
}

#[derive(Debug, Deserialize)]
struct UploadQuery {
    id: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Debug, Serialize)]
struct UploadResponse {
    uploaded: Vec<String>,
}

async fn api_upload(
    State(state): State<Arc<AppState>>,
    Query(query): Query<UploadQuery>,
    mut multipart: Multipart,
) -> Result<Json<UploadResponse>, ApiError> {
    let resolved = resolve_existing(&state, &query.id, &query.path).await?;
    if !resolved.share.writable {
        return Err(ApiError::forbidden("这个共享目录是只读的，未允许上传"));
    }
    let metadata = fs::metadata(&resolved.real)
        .await
        .map_err(|error| fs_error_message(&error, "读取上传目录"))?;
    if !metadata.is_dir() {
        return Err(ApiError::bad_request("上传目标不是文件夹"));
    }

    let mut uploaded = Vec::new();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => return Err(ApiError::bad_request("上传数据格式错误或连接已中断")),
        };
        let Some(raw_name) = field.file_name().map(str::to_owned) else {
            continue;
        };
        let Some(name) = sanitize_filename(&raw_name) else {
            return Err(ApiError::bad_request(format!(
                "文件名不合法：{}",
                raw_name
                    .chars()
                    .take(80)
                    .map(|c| if c.is_control() { '?' } else { c })
                    .collect::<String>()
            )));
        };
        let target = resolved.real.join(&name);

        match fs::symlink_metadata(&target).await {
            Ok(existing) => {
                if !query.overwrite {
                    return Err(ApiError::conflict(format!(
                        "同名文件或文件夹已存在：{name}"
                    )));
                }
                if existing.is_dir() && !existing.file_type().is_symlink() {
                    return Err(ApiError::conflict(format!(
                        "同名文件夹已存在，无法覆盖：{name}"
                    )));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(fs_error_message(&error, "检查目标文件")),
        }

        let mut field = field;
        save_upload_field(&mut field, &resolved.real, &target, &name, query.overwrite).await?;
        uploaded.push(name);
    }

    if uploaded.is_empty() {
        return Err(ApiError::bad_request("没有收到要上传的文件"));
    }
    Ok(Json(UploadResponse { uploaded }))
}

async fn save_upload_field(
    field: &mut Field<'_>,
    directory: &Path,
    target: &Path,
    name: &str,
    overwrite: bool,
) -> Result<(), ApiError> {
    if overwrite {
        let temp_path = directory.join(format!(".landrop-upload-{}.part", Uuid::new_v4().simple()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .await
            .map_err(|error| fs_error_message(&error, "创建临时上传文件"))?;
        if let Err(error) = stream_field_to_file(field, &mut file).await {
            drop(file);
            let _ = fs::remove_file(&temp_path).await;
            return Err(error);
        }
        if file.flush().await.is_err() {
            drop(file);
            let _ = fs::remove_file(&temp_path).await;
            return Err(ApiError::internal("写入上传文件失败"));
        }
        drop(file);
        if let Err(error) = fs::remove_file(target).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            let _ = fs::remove_file(&temp_path).await;
            return Err(fs_error_message(&error, "覆盖已有文件"));
        }
        if let Err(error) = fs::rename(&temp_path, target).await {
            let _ = fs::remove_file(&temp_path).await;
            return Err(fs_error_message(&error, "完成上传"));
        }
        return Ok(());
    }

    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .await
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(ApiError::conflict(format!(
                "同名文件或文件夹已存在：{name}"
            )));
        }
        Err(error) => return Err(fs_error_message(&error, "创建上传文件")),
    };
    if let Err(error) = stream_field_to_file(field, &mut file).await {
        drop(file);
        let _ = fs::remove_file(target).await;
        return Err(error);
    }
    if file.flush().await.is_err() {
        drop(file);
        let _ = fs::remove_file(target).await;
        return Err(ApiError::internal("写入上传文件失败"));
    }
    Ok(())
}

async fn stream_field_to_file(field: &mut Field<'_>, file: &mut File) -> Result<(), ApiError> {
    loop {
        match field.chunk().await {
            Ok(Some(chunk)) => {
                if file.write_all(&chunk).await.is_err() {
                    return Err(ApiError::internal("写入上传文件失败，请检查磁盘空间"));
                }
            }
            Ok(None) => return Ok(()),
            Err(_) => return Err(ApiError::bad_request("上传中断或表单格式错误")),
        }
    }
}

#[derive(Debug, Deserialize)]
struct MkdirRequest {
    name: String,
}

#[derive(Debug, Serialize)]
struct MkdirResponse {
    name: String,
}

async fn api_mkdir(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ShareQuery>,
    Json(request): Json<MkdirRequest>,
) -> Result<(StatusCode, Json<MkdirResponse>), ApiError> {
    let resolved = resolve_existing(&state, &query.id, &query.path).await?;
    if !resolved.share.writable {
        return Err(ApiError::forbidden("这个共享目录是只读的，未允许修改"));
    }
    let metadata = fs::metadata(&resolved.real)
        .await
        .map_err(|error| fs_error_message(&error, "读取目录"))?;
    if !metadata.is_dir() {
        return Err(ApiError::bad_request("只能在这里的文件夹中新建文件夹"));
    }
    let raw_name = request.name.trim();
    if raw_name.contains(['/', '\\']) {
        return Err(ApiError::bad_request("文件夹名称不能包含路径分隔符"));
    }
    let name = sanitize_filename(raw_name).ok_or_else(|| {
        ApiError::bad_request("文件夹名称不合法（不能包含 / \\ : * ? \" < > | 等字符）")
    })?;
    let target = resolved.real.join(&name);
    match fs::create_dir(&target).await {
        Ok(()) => Ok((StatusCode::CREATED, Json(MkdirResponse { name }))),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(ApiError::conflict("同名文件或文件夹已存在"))
        }
        Err(error) => Err(fs_error_message(&error, "新建文件夹")),
    }
}

// ---------------------------------------------------------------------------
// Local admin API
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
struct AdminShare {
    id: String,
    name: String,
    path: String,
    writable: bool,
    available: bool,
}

#[derive(Debug, Serialize)]
struct AdminStateResponse {
    shares: Vec<AdminShare>,
    access_urls: Vec<String>,
    local_url: String,
    port: u16,
    version: &'static str,
}

#[derive(Debug, Deserialize)]
struct AdminAddRequest {
    path: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    writable: bool,
}

#[derive(Debug, Deserialize)]
struct AdminPatchRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    writable: Option<bool>,
}

async fn admin_share_view(share: SharedDir) -> AdminShare {
    let available = fs::metadata(&share.path)
        .await
        .map(|metadata| metadata.is_dir())
        .unwrap_or(false);
    AdminShare {
        id: share.id,
        name: share.name,
        path: share.path.to_string_lossy().into_owned(),
        writable: share.writable,
        available,
    }
}

async fn api_admin_state(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<AdminStateResponse>, ApiError> {
    require_admin(&state, &headers, &peer)?;
    let mut shares = Vec::new();
    for share in state.shares() {
        shares.push(admin_share_view(share).await);
    }
    Ok(Json(AdminStateResponse {
        shares,
        access_urls: state.access_urls(),
        local_url: state.local_base_url(),
        port: state.port(),
        version: VERSION,
    }))
}

async fn api_admin_add(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<AdminAddRequest>,
) -> Result<(StatusCode, Json<AdminShare>), ApiError> {
    require_admin(&state, &headers, &peer)?;
    let share = state
        .add_share(&request.path, request.name.as_deref(), request.writable)
        .map_err(from_state_error)?;
    Ok((StatusCode::CREATED, Json(admin_share_view(share).await)))
}

async fn api_admin_update(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<AdminPatchRequest>,
) -> Result<Json<AdminShare>, ApiError> {
    require_admin(&state, &headers, &peer)?;
    let share = state
        .update_share(&id, request.name.as_deref(), request.writable)
        .map_err(from_state_error)?;
    Ok(Json(admin_share_view(share).await))
}

async fn api_admin_remove(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, ApiError> {
    require_admin(&state, &headers, &peer)?;
    state.remove_share(&id).map_err(from_state_error)?;
    Ok(StatusCode::NO_CONTENT)
}

fn require_admin(state: &AppState, headers: &HeaderMap, peer: &SocketAddr) -> Result<(), ApiError> {
    if !peer.ip().is_loopback() {
        return Err(ApiError::forbidden("管理功能仅限这台电脑本机访问"));
    }
    let Some(token) = headers
        .get("x-landrop-token")
        .and_then(|value| value.to_str().ok())
    else {
        return Err(ApiError::forbidden("缺少管理凭证"));
    };
    if !constant_time_eq(token.as_bytes(), state.token().as_bytes()) {
        return Err(ApiError::forbidden(
            "管理凭证无效或已过期，请从桌面程序重新打开管理页面",
        ));
    }
    Ok(())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (left, right)| acc | (left ^ right))
        == 0
}

// ---------------------------------------------------------------------------
// Path and filename safety
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct Resolved {
    share: SharedDir,
    root: PathBuf,
    candidate: PathBuf,
    real: PathBuf,
}

async fn resolve_existing(
    state: &AppState,
    id: &str,
    relative: &str,
) -> Result<Resolved, ApiError> {
    let share = state
        .share(id)
        .ok_or_else(|| ApiError::not_found("共享目录不存在或已停止共享"))?;
    let root = match fs::canonicalize(&share.path).await {
        Ok(path) => simplify_path(path),
        Err(_) => return Err(ApiError::not_found("共享目录当前不可用")),
    };
    match fs::metadata(&root).await {
        Ok(metadata) if metadata.is_dir() => {}
        _ => return Err(ApiError::not_found("共享目录当前不可用")),
    }
    let candidate = safe_join(&root, relative)?;
    let real = match fs::canonicalize(&candidate).await {
        Ok(path) => simplify_path(path),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(ApiError::forbidden("没有权限访问该文件或目录"));
        }
        Err(_) => return Err(ApiError::not_found("文件或目录不存在")),
    };
    if !is_within(&root, &real) {
        return Err(ApiError::forbidden("禁止访问共享目录之外的路径"));
    }
    Ok(Resolved {
        share,
        root,
        candidate,
        real,
    })
}

/// Turn a browser-supplied relative path into a child of `root`.
///
/// Parent components, absolute paths, prefixes and NUL bytes are rejected. The
/// caller must still canonicalize the result and check that it stays inside the
/// root, because a symlink or Windows junction can otherwise escape.
fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, ApiError> {
    if relative.contains('\0') {
        return Err(ApiError::bad_request("路径包含非法字符"));
    }
    let mut output = root.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => {
                #[cfg(windows)]
                if let Some(text) = part.to_str()
                    && (text.ends_with([' ', '.'])
                        || text.contains(':')
                        || is_reserved_device_name(text))
                {
                    return Err(ApiError::bad_request("路径包含不合法的文件名"));
                }
                output.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ApiError::bad_request("路径不能跳出共享目录"));
            }
        }
    }
    Ok(output)
}

fn simplify_path(path: PathBuf) -> PathBuf {
    dunce::simplified(&path).to_path_buf()
}

pub fn is_within(root: &Path, candidate: &Path) -> bool {
    #[cfg(windows)]
    {
        let normalize = |path: &Path| {
            path.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        };
        let root = normalize(root);
        let candidate = normalize(candidate);
        if root.is_empty() {
            return false;
        }
        candidate == root
            || candidate
                .strip_prefix(&root)
                .is_some_and(|rest| rest.starts_with('\\'))
    }
    #[cfg(not(windows))]
    {
        candidate == root || candidate.starts_with(root)
    }
}

fn is_upload_temp(name: &str) -> bool {
    name.starts_with(".landrop-upload-") && name.ends_with(".part")
}

/// Validate a name that should become a single file or directory entry on
/// both Windows and Linux. Path prefixes are stripped first because browsers
/// sometimes include a fake path (for example `C:\fakepath\photo.jpg`).
pub fn sanitize_filename(raw: &str) -> Option<String> {
    let name = raw.rsplit(['/', '\\']).next()?;
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    if name.chars().count() > 240 || name.contains('\0') {
        return None;
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return None;
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return None;
    }
    if is_reserved_device_name(name) {
        return None;
    }
    Some(name.to_owned())
}

fn is_reserved_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn content_disposition(filename: &str) -> String {
    let fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() && !matches!(c, '"' | '\\' | ';' | '%') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let fallback = if fallback.is_empty() {
        "download".to_owned()
    } else {
        fallback
    };
    format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{}",
        utf8_percent_encode(filename, DISPOSITION_ENCODE_SET)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_parser_handles_common_forms() {
        assert_eq!(parse_range(None, 100), RangeResult::Full);
        assert_eq!(
            parse_range(Some("bytes=0-9"), 100),
            RangeResult::Partial { start: 0, end: 9 }
        );
        assert_eq!(
            parse_range(Some("bytes=90-"), 100),
            RangeResult::Partial { start: 90, end: 99 }
        );
        assert_eq!(
            parse_range(Some("bytes=-10"), 100),
            RangeResult::Partial { start: 90, end: 99 }
        );
        assert_eq!(
            parse_range(Some("bytes=-500"), 100),
            RangeResult::Partial { start: 0, end: 99 }
        );
        assert_eq!(
            parse_range(Some("bytes=50-500"), 100),
            RangeResult::Partial { start: 50, end: 99 }
        );
        assert_eq!(
            parse_range(Some("bytes=100-"), 100),
            RangeResult::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=5-1"), 100),
            RangeResult::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=-0"), 100),
            RangeResult::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=0-0"), 0),
            RangeResult::Unsatisfiable
        );
        assert_eq!(parse_range(Some("items=0-1"), 100), RangeResult::Full);
        assert_eq!(parse_range(Some("bytes=0-1,4-5"), 100), RangeResult::Full);
        assert_eq!(parse_range(Some("bytes=abc"), 100), RangeResult::Full);
    }

    #[test]
    fn safe_join_blocks_escape_attempts() {
        let root = std::env::temp_dir().join("landrop-root");
        assert!(safe_join(&root, "photos/2026/a.jpg").is_ok());
        assert!(safe_join(&root, "").is_ok());
        assert!(safe_join(&root, "../outside").is_err());
        assert!(safe_join(&root, "photos/../../outside").is_err());
        assert!(safe_join(&root, "/etc/passwd").is_err());
        assert!(safe_join(&root, "a\0b").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn safe_join_blocks_windows_escape_attempts() {
        let root = Path::new(r"C:\shared");
        assert!(safe_join(root, r"..\outside").is_err());
        assert!(safe_join(root, r"C:\Windows").is_err());
        assert!(safe_join(root, r"\Windows").is_err());
        assert!(safe_join(root, "CON").is_err());
        assert!(safe_join(root, "folder/file.txt:secret").is_err());
        assert!(safe_join(root, "folder/trailing.").is_err());
        assert!(safe_join(root, r"folder\file.txt").is_ok());
    }

    #[test]
    fn upload_names_are_sanitized() {
        assert_eq!(sanitize_filename("photo.jpg").as_deref(), Some("photo.jpg"));
        assert_eq!(
            sanitize_filename(r"C:\fakepath\photo.jpg").as_deref(),
            Some("photo.jpg")
        );
        assert_eq!(sanitize_filename("../../evil.txt"), Some("evil.txt".into()));
        assert_eq!(
            sanitize_filename("中文 文件.txt").as_deref(),
            Some("中文 文件.txt")
        );
        assert!(sanitize_filename("..").is_none());
        assert!(sanitize_filename(".").is_none());
        assert!(sanitize_filename("").is_none());
        assert!(sanitize_filename("CON.txt").is_none());
        assert!(sanitize_filename("bad:name.txt").is_none());
        assert!(sanitize_filename("trailing.").is_none());
        assert!(sanitize_filename("line\nbreak").is_none());
    }

    #[test]
    fn content_disposition_encodes_unicode() {
        let value = content_disposition("报告 2026.pdf");
        assert!(value.contains("filename=\"__ 2026.pdf\""));
        assert!(value.contains("filename*=UTF-8''%E6%8A%A5%E5%91%8A%202026.pdf"));
        assert!(content_disposition("a\";b.pdf").starts_with("attachment; filename=\"a__b.pdf\""));
    }

    #[test]
    fn within_check_is_component_aware() {
        #[cfg(not(windows))]
        {
            assert!(is_within(
                Path::new("/tmp/share"),
                Path::new("/tmp/share/a")
            ));
            assert!(!is_within(
                Path::new("/tmp/share"),
                Path::new("/tmp/share-evil/a")
            ));
            assert!(is_within(Path::new("/tmp/share"), Path::new("/tmp/share")));
        }
    }

    #[test]
    fn upload_temp_files_are_hidden() {
        assert!(is_upload_temp(".landrop-upload-abc.part"));
        assert!(!is_upload_temp("report.part"));
        assert!(!is_upload_temp(".landrop-upload-abc.txt"));
    }
}
