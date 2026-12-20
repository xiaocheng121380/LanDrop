use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, RichText,
    ScrollArea, Stroke, TextStyle, Ui, Vec2, vec2,
};

use landrop::config::{AppState, SharedDir, VERSION};

const BG: Color32 = Color32::from_rgb(243, 246, 250);
const SURFACE: Color32 = Color32::from_rgb(255, 255, 255);
const SURFACE_SOFT: Color32 = Color32::from_rgb(247, 249, 252);
const INK: Color32 = Color32::from_rgb(16, 32, 51);
const MUTED: Color32 = Color32::from_rgb(100, 116, 139);
const FAINT: Color32 = Color32::from_rgb(148, 163, 184);
const LINE: Color32 = Color32::from_rgb(228, 233, 240);
const ACCENT: Color32 = Color32::from_rgb(15, 118, 110);
const ACCENT_DEEP: Color32 = Color32::from_rgb(11, 92, 86);
const ACCENT_SOFT: Color32 = Color32::from_rgb(229, 244, 241);
const DANGER: Color32 = Color32::from_rgb(185, 28, 28);
const DANGER_SOFT: Color32 = Color32::from_rgb(254, 241, 241);
const AMBER: Color32 = Color32::from_rgb(180, 83, 9);
const GREEN: Color32 = Color32::from_rgb(22, 163, 122);

const FONT_NAME: &str = "landrop-cjk";
static FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-subset.ttf");

