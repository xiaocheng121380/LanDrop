use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use landrop::config::{AppState, Config, SharedDir};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const PHOTOS_ID: &str = "photos01";
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const LAN_PEER: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50));

struct Fixture {
    _temp: TempDir,
    share_root: std::path::PathBuf,
    state: Arc<AppState>,
    app: Router,
    token: String,
}

fn fixture(writable: bool) -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let share_root = temp.path().join("shared");
    std::fs::create_dir_all(&share_root).unwrap();
    let config_path = temp.path().join("config").join("config.json");
    let config = Config {
        port: 23891,
        shares: vec![
            SharedDir {
                id: "cwd00001".into(),
                name: "Launch directory".into(),
                path: std::env::current_dir().unwrap(),
                writable: false,
            },
            SharedDir {
                id: PHOTOS_ID.into(),
                name: "照片".into(),
                path: share_root.clone(),
                writable,
            },
        ],
    };
    std::fs::create_dir_all(config_path.parent().unwrap()).unwrap();
    landrop::config::save_config(&config_path, &config).unwrap();
    let state = Arc::new(AppState::initialize(config_path, 23891).unwrap());
    let app = landrop::web::router(Arc::clone(&state));
    let token = state.token().to_owned();
    Fixture {
        _temp: temp,
        share_root,
        state,
        app,
        token,
    }
}

impl Fixture {
    async fn request(
        &self,
        method: Method,
        uri: &str,
        peer: IpAddr,
        token: Option<&str>,
        content_type: Option<&str>,
        body: Vec<u8>,
    ) -> Response<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(content_type) = content_type {
            builder = builder.header(header::CONTENT_TYPE, content_type);
        }
        if let Some(token) = token {
            builder = builder.header("x-landrop-token", token);
        }
        let mut request = builder.body(Body::from(body)).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 45000)));
        self.app.clone().oneshot(request).await.unwrap()
    }

    async fn get(&self, uri: &str, peer: IpAddr, token: Option<&str>) -> Response<Body> {
        self.request(Method::GET, uri, peer, token, None, Vec::new())
            .await
    }

    async fn get_json(&self, uri: &str) -> (StatusCode, Value) {
        let response = self.get(uri, LAN_PEER, None).await;
        (response.status(), read_json(response).await)
    }

    async fn admin_json(
        &self,
        method: Method,
        uri: &str,
        payload: Option<Value>,
    ) -> (StatusCode, Value) {
        let body = payload
            .map(|value| serde_json::to_vec(&value).unwrap())
            .unwrap_or_default();
        let content_type = if body.is_empty() {
            None
        } else {
            Some("application/json")
        };
        let response = self
            .request(method, uri, LOOPBACK, Some(&self.token), content_type, body)
            .await;
        (response.status(), read_json(response).await)
    }
}

