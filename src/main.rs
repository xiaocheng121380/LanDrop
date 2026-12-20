#![cfg_attr(
    all(windows, not(debug_assertions), feature = "gui"),
    windows_subsystem = "windows"
)]

#[cfg(feature = "gui")]
mod gui;

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use tokio::net::TcpListener;

use landrop::config::{self, AppState, VERSION};
use landrop::web;

const HELP: &str = "\
LanDrop — 轻量的局域网文件共享工具

用法:
  landrop [选项]

不指定 --headless 时，带桌面界面的构建会打开窗口（控制台构建仅支持
--headless）。每次启动都会把当前目录加入共享，通过窗口或本机管理页面
添加的文件夹会被记住。

选项:
  --headless           不打开桌面窗口，只在后台运行 HTTP 服务
  --no-open            与 --headless 一起使用时，不自动打开管理页面
  --port <PORT>        首选监听端口（默认 23891；被占用时自动改用随机端口）
  --config <PATH>      指定配置文件路径
  -h, --help           显示这份帮助
  -V, --version        显示版本号

环境变量:
  LANDROP_CONFIG       配置文件路径（可被 --config 覆盖）
";

#[derive(Debug, Default)]
struct Cli {
    port: Option<u16>,
    config: Option<PathBuf>,
    headless: bool,
    no_open: bool,
    help: bool,
    version: bool,
}

fn main() {
    if let Err(error) = run() {
        let message = format!("{error:#}");
        eprintln!("LanDrop 启动失败：{message}");

        #[cfg(all(feature = "gui", windows, not(debug_assertions)))]
        {
            let _ = rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("LanDrop 启动失败")
                .set_description(&message)
                .set_buttons(rfd::MessageButtons::Ok)
                .show();
        }

        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = parse_cli(std::env::args_os().skip(1))?;
    if cli.help {
        print!("{HELP}");
        return Ok(());
    }
    if cli.version {
        println!("LanDrop {VERSION}");
        return Ok(());
    }

    let config_path = cli
        .config
        .clone()
        .unwrap_or_else(config::default_config_path);
    let saved_config = config::load_config(&config_path)?;
    let preferred_port = cli.port.unwrap_or(saved_config.port);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("landrop")
        .build()
        .context("创建网络运行时失败")?;

    let (listener, actual_port) = runtime.block_on(bind_listener(preferred_port))?;
    let state = Arc::new(AppState::initialize(config_path, actual_port)?);
    let router = web::router(Arc::clone(&state));

    if cli.headless {
        run_headless(&runtime, listener, router, &state, cli.no_open)?;
        return Ok(());
    }

    #[cfg(feature = "gui")]
    {
        let server = runtime.spawn(async move {
            if let Err(error) = serve(listener, router).await {
                eprintln!("LanDrop HTTP 服务异常退出：{error}");
            }
        });
        let result = gui::run(Arc::clone(&state));
        server.abort();
        runtime.shutdown_background();
        result
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = (runtime, listener, router, state, cli.no_open);
        bail!("此构建没有包含桌面界面；请使用 --headless 运行，或重新用默认特性构建");
    }
}

fn run_headless(
    runtime: &tokio::runtime::Runtime,
    listener: TcpListener,
    router: axum::Router,
    state: &Arc<AppState>,
    no_open: bool,
) -> Result<()> {
    println!("LanDrop {VERSION} 正在运行");
    println!("配置文件：{}", state.config_path().display());
    let shares = state.shares();
    if shares.is_empty() {
        println!("共享目录：（无）");
    } else {
        println!("共享目录：");
        for share in &shares {
            println!(
                "  - {}  {}  [{}]",
                share.name,
                share.path.display(),
                if share.writable {
                    "可上传"
                } else {
                    "只读"
                }
            );
        }
    }
    let urls = state.access_urls();
    if urls.is_empty() {
        println!("局域网访问：未检测到可用的局域网 IPv4 地址");
    } else {
        for url in &urls {
            println!("局域网访问：{url}");
        }
    }
    let admin_url = state.admin_url();
    println!("本机管理页面：{admin_url}");
    println!("按 Ctrl+C 停止服务。");

    if !no_open && let Err(error) = open::that_detached(&admin_url) {
        eprintln!("无法自动打开浏览器（{error}），请手动打开上面的管理页面地址。");
    }

    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    runtime.block_on(async move {
        axum::serve(listener, service)
            .with_graceful_shutdown(shutdown_signal())
            .await
    })?;
    Ok(())
}

#[cfg(feature = "gui")]
async fn serve(listener: TcpListener, router: axum::Router) -> std::io::Result<()> {
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            eprintln!("无法监听 Ctrl+C：{error}");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

/// Bind the preferred port, falling back to an OS-assigned port when it is
/// already in use or not available to this user.
async fn bind_listener(preferred_port: u16) -> Result<(TcpListener, u16)> {
    if preferred_port != 0 {
        match TcpListener::bind(("0.0.0.0", preferred_port)).await {
            Ok(listener) => return Ok((listener, preferred_port)),
            Err(error) => {
                eprintln!("端口 {preferred_port} 暂不可用（{error}），将自动改用空闲端口。");
            }
        }
    }
    let listener = TcpListener::bind(("0.0.0.0", 0))
        .await
        .context("无法在局域网接口上启动 HTTP 服务")?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

fn parse_cli(args: impl IntoIterator<Item = OsString>) -> Result<Cli> {
    let mut cli = Cli::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let Some(text) = arg.to_str() else {
            bail!("无法识别的参数：{}", arg.to_string_lossy());
        };
        match text {
            "-h" | "--help" => cli.help = true,
            "-V" | "--version" => cli.version = true,
            "--headless" => cli.headless = true,
            "--no-open" => cli.no_open = true,
            "--port" => {
                let value = args
                    .next()
                    .ok_or_else(|| anyhow!("--port 后面需要一个端口号"))?;
                let value = value
                    .to_str()
                    .ok_or_else(|| anyhow!("端口号必须是 0 到 65535 之间的整数"))?;
                cli.port = Some(
                    value
                        .parse::<u16>()
                        .map_err(|_| anyhow!("端口号必须是 0 到 65535 之间的整数：{value}"))?,
                );
            }
            "--config" => {
                cli.config = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow!("--config 后面需要一个路径"))?,
                ));
            }
            other => bail!("未知参数：{other}\n\n{HELP}"),
        }
    }
    Ok(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli> {
        parse_cli(args.iter().map(OsString::from))
    }

    #[test]
    fn cli_defaults_to_gui_on_saved_port() {
        let cli = parse(&[]).unwrap();
        assert!(cli.port.is_none());
        assert!(!cli.headless);
        assert!(!cli.no_open);
        assert!(!cli.help);
    }

    #[test]
    fn cli_parses_flags_and_values() {
        let cli = parse(&[
            "--headless",
            "--no-open",
            "--port",
            "8080",
            "--config",
            "my.json",
        ])
        .unwrap();
        assert!(cli.headless);
        assert!(cli.no_open);
        assert_eq!(cli.port, Some(8080));
        assert_eq!(cli.config, Some(PathBuf::from("my.json")));
        assert!(parse(&["--help"]).unwrap().help);
    }

    #[test]
    fn cli_rejects_bad_values() {
        assert!(parse(&["--port"]).is_err());
        assert!(parse(&["--port", "70000"]).is_err());
        assert!(parse(&["--port", "abc"]).is_err());
        assert!(parse(&["--config"]).is_err());
        assert!(parse(&["--nope"]).is_err());
    }
}