pub fn run(state: Arc<AppState>) -> Result<()> {
    let icon = egui::IconData {
        rgba: include_bytes!("../assets/icons/landrop-64.rgba").to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([840.0, 690.0])
            .with_min_inner_size([620.0, 520.0])
            .with_drag_and_drop(true)
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    eframe::run_native(
        "LanDrop",
        options,
        Box::new(move |creation| Ok(Box::new(LanDropApp::new(creation, state)))),
    )
    .map_err(|error| anyhow::anyhow!("打开桌面窗口失败：{error}"))
}

struct LanDropApp {
    state: Arc<AppState>,
    addresses: Vec<String>,
    local_url: String,
    last_network_refresh: Instant,
    notice: Option<Notice>,
    #[cfg(debug_assertions)]
    debug_shot: Option<DebugShot>,
}

#[cfg(debug_assertions)]
struct DebugShot {
    marker: std::path::PathBuf,
    output: std::path::PathBuf,
    created: Instant,
    requested: bool,
}

struct Notice {
    text: String,
    kind: NoticeKind,
    shown_at: Instant,
}

#[derive(Clone, Copy)]
enum NoticeKind {
    Success,
    Info,
    Error,
}

#[derive(Clone, Copy)]
enum ButtonKind {
    Primary,
    Secondary,
    Danger,
}

impl LanDropApp {
    fn new(creation: &eframe::CreationContext<'_>, state: Arc<AppState>) -> Self {
        install_fonts(&creation.egui_ctx);
        install_style(&creation.egui_ctx);
        let local_url = state.local_base_url();
        let addresses = state.access_urls();
        #[cfg(debug_assertions)]
        let debug_shot = debug_shot_request();
        Self {
            state,
            addresses,
            local_url,
            last_network_refresh: Instant::now(),
            notice: None,
            #[cfg(debug_assertions)]
            debug_shot,
        }
    }

    /// Debug-only screenshot hook used by the UI smoke test. Creating
    /// `gui-screenshot.txt` in LanDrop's config directory asks the next debug
    /// window to save one framebuffer capture (PPM) and close itself.
    #[cfg(debug_assertions)]
    fn debug_screenshot(&mut self, ctx: &egui::Context) {
        let images: Vec<_> = ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
                .collect()
        });
        let Some(shot) = self.debug_shot.as_mut() else {
            return;
        };
        if let Some(image) = images.last() {
            let _ = write_ppm(&shot.output, image);
            let _ = std::fs::remove_file(&shot.marker);
            self.debug_shot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if !shot.requested && shot.created.elapsed() > Duration::from_millis(1400) {
            shot.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }

    fn primary_url(&self) -> String {
        self.addresses
            .first()
            .cloned()
            .unwrap_or_else(|| self.local_url.clone())
    }

    fn refresh_network(&mut self) {
        if self.last_network_refresh.elapsed() >= Duration::from_secs(3) {
            self.addresses = self.state.access_urls();
            self.last_network_refresh = Instant::now();
        }
    }

    fn set_notice(&mut self, text: impl Into<String>, kind: NoticeKind) {
        self.notice = Some(Notice {
            text: text.into(),
            kind,
            shown_at: Instant::now(),
        });
    }

    fn copy(&mut self, ctx: &egui::Context, text: &str) {
        ctx.copy_text(text.to_owned());
        self.set_notice("已复制到剪贴板", NoticeKind::Success);
    }

    fn open_url(&mut self, url: &str) {
        match open::that_detached(url) {
            Ok(()) => self.set_notice("已在浏览器中打开", NoticeKind::Info),
            Err(error) => self.set_notice(format!("无法打开浏览器：{error}"), NoticeKind::Error),
        }
    }

    fn choose_folder(&mut self, ctx: &egui::Context) {
        let Some(folder) = rfd::FileDialog::new()
            .set_title("选择要共享的文件夹")
            .pick_folder()
        else {
            return;
        };
        self.add_folder(ctx, &folder);
    }

    fn add_folder(&mut self, ctx: &egui::Context, folder: &std::path::Path) {
        match self.state.add_share(&folder.to_string_lossy(), None, false) {
            Ok(share) => {
                self.set_notice(
                    format!("已添加共享目录「{}」，默认只读", share.name),
                    NoticeKind::Success,
                );
                ctx.request_repaint();
            }
            Err(error) => self.set_notice(error.message().to_owned(), NoticeKind::Error),
        }
    }

    fn handle_dropped_folders(&mut self, ctx: &egui::Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        for path in dropped {
            self.add_folder(ctx, &path);
        }
    }

    fn set_writable(&mut self, ctx: &egui::Context, share: &SharedDir, writable: bool) {
        match self.state.update_share(&share.id, None, Some(writable)) {
            Ok(_) if writable => {
                self.set_notice(
                    format!(
                        "已允许上传到「{}」；局域网内的访问者可以写入该目录",
                        share.name
                    ),
                    NoticeKind::Success,
                );
            }
            Ok(_) => {
                self.set_notice(format!("「{}」已设为只读", share.name), NoticeKind::Success);
            }
            Err(error) => self.set_notice(error.message().to_owned(), NoticeKind::Error),
        }
        ctx.request_repaint();
    }

    fn remove_share(&mut self, ctx: &egui::Context, share: &SharedDir) {
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("停止共享")
            .set_description(format!(
                "停止共享「{}」？\n\n这不会删除文件夹里的任何文件。",
                share.name
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if answer != rfd::MessageDialogResult::Ok {
            return;
        }
        match self.state.remove_share(&share.id) {
            Ok(()) => self.set_notice(format!("已停止共享「{}」", share.name), NoticeKind::Info),
            Err(error) => self.set_notice(error.message().to_owned(), NoticeKind::Error),
        }
        ctx.request_repaint();
    }

    fn draw_header(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            draw_brand(ui, 42.0);
            ui.add_space(9.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new("LanDrop").size(23.0).strong().color(INK));
                ui.add_space(-2.0);
                ui.label(RichText::new("轻量局域网文件共享").size(11.5).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                Frame::new()
                    .fill(Color32::from_rgb(236, 249, 245))
                    .corner_radius(18)
                    .inner_margin(Margin::symmetric(12, 7))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(214, 238, 231)))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(9.0, 18.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, GREEN);
                            ui.label(
                                RichText::new(format!("服务运行中 · 端口 {}", self.state.port()))
                                    .size(12.0)
                                    .strong()
                                    .color(ACCENT_DEEP),
                            );
                        });
                    });
            });
        });
    }

    fn draw_address_card(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let primary = self.primary_url();
        let has_lan = !self.addresses.is_empty();
        let extra_addresses: Vec<String> = self.addresses.iter().skip(1).cloned().collect();
        let local = self.local_url.clone();

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("局域网访问地址")
                    .size(12.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.add_space(4.0);
            if has_lan {
                ui.label(RichText::new(&primary).size(27.0).strong().color(INK));
                ui.label(
                    RichText::new(
                        "同一局域网内的设备在浏览器中打开这个地址，即可浏览和下载共享目录。",
                    )
                    .size(12.5)
                    .color(MUTED),
                );
            } else {
                ui.label(
                    RichText::new("未检测到局域网地址")
                        .size(23.0)
                        .strong()
                        .color(AMBER),
                );
                ui.label(
                    RichText::new(
                        "请检查这台电脑的 Wi-Fi 或网线连接；目前只有本机可以通过下面的地址访问。",
                    )
                    .size(12.5)
                    .color(MUTED),
                );
                ui.add_space(3.0);
                ui.label(RichText::new(&local).size(16.0).strong().color(INK));
            }
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if styled_button(ui, "复制访问地址", ButtonKind::Primary, true) {
                    self.copy(ctx, &primary);
                }
                if styled_button(ui, "预览共享页", ButtonKind::Secondary, true) {
                    self.open_url(&primary);
                }
                if styled_button(ui, "管理页面", ButtonKind::Secondary, true) {
                    self.open_url(&self.state.admin_url());
                }
            });

            if !extra_addresses.is_empty() {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(2.0);
                ui.label(
                    RichText::new("这台电脑还有其他网卡地址，如果上面的地址无法访问，可以试试：")
                        .size(11.5)
                        .color(MUTED),
                );
                for url in extra_addresses {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&url)
                                .family(FontFamily::Monospace)
                                .size(12.0)
                                .color(MUTED),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("复制").size(11.5).color(ACCENT_DEEP),
                                )
                                .fill(ACCENT_SOFT)
                                .stroke(Stroke::NONE)
                                .corner_radius(7)
                                .min_size(vec2(44.0, 24.0)),
                            )
                            .clicked()
                        {
                            self.copy(ctx, &url);
                        }
                    });
                }
            }
        });
    }

    fn draw_notice(&mut self, ui: &mut Ui) {
        let Some(notice) = &self.notice else {
            return;
        };
        if notice.shown_at.elapsed() > Duration::from_secs(9) {
            self.notice = None;
            return;
        }
        let (fill, stroke, text) = match notice.kind {
            NoticeKind::Success => (ACCENT_SOFT, Color32::from_rgb(196, 228, 222), ACCENT_DEEP),
            NoticeKind::Info => (
                Color32::from_rgb(235, 243, 255),
                Color32::from_rgb(204, 222, 247),
                Color32::from_rgb(29, 78, 160),
            ),
            NoticeKind::Error => (DANGER_SOFT, Color32::from_rgb(248, 207, 207), DANGER),
        };
        let message = notice.text.clone();
        Frame::new()
            .fill(fill)
            .corner_radius(11)
            .inner_margin(Margin::symmetric(14, 9))
            .stroke(Stroke::new(1.0, stroke))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(message).size(12.5).color(text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("关闭").size(11.0).color(text))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(6),
                            )
                            .clicked()
                        {
                            self.notice = None;
                        }
                    });
                });
            });
    }

    fn draw_shares(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let shares = self.state.shares();
        ui.horizontal(|ui| {
            ui.label(RichText::new("共享目录").size(19.0).strong().color(INK));
            ui.add_space(2.0);
            Frame::new()
                .fill(SURFACE_SOFT)
                .corner_radius(9)
                .inner_margin(Margin::symmetric(8, 3))
                .stroke(Stroke::new(1.0, LINE))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{} 个", shares.len()))
                            .size(11.5)
                            .color(MUTED),
                    );
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if styled_button(ui, "＋ 添加文件夹", ButtonKind::Primary, true) {
                    self.choose_folder(ctx);
                }
            });
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new("启动时的当前目录会自动加入共享，也可以把文件夹拖进窗口。")
                .size(12.0)
                .color(MUTED),
        );
        ui.add_space(9.0);

        if shares.is_empty() {
            Frame::new()
                .fill(SURFACE_SOFT)
                .corner_radius(15)
                .inner_margin(Margin::same(22))
                .stroke(Stroke::new(1.0, LINE))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("还没有共享目录")
                            .size(14.0)
                            .strong()
                            .color(INK),
                    );
                    ui.label(
                        RichText::new("点击右上角的「添加文件夹」，或把文件夹拖进这个窗口。")
                            .size(12.5)
                            .color(MUTED),
                    );
                });
            return;
        }

        for share in shares {
            let mut writable = share.writable;
            let mut toggled = false;
            let mut remove = false;

            Frame::new()
                .fill(SURFACE)
                .corner_radius(15)
                .inner_margin(Margin::same(15))
                .stroke(Stroke::new(1.0, LINE))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        folder_badge(ui, 42.0);
                        ui.add_space(4.0);
                        let info_width = (ui.available_width() - 205.0).max(140.0);
                        ui.allocate_ui_with_layout(
                            vec2(info_width, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_width(info_width);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&share.name).size(15.0).strong().color(INK),
                                    )
                                    .truncate(),
                                );
                                ui.add_space(-2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(share.path.to_string_lossy())
                                            .size(11.5)
                                            .color(MUTED),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if styled_button(ui, "停止共享", ButtonKind::Danger, true) {
                                remove = true;
                            }
                            if ui
                                .checkbox(&mut writable, RichText::new("允许上传").size(12.5))
                                .on_hover_text(
                                    "开启后，局域网内的访问者可以上传、覆盖文件及新建文件夹",
                                )
                                .changed()
                            {
                                toggled = true;
                            }
                        });
                    });
                });

            if toggled {
                self.set_writable(ctx, &share, writable);
            }
            if remove {
                self.remove_share(ctx, &share);
            }
            ui.add_space(8.0);
        }
    }

    fn draw_footer(&self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label(
            RichText::new("仅在可信局域网中使用 · 访问共享页面无需密码 · 关闭窗口即停止服务")
                .size(11.5)
                .color(MUTED),
        );
        ui.label(
            RichText::new(format!(
                "配置文件：{}   ·   LanDrop v{VERSION}",
                self.state.config_path().display()
            ))
            .size(10.5)
            .color(FAINT),
        );
    }
}