async fn read_json(response: Response<Body>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

async fn read_bytes(response: Response<Body>) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

fn encoded_path(path: &str) -> String {
    utf8_percent_encode(path, NON_ALPHANUMERIC).to_string()
}

fn share_uri(endpoint: &str, path: &str) -> String {
    format!("/api/{endpoint}?id={PHOTOS_ID}&path={}", encoded_path(path))
}

fn multipart(boundary: &str, filename: &str, content: &[u8]) -> (String, Vec<u8>) {
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(content);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (content_type, body)
}

#[tokio::test]
async fn public_share_list_does_not_leak_paths_or_token() {
    let fx = fixture(false);
    let (status, body) = fx.get_json("/api/shares").await;
    assert_eq!(status, StatusCode::OK);
    let shares = body["shares"].as_array().unwrap();
    let photos = shares
        .iter()
        .find(|share| share["id"] == PHOTOS_ID)
        .unwrap();
    assert_eq!(photos["name"], "照片");
    assert_eq!(photos["writable"], false);
    assert!(photos.get("path").is_none());
    assert!(!body.to_string().contains(&fx.token));
    assert!(
        !body
            .to_string()
            .contains(&fx.share_root.to_string_lossy().to_string())
    );
}

#[tokio::test]
async fn admin_api_requires_loopback_and_token() {
    let fx = fixture(false);
    let remote = fx.get("/api/admin/state", LAN_PEER, Some(&fx.token)).await;
    assert_eq!(remote.status(), StatusCode::FORBIDDEN);
    let missing = fx.get("/api/admin/state", LOOPBACK, None).await;
    assert_eq!(missing.status(), StatusCode::FORBIDDEN);
    let wrong = fx.get("/api/admin/state", LOOPBACK, Some("wrong")).await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);

    let response = fx.get("/api/admin/state", LOOPBACK, Some(&fx.token)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let state = read_json(response).await;
    assert_eq!(
        state["local_url"],
        format!("http://127.0.0.1:{}", fx.state.port())
    );
    let shares = state["shares"].as_array().unwrap();
    let photos = shares
        .iter()
        .find(|share| share["id"] == PHOTOS_ID)
        .unwrap();
    assert_eq!(photos["path"], fx.share_root.to_string_lossy().as_ref());
    assert_eq!(photos["available"], true);
}

#[tokio::test]
async fn list_download_and_byte_ranges() {
    let fx = fixture(false);
    std::fs::create_dir(fx.share_root.join("sub")).unwrap();
    std::fs::write(fx.share_root.join("hello.txt"), b"hello world").unwrap();
    std::fs::write(fx.share_root.join("sub").join("child.txt"), b"child").unwrap();
    std::fs::write(fx.share_root.join("报告 2026.txt"), "中文内容".as_bytes()).unwrap();

    let (status, listing) = fx.get_json(&share_uri("list", "")).await;
    assert_eq!(status, StatusCode::OK);
    let entries = listing["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["name"], "sub");
    assert_eq!(entries[0]["is_dir"], true);
    assert_eq!(entries[1]["name"], "hello.txt");
    assert_eq!(entries[1]["is_dir"], false);
    assert_eq!(entries[1]["size"], 11);
    assert!(entries.iter().any(|entry| entry["name"] == "报告 2026.txt"));

    let file_uri = share_uri("download", "hello.txt");
    let response = fx.get(&file_uri, LAN_PEER, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "11");
    assert_eq!(response.headers()[header::ACCEPT_RANGES], "bytes");
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    let disposition = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(disposition.contains("filename=\"hello.txt\""));
    assert!(disposition.contains("filename*=UTF-8''hello.txt"));
    assert_eq!(read_bytes(response).await, b"hello world");

    // Unsupported methods do not accidentally mutate or delete anything.
    let post_download = fx
        .request(Method::POST, &file_uri, LAN_PEER, None, None, Vec::new())
        .await;
    assert_eq!(post_download.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert!(fx.share_root.join("hello.txt").exists());

    // Partial content with an explicit range.
    let mut range_request = Request::builder()
        .method(Method::GET)
        .uri(&file_uri)
        .header(header::RANGE, "bytes=0-4")
        .body(Body::empty())
        .unwrap();
    range_request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(LAN_PEER, 45000)));
    let response = fx.app.clone().oneshot(range_request).await.unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "5");
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 0-4/11");
    assert_eq!(read_bytes(response).await, b"hello");

    // Suffix range.
    let mut suffix_request = Request::builder()
        .method(Method::GET)
        .uri(&file_uri)
        .header(header::RANGE, "bytes=-5")
        .body(Body::empty())
        .unwrap();
    suffix_request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(LAN_PEER, 45000)));
    let response = fx.app.clone().oneshot(suffix_request).await.unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 6-10/11");
    assert_eq!(read_bytes(response).await, b"world");

    // Unsatisfiable range returns 416 with the complete length.
    let mut bad_range = Request::builder()
        .method(Method::GET)
        .uri(&file_uri)
        .header(header::RANGE, "bytes=99-")
        .body(Body::empty())
        .unwrap();
    bad_range
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(LAN_PEER, 45000)));
    let response = fx.app.clone().oneshot(bad_range).await.unwrap();
    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes */11");
    assert!(read_bytes(response).await.is_empty());

    // Unicode filename is encoded in both the URL and Content-Disposition.
    let encoded_uri = share_uri("download", "报告 2026.txt");
    let response = fx.get(&encoded_uri, LAN_PEER, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let disposition = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(disposition.contains("filename*=UTF-8''%E6%8A%A5%E5%91%8A%202026.txt"));
    assert_eq!(
        String::from_utf8(read_bytes(response).await).unwrap(),
        "中文内容"
    );
}