impl eframe::App for LanDropApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.refresh_network();
        self.handle_dropped_folders(&ctx);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(0)))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let available = ui.available_width();
                        let content_width = (available - 36.0).clamp(320.0, 900.0);
                        let side = ((available - content_width) * 0.5).max(18.0);
                        ui.horizontal(|ui| {
                            ui.add_space(side);
                            ui.vertical(|ui| {
                                ui.set_width(content_width);
                                ui.add_space(22.0);
                                self.draw_header(ui);
                                ui.add_space(20.0);
                                self.draw_address_card(ui, &ctx);
                                ui.add_space(12.0);
                                self.draw_notice(ui);
                                ui.add_space(14.0);
                                self.draw_shares(ui, &ctx);
                                self.draw_footer(ui);
                                ui.add_space(18.0);
                            });
                        });
                    });
            });

        ctx.request_repaint_after(Duration::from_millis(800));

        #[cfg(debug_assertions)]
        self.debug_screenshot(&ctx);
    }
}

#[cfg(debug_assertions)]
fn debug_shot_request() -> Option<DebugShot> {
    let dir = if cfg!(windows) {
        std::env::var_os("APPDATA").map(std::path::PathBuf::from)?
    } else if let Some(config_home) = std::env::var_os("XDG_CONFIG_HOME") {
        std::path::PathBuf::from(config_home)
    } else {
        std::env::var_os("HOME")
            .map(std::path::PathBuf::from)?
            .join(".config")
    };
    let marker = dir.join("LanDrop").join("gui-screenshot.txt");
    let output = std::fs::read_to_string(&marker).ok()?;
    let output = std::path::PathBuf::from(output.trim());
    if output.as_os_str().is_empty() {
        return None;
    }
    Some(DebugShot {
        marker,
        output,
        created: Instant::now(),
        requested: false,
    })
}

#[cfg(debug_assertions)]
fn write_ppm(path: &std::path::Path, image: &egui::ColorImage) -> std::io::Result<()> {
    use std::io::Write;

    let file = std::fs::File::create(path)?;
    let mut writer = std::io::BufWriter::new(file);
    writeln!(writer, "P6\n{} {}\n255", image.size[0], image.size[1])?;
    let mut rgb = Vec::with_capacity(image.pixels.len() * 3);
    for pixel in &image.pixels {
        rgb.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b()]);
    }
    writer.write_all(&rgb)?;
    writer.flush()
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        FONT_NAME.to_owned(),
        Arc::new(egui::FontData::from_static(FONT_BYTES)),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, FONT_NAME.to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push(FONT_NAME.to_owned());
    ctx.set_fonts(fonts);
}

fn install_style(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(24.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(13.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(11.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(12.0, FontFamily::Monospace),
            ),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(13.0, 7.0);
        style.spacing.interact_size.y = 32.0;
        style.visuals = egui::Visuals::light();
        style.visuals.panel_fill = BG;
        style.visuals.window_fill = SURFACE;
        style.visuals.override_text_color = Some(INK);
        style.visuals.widgets.inactive.corner_radius = CornerRadius::same(9);
        style.visuals.widgets.hovered.corner_radius = CornerRadius::same(9);
        style.visuals.widgets.active.corner_radius = CornerRadius::same(9);
        style.visuals.selection.bg_fill = ACCENT_SOFT;
        style.visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    });
}