#[tokio::test]
async fn directories_cannot_be_downloaded_and_traversal_is_rejected() {
    let fx = fixture(false);
    std::fs::create_dir(fx.share_root.join("sub")).unwrap();
    let outside = fx.share_root.parent().unwrap().join("outside.txt");
    std::fs::write(&outside, b"secret").unwrap();

    let dir_response = fx.get(&share_uri("download", "sub"), LAN_PEER, None).await;
    assert_eq!(dir_response.status(), StatusCode::BAD_REQUEST);

    let traversal = fx
        .get(&share_uri("download", "../outside.txt"), LAN_PEER, None)
        .await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    let encoded_traversal = fx
        .get(&share_uri("list", "sub/../../"), LAN_PEER, None)
        .await;
    assert_eq!(encoded_traversal.status(), StatusCode::BAD_REQUEST);
    let absolute = fx
        .get(
            &format!(
                "/api/download?id={PHOTOS_ID}&path={}",
                encoded_path("/etc/passwd")
            ),
            LAN_PEER,
            None,
        )
        .await;
    assert_eq!(absolute.status(), StatusCode::BAD_REQUEST);

    let missing = fx
        .get(&share_uri("download", "missing.txt"), LAN_PEER, None)
        .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let unknown_share = fx.get("/api/list?id=notfound&path=", LAN_PEER, None).await;
    assert_eq!(unknown_share.status(), StatusCode::NOT_FOUND);
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_escape_is_hidden_and_blocked() {
    use std::os::unix::fs::symlink;
    let fx = fixture(false);
    let outside = fx.share_root.parent().unwrap().join("outside.txt");
    std::fs::write(&outside, b"secret").unwrap();
    symlink(&outside, fx.share_root.join("escape.txt")).unwrap();
    symlink(
        fx.share_root.parent().unwrap(),
        fx.share_root.join("escape-dir"),
    )
    .unwrap();
    std::fs::write(fx.share_root.join("inside.txt"), b"inside").unwrap();
    symlink(
        fx.share_root.join("inside.txt"),
        fx.share_root.join("inside-link.txt"),
    )
    .unwrap();

    let (status, listing) = fx.get_json(&share_uri("list", "")).await;
    assert_eq!(status, StatusCode::OK);
    let names: Vec<&str> = listing["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"inside.txt"));
    assert!(names.contains(&"inside-link.txt"));
    assert!(!names.contains(&"escape.txt"));
    assert!(!names.contains(&"escape-dir"));

    let escaped = fx
        .get(&share_uri("download", "escape.txt"), LAN_PEER, None)
        .await;
    assert_eq!(escaped.status(), StatusCode::FORBIDDEN);
    let escaped_dir = fx
        .get(&share_uri("list", "escape-dir"), LAN_PEER, None)
        .await;
    assert_eq!(escaped_dir.status(), StatusCode::FORBIDDEN);
    let inside_link = fx
        .get(&share_uri("download", "inside-link.txt"), LAN_PEER, None)
        .await;
    assert_eq!(inside_link.status(), StatusCode::OK);
    assert_eq!(read_bytes(inside_link).await, b"inside");

    // Uploads cannot be redirected through a symlinked directory.
    let writable = fixture(true);
    let outside_dir = writable.share_root.parent().unwrap().join("elsewhere");
    std::fs::create_dir(&outside_dir).unwrap();
    symlink(&outside_dir, writable.share_root.join("link-dir")).unwrap();
    let (content_type, body) = multipart("BOUNDARY", "escape.txt", b"nope");
    let response = writable
        .request(
            Method::POST,
            &share_uri("upload", "link-dir"),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!outside_dir.join("escape.txt").exists());
}

#[tokio::test]
async fn upload_creates_new_file_and_requires_confirmation_to_overwrite() {
    let fx = fixture(true);
    std::fs::create_dir(fx.share_root.join("sub")).unwrap();

    let (content_type, body) = multipart("LANBOUNDARY", "笔记.txt", "第一版".as_bytes());
    let response = fx
        .request(
            Method::POST,
            &share_uri("upload", "sub"),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result = read_json(response).await;
    assert_eq!(result["uploaded"], json!(["笔记.txt"]));
    assert_eq!(
        std::fs::read(fx.share_root.join("sub").join("笔记.txt")).unwrap(),
        "第一版".as_bytes()
    );

    // Re-upload without overwrite is rejected and leaves the original intact.
    let (content_type, body) = multipart("LANBOUNDARY", "笔记.txt", "第二版".as_bytes());
    let response = fx
        .request(
            Method::POST,
            &share_uri("upload", "sub"),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        std::fs::read(fx.share_root.join("sub").join("笔记.txt")).unwrap(),
        "第一版".as_bytes()
    );

    // Explicit overwrite replaces the file and leaves no temp file behind.
    let (content_type, body) = multipart("LANBOUNDARY", "笔记.txt", "第二版".as_bytes());
    let response = fx
        .request(
            Method::POST,
            &format!("{}&overwrite=true", share_uri("upload", "sub")),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read(fx.share_root.join("sub").join("笔记.txt")).unwrap(),
        "第二版".as_bytes()
    );
    let leftovers: Vec<_> = std::fs::read_dir(fx.share_root.join("sub"))
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".landrop-upload-")
        })
        .collect();
    assert!(leftovers.is_empty());

    // A fake browser path is stripped, while traversal in the target directory
    // is rejected before any file is written.
    let (content_type, body) = multipart("LANBOUNDARY", r"C:\fakepath\safe.txt", b"safe");
    let response = fx
        .request(
            Method::POST,
            &share_uri("upload", ""),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(fx.share_root.join("safe.txt").exists());

    let (content_type, body) = multipart("LANBOUNDARY", "bad.txt", b"bad");
    let response = fx
        .request(
            Method::POST,
            &share_uri("upload", "../"),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(!fx.share_root.parent().unwrap().join("bad.txt").exists());

    // Overwrite refuses to replace a directory with a file.
    std::fs::create_dir(fx.share_root.join("folder")).unwrap();
    let (content_type, body) = multipart("LANBOUNDARY", "folder", b"bad");
    let response = fx
        .request(
            Method::POST,
            &format!("{}&overwrite=true", share_uri("upload", "")),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(fx.share_root.join("folder").is_dir());
}

#[tokio::test]
async fn read_only_share_refuses_upload_and_mkdir() {
    let fx = fixture(false);
    let (content_type, body) = multipart("LANBOUNDARY", "a.txt", b"hello");
    let response = fx
        .request(
            Method::POST,
            &share_uri("upload", ""),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!fx.share_root.join("a.txt").exists());

    let folder = fx
        .request(
            Method::POST,
            &format!("/api/mkdir?id={PHOTOS_ID}&path="),
            LAN_PEER,
            None,
            Some("application/json"),
            serde_json::to_vec(&json!({ "name": "new-folder" })).unwrap(),
        )
        .await;
    assert_eq!(folder.status(), StatusCode::FORBIDDEN);
    assert!(!fx.share_root.join("new-folder").exists());
}

#[tokio::test]
async fn mkdir_validates_names_and_conflicts() {
    let fx = fixture(true);
    let mkdir = |name: &'static str| {
        let fx = &fx;
        async move {
            fx.request(
                Method::POST,
                &format!("/api/mkdir?id={PHOTOS_ID}&path="),
                LAN_PEER,
                None,
                Some("application/json"),
                serde_json::to_vec(&json!({ "name": name })).unwrap(),
            )
            .await
        }
    };
    let created = mkdir("新文件夹").await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert!(fx.share_root.join("新文件夹").is_dir());

    let duplicate = mkdir("新文件夹").await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let slash = mkdir("../escape").await;
    assert_eq!(slash.status(), StatusCode::BAD_REQUEST);
    let dotdot = mkdir("..").await;
    assert_eq!(dotdot.status(), StatusCode::BAD_REQUEST);
    let reserved = mkdir("CON").await;
    assert_eq!(reserved.status(), StatusCode::BAD_REQUEST);
    assert!(!fx.share_root.parent().unwrap().join("escape").exists());
}

#[tokio::test]
async fn admin_can_add_update_and_remove_shares_with_persistence() {
    let fx = fixture(false);
    let new_shared = fx.share_root.parent().unwrap().join("music");
    std::fs::create_dir(&new_shared).unwrap();
    let add = fx
        .admin_json(
            Method::POST,
            "/api/admin/shares",
            Some(json!({ "path": new_shared.to_string_lossy(), "writable": true })),
        )
        .await;
    assert_eq!(add.0, StatusCode::CREATED);
    let added = add.1;
    let id = added["id"].as_str().unwrap().to_owned();
    assert_eq!(added["name"], "music");
    assert_eq!(added["writable"], true);
    assert_eq!(added["available"], true);
    assert_eq!(id.len(), 8);

    // Adding the same directory twice is a conflict, and nonexistent or file
    // paths are rejected without changing the list.
    let duplicate = fx
        .admin_json(
            Method::POST,
            "/api/admin/shares",
            Some(json!({ "path": new_shared.to_string_lossy() })),
        )
        .await;
    assert_eq!(duplicate.0, StatusCode::CONFLICT);
    let missing = fx
        .admin_json(
            Method::POST,
            "/api/admin/shares",
            Some(json!({ "path": fx.share_root.parent().unwrap().join("missing").to_string_lossy() })),
        )
        .await;
    assert_eq!(missing.0, StatusCode::BAD_REQUEST);
    let file = fx.share_root.join("not-a-dir.txt");
    std::fs::write(&file, b"x").unwrap();
    let not_dir = fx
        .admin_json(
            Method::POST,
            "/api/admin/shares",
            Some(json!({ "path": file.to_string_lossy() })),
        )
        .await;
    assert_eq!(not_dir.0, StatusCode::BAD_REQUEST);

    let list = fx.get_json("/api/shares").await.1;
    let public = list["shares"]
        .as_array()
        .unwrap()
        .iter()
        .find(|share| share["id"] == id.as_str())
        .unwrap();
    assert_eq!(public["writable"], true);
    assert!(public.get("path").is_none());

    // A share added with writable=true is immediately usable for uploads.
    let (content_type, body) = multipart("LANBOUNDARY", "song.txt", b"la la");
    let upload = fx
        .request(
            Method::POST,
            &format!("/api/upload?id={id}&path="),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(upload.status(), StatusCode::OK);
    assert!(new_shared.join("song.txt").exists());

    // Turn it read-only through the admin API.
    let patch = fx
        .admin_json(
            Method::PATCH,
            &format!("/api/admin/shares/{id}"),
            Some(json!({ "writable": false, "name": "我的音乐" })),
        )
        .await;
    assert_eq!(patch.0, StatusCode::OK);
    assert_eq!(patch.1["writable"], false);
    assert_eq!(patch.1["name"], "我的音乐");
    let (content_type, body) = multipart("LANBOUNDARY", "song2.txt", b"no");
    let rejected = fx
        .request(
            Method::POST,
            &format!("/api/upload?id={id}&path="),
            LAN_PEER,
            None,
            Some(&content_type),
            body,
        )
        .await;
    assert_eq!(rejected.status(), StatusCode::FORBIDDEN);

    // The changes were written to the configuration file.
    let saved = landrop::config::load_config(fx.state.config_path()).unwrap();
    let saved_share = saved.shares.iter().find(|share| share.id == id).unwrap();
    assert_eq!(saved_share.name, "我的音乐");
    assert!(!saved_share.writable);

    let remote_add = fx
        .request(
            Method::POST,
            "/api/admin/shares",
            LAN_PEER,
            Some(&fx.token),
            Some("application/json"),
            serde_json::to_vec(&json!({ "path": new_shared.to_string_lossy() })).unwrap(),
        )
        .await;
    assert_eq!(remote_add.status(), StatusCode::FORBIDDEN);

    let delete = fx
        .admin_json(Method::DELETE, &format!("/api/admin/shares/{id}"), None)
        .await;
    assert_eq!(delete.0, StatusCode::NO_CONTENT);
    let after_delete = fx
        .get(&format!("/api/list?id={id}&path="), LAN_PEER, None)
        .await;
    assert_eq!(after_delete.status(), StatusCode::NOT_FOUND);
    assert!(new_shared.join("song.txt").exists());
    assert!(fx.state.shares().iter().all(|share| share.id != id));

    let delete_again = fx
        .admin_json(Method::DELETE, &format!("/api/admin/shares/{id}"), None)
        .await;
    assert_eq!(delete_again.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn pages_and_security_headers_are_served() {
    let fx = fixture(false);
    let response = fx.get("/", LAN_PEER, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(response.headers()["x-frame-options"], "DENY");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let csp = response.headers()["content-security-policy"]
        .to_str()
        .unwrap();
    assert!(csp.contains("frame-ancestors 'none'"));
    assert!(csp.contains("default-src 'self'"));
    let html = String::from_utf8(read_bytes(response).await).unwrap();
    assert!(html.contains("LanDrop"));
    assert!(html.contains("共享目录"));
    assert!(!html.contains(&fx.token));

    let icon = fx.get("/favicon.svg", LAN_PEER, None).await;
    assert_eq!(icon.status(), StatusCode::OK);
    assert_eq!(icon.headers()[header::CONTENT_TYPE], "image/svg+xml");
    let missing = fx.get("/does-not-exist", LAN_PEER, None).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(missing.headers()[header::CONTENT_TYPE], "application/json");
}