fn card_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .corner_radius(18)
        .inner_margin(Margin::same(21))
        .stroke(Stroke::new(1.0, LINE))
}

fn styled_button(ui: &mut Ui, label: &str, kind: ButtonKind, enabled: bool) -> bool {
    let (fill, text, stroke) = match kind {
        ButtonKind::Primary => (ACCENT, Color32::WHITE, ACCENT),
        ButtonKind::Secondary => (SURFACE_SOFT, INK, LINE),
        ButtonKind::Danger => (Color32::TRANSPARENT, DANGER, Color32::TRANSPARENT),
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).size(13.5).strong().color(text))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(10)
            .min_size(vec2(0.0, 36.0)),
    )
    .clicked()
}

fn draw_brand(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((size * 0.28) as u8), ACCENT);

    let tab = egui::Rect::from_min_size(
        rect.min + vec2(size * 0.21, size * 0.25),
        vec2(size * 0.27, size * 0.13),
    );
    let body = egui::Rect::from_min_size(
        rect.min + vec2(size * 0.20, size * 0.33),
        vec2(size * 0.60, size * 0.40),
    );
    painter.rect_filled(tab, CornerRadius::same(2), Color32::WHITE);
    painter.rect_filled(body, CornerRadius::same(3), Color32::WHITE);

    let center_x = rect.center().x + size * 0.01;
    let top = rect.min.y + size * 0.41;
    let bottom = rect.min.y + size * 0.67;
    let stroke = Stroke::new((size * 0.055).max(1.6), ACCENT);
    painter.line_segment(
        [egui::pos2(center_x, top), egui::pos2(center_x, bottom)],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(center_x, bottom),
            egui::pos2(center_x - size * 0.105, bottom - size * 0.105),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(center_x, bottom),
            egui::pos2(center_x + size * 0.105, bottom - size * 0.105),
        ],
        stroke,
    );
}

fn folder_badge(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((size * 0.30) as u8), ACCENT_SOFT);
    let tab = egui::Rect::from_min_size(
        rect.min + vec2(size * 0.22, size * 0.28),
        vec2(size * 0.25, size * 0.12),
    );
    let body = egui::Rect::from_min_size(
        rect.min + vec2(size * 0.21, size * 0.36),
        vec2(size * 0.57, size * 0.36),
    );
    painter.rect_filled(tab, CornerRadius::same(2), ACCENT);
    painter.rect_filled(body, CornerRadius::same(3), ACCENT);
}
