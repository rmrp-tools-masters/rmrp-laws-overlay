#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_update;
mod calculator;
mod config;
mod laws;
mod updater;
mod win32;

use app_update::{AppUpdateState, CURRENT_VERSION};
use calculator::{
    build_entry, compute_summary, format_reason_text, format_rub, format_years, is_calculable_doc,
    search_calculable, CalcEntry,
};

use config::{AppConfig, AppMode, AppTheme, Bookmark, KeyBind};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Vec2, ViewportBuilder,
    ViewportCommand,
};
use laws::{format_copy_template, make_snippet, search_laws, LawItem, LawsDatabase};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use updater::UpdateState;

// ---------- Theme Palettes (Minimal & Pleasant) ----------
#[derive(Clone, Copy)]
struct Palette {
    bg_rgb: (u8, u8, u8),
    header_rgb: (u8, u8, u8),
    card_rgb: (u8, u8, u8),
    input_rgb: (u8, u8, u8),
    border_subtle: Color32,
    border_accent: Color32,
    accent: Color32,
    accent_soft: Color32,
    accent_active: Color32,
    section_text: Color32,
    text_main: Color32,
    text_muted: Color32,
}

fn palette_for(theme: AppTheme) -> Palette {
    match theme {
        AppTheme::Blue => Palette {
            bg_rgb: (11, 24, 42),
            header_rgb: (15, 34, 58),
            card_rgb: (19, 41, 68),
            input_rgb: (12, 29, 50),
            border_subtle: Color32::from_rgba_premultiplied(21, 42, 64, 70),
            border_accent: Color32::from_rgb(77, 163, 255),
            accent: Color32::from_rgb(86, 172, 255),
            accent_soft: Color32::from_rgba_premultiplied(14, 33, 55, 65),
            accent_active: Color32::from_rgb(35, 108, 196),
            section_text: Color32::from_rgb(122, 190, 255),
            text_main: Color32::from_rgb(232, 242, 253),
            text_muted: Color32::from_rgb(142, 176, 210),
        },
        AppTheme::Indigo => Palette {
            bg_rgb: (16, 18, 40),
            header_rgb: (22, 25, 54),
            card_rgb: (27, 31, 64),
            input_rgb: (18, 21, 48),
            border_subtle: Color32::from_rgba_premultiplied(36, 39, 78, 80),
            border_accent: Color32::from_rgb(129, 140, 248),
            accent: Color32::from_rgb(145, 155, 255),
            accent_soft: Color32::from_rgba_premultiplied(26, 29, 64, 70),
            accent_active: Color32::from_rgb(79, 70, 210),
            section_text: Color32::from_rgb(165, 176, 255),
            text_main: Color32::from_rgb(238, 240, 255),
            text_muted: Color32::from_rgb(156, 163, 212),
        },
        AppTheme::Cyan => Palette {
            bg_rgb: (9, 26, 34),
            header_rgb: (12, 36, 46),
            card_rgb: (15, 44, 56),
            input_rgb: (10, 31, 40),
            border_subtle: Color32::from_rgba_premultiplied(16, 52, 62, 80),
            border_accent: Color32::from_rgb(56, 189, 216),
            accent: Color32::from_rgb(68, 206, 232),
            accent_soft: Color32::from_rgba_premultiplied(12, 42, 52, 70),
            accent_active: Color32::from_rgb(18, 128, 152),
            section_text: Color32::from_rgb(108, 222, 240),
            text_main: Color32::from_rgb(228, 247, 252),
            text_muted: Color32::from_rgb(138, 186, 198),
        },
    }
}

impl Palette {
    fn bg(&self, opacity: f32) -> Color32 {
        let a = (opacity.clamp(0.25, 1.0) * 255.0).round() as u8;
        Color32::from_rgba_unmultiplied(self.bg_rgb.0, self.bg_rgb.1, self.bg_rgb.2, a)
    }
    fn header(&self, opacity: f32) -> Color32 {
        let a = ((opacity.clamp(0.25, 1.0) * 0.98).min(1.0) * 255.0).round() as u8;
        Color32::from_rgba_unmultiplied(self.header_rgb.0, self.header_rgb.1, self.header_rgb.2, a)
    }
    fn card(&self, opacity: f32) -> Color32 {
        let a = ((opacity.clamp(0.25, 1.0) * 0.94).min(1.0) * 255.0).round() as u8;
        Color32::from_rgba_unmultiplied(self.card_rgb.0, self.card_rgb.1, self.card_rgb.2, a)
    }
    fn input(&self) -> Color32 {
        Color32::from_rgb(self.input_rgb.0, self.input_rgb.1, self.input_rgb.2)
    }
}

const GHOST_BG: Color32 = Color32::from_rgba_premultiplied(43, 28, 2, 45);
const GHOST_TEXT: Color32 = Color32::from_rgb(253, 210, 120);
const STAR_ACTIVE: Color32 = Color32::from_rgb(250, 204, 80);
const DANGER_HOVER: Color32 = Color32::from_rgba_premultiplied(83, 31, 31, 90);
const OK_GREEN: Color32 = Color32::from_rgb(110, 231, 165);
const ERR_RED: Color32 = Color32::from_rgb(248, 130, 130);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Browse,
    Favorites,
    Calculator,
    Settings,
    AllLawsMenu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BindingTarget {
    ToggleVisible,
    TogglePassthrough,
    ToggleMode,
}

#[derive(Debug, Clone)]
struct SharedHotkeyConfig {
    toggle_visible: KeyBind,
    toggle_passthrough: KeyBind,
    toggle_mode: KeyBind,
    capturing: bool,
}

enum CardAction {
    None,
    Open,
    ToggleStar,
    CopyTemplate,
    ToggleCalc,
}

struct RmrpOverlayApp {
    laws_db: LawsDatabase,
    rules_db: LawsDatabase,
    cfg: AppConfig,
    hwnd: Option<isize>,
    style_frames: u8,
    started_at: Instant,

    // Runtime overlay state
    visible: bool,
    passthrough: bool,
    view: ActiveView,
    selected_law_idx: Option<usize>,
    selected_article: Option<(usize, usize)>,
    search_query: String,
    search_scope_all: bool,
    copied_toast: Option<(String, Instant)>,

    // Keybind capture & background polling
    hotkey_cfg: Arc<Mutex<SharedHotkeyConfig>>,
    want_toggle_visible: Arc<AtomicBool>,
    want_toggle_passthrough: Arc<AtomicBool>,
    want_toggle_mode: Arc<AtomicBool>,
    binding_target: Option<BindingTarget>,
    capture_wait_release: bool,
    capture_started_at: Option<Instant>,

    // Online updater
    update_state: Arc<Mutex<UpdateState>>,
    app_update_state: Arc<Mutex<AppUpdateState>>,
    startup_update_checked: bool,

    // Gosnik sentence calculator
    calc_entries: Vec<CalcEntry>,
    calc_search: String,
    calc_cap_15: bool,
    calc_full_style: bool,

    // Window sync throttle
    last_pos_save: Instant,
    last_geometry: (f32, f32, f32, f32),
}

impl RmrpOverlayApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: AppConfig,
        laws_db: LawsDatabase,
        rules_db: LawsDatabase,
    ) -> Self {
        install_russian_fonts(&cc.egui_ctx);
        apply_visuals(&cc.egui_ctx, palette_for(cfg.theme));

        let hwnd = extract_hwnd(cc);
        if let Some(h) = hwnd {
            win32::platform::init_overlay_style(h, cfg.always_on_top);
        }

        let hotkey_cfg = Arc::new(Mutex::new(SharedHotkeyConfig {
            toggle_visible: cfg.toggle_visible_key.clone(),
            toggle_passthrough: cfg.toggle_passthrough_key.clone(),
            toggle_mode: cfg.toggle_mode_key.clone(),
            capturing: false,
        }));
        let want_toggle_visible = Arc::new(AtomicBool::new(false));
        let want_toggle_passthrough = Arc::new(AtomicBool::new(false));
        let want_toggle_mode = Arc::new(AtomicBool::new(false));

        // Background hotkey thread (works even when hidden or click-through over a game)
        {
            let hk_cfg = Arc::clone(&hotkey_cfg);
            let tog_vis = Arc::clone(&want_toggle_visible);
            let tog_pass = Arc::clone(&want_toggle_passthrough);
            let tog_mode = Arc::clone(&want_toggle_mode);
            let ctx = cc.egui_ctx.clone();
            thread::spawn(move || {
                let mut prev_vis = false;
                let mut prev_pass = false;
                let mut prev_mode = false;
                loop {
                    thread::sleep(Duration::from_millis(16));
                    let (bind_vis, bind_pass, bind_mode, capturing) = {
                        let guard = hk_cfg.lock().unwrap();
                        (
                            guard.toggle_visible.clone(),
                            guard.toggle_passthrough.clone(),
                            guard.toggle_mode.clone(),
                            guard.capturing,
                        )
                    };
                    if capturing {
                        prev_vis = false;
                        prev_pass = false;
                        prev_mode = false;
                        continue;
                    }
                    let cur_vis = win32::platform::is_combo_down(&bind_vis);
                    if cur_vis && !prev_vis {
                        tog_vis.store(true, Ordering::SeqCst);
                        ctx.request_repaint();
                    }
                    prev_vis = cur_vis;

                    let cur_pass = win32::platform::is_combo_down(&bind_pass);
                    if cur_pass && !prev_pass {
                        tog_pass.store(true, Ordering::SeqCst);
                        ctx.request_repaint();
                    }
                    prev_pass = cur_pass;

                    let cur_mode = win32::platform::is_combo_down(&bind_mode);
                    if cur_mode && !prev_mode {
                        tog_mode.store(true, Ordering::SeqCst);
                        ctx.request_repaint();
                    }
                    prev_mode = cur_mode;
                }
            });
        }

        let default_idx = match cfg.mode {
            AppMode::Gos => laws_db.laws.iter().position(|l| l.id == "uk").or(Some(0)),
            AppMode::Admin => rules_db.laws.iter().position(|l| l.id == "main").or(Some(0)),
        };
        let visible = !cfg.start_hidden;
        if let Some(h) = hwnd {
            if !visible {
                win32::platform::set_visible(h, false, cfg.always_on_top);
            }
        }

        let last_geometry = (cfg.pos_x, cfg.pos_y, cfg.width, cfg.height);
        Self {
            laws_db,
            rules_db,
            cfg,
            hwnd,
            style_frames: 0,
            started_at: Instant::now(),
            visible,
            passthrough: false,
            view: ActiveView::Browse,
            selected_law_idx: default_idx,
            selected_article: None,
            search_query: String::new(),
            search_scope_all: false,
            copied_toast: None,
            hotkey_cfg,
            want_toggle_visible,
            want_toggle_passthrough,
            want_toggle_mode,
            binding_target: None,
            capture_wait_release: false,
            capture_started_at: None,
            update_state: Arc::new(Mutex::new(UpdateState::default())),
            app_update_state: Arc::new(Mutex::new(AppUpdateState::default())),
            startup_update_checked: false,
            calc_entries: Vec::new(),
            calc_search: String::new(),
            calc_cap_15: true,
            calc_full_style: false,
            last_pos_save: Instant::now(),
            last_geometry,
        }
    }

    fn active_db(&self) -> &LawsDatabase {
        match self.cfg.mode {
            AppMode::Gos => &self.laws_db,
            AppMode::Admin => &self.rules_db,
        }
    }

    fn pal(&self) -> Palette {
        palette_for(self.cfg.theme)
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.copied_toast = Some((msg.into(), Instant::now()));
    }

    fn switch_mode(&mut self, mode: AppMode) {
        if self.cfg.mode == mode {
            return;
        }
        self.cfg.mode = mode;
        self.cfg.save();
        self.selected_article = None;
        self.search_query.clear();
        self.search_scope_all = false;
        self.selected_law_idx = match mode {
            AppMode::Gos => self.laws_db.laws.iter().position(|l| l.id == "uk").or(Some(0)),
            AppMode::Admin => self.rules_db.laws.iter().position(|l| l.id == "main").or(Some(0)),
        };
        if self.view == ActiveView::AllLawsMenu
            || (mode == AppMode::Admin && self.view == ActiveView::Calculator)
        {
            self.view = ActiveView::Browse;
        }
        let msg = match mode {
            AppMode::Gos => "Режим госника: законы РМРП",
            AppMode::Admin => "Режим админа: правила проекта",
        };
        self.toast(msg);
    }

    fn set_theme(&mut self, theme: AppTheme, ctx: &egui::Context) {
        if self.cfg.theme == theme {
            return;
        }
        self.cfg.theme = theme;
        self.cfg.save();
        apply_visuals(ctx, palette_for(theme));
    }

    fn sync_hotkey_thread(&self) {
        let mut guard = self.hotkey_cfg.lock().unwrap();
        guard.toggle_visible = self.cfg.toggle_visible_key.clone();
        guard.toggle_passthrough = self.cfg.toggle_passthrough_key.clone();
        guard.toggle_mode = self.cfg.toggle_mode_key.clone();
        guard.capturing = self.binding_target.is_some();
    }

    fn apply_pending_updates(&mut self) {
        let (new_laws, new_rules, done_msg) = {
            let mut st = self.update_state.lock().unwrap();
            let nl = st.new_laws.take();
            let nr = st.new_rules.take();
            let msg = if nl.is_some() || nr.is_some() {
                st.last_result.as_ref().and_then(|r| r.as_ref().ok().cloned())
            } else {
                None
            };
            (nl, nr, msg)
        };
        if let Some(l) = new_laws {
            self.laws_db = l;
            if self.cfg.mode == AppMode::Gos {
                self.selected_article = None;
                self.selected_law_idx = self.laws_db.laws.iter().position(|d| d.id == "uk").or(Some(0));
            }
        }
        if let Some(r) = new_rules {
            self.rules_db = r;
            if self.cfg.mode == AppMode::Admin {
                self.selected_article = None;
                self.selected_law_idx = self.rules_db.laws.iter().position(|d| d.id == "main").or(Some(0));
            }
        }
        if let Some(msg) = done_msg {
            self.toast(msg);
        }
    }

    fn toggle_visibility(&mut self, ctx: &egui::Context) {
        self.visible = !self.visible;
        if let Some(h) = self.hwnd {
            win32::platform::set_visible(h, self.visible, self.cfg.always_on_top);
            if self.visible && self.passthrough {
                win32::platform::set_click_through(h, true, self.cfg.always_on_top);
            }
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Visible(self.visible));
        }
        ctx.request_repaint();
    }

    fn set_passthrough(&mut self, enabled: bool, ctx: &egui::Context) {
        if self.passthrough == enabled {
            return;
        }
        self.passthrough = enabled;
        if let Some(h) = self.hwnd {
            win32::platform::set_click_through(h, enabled, self.cfg.always_on_top);
        }
        ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(enabled));
        ctx.request_repaint();
    }

    fn reset_top_left(&mut self, ctx: &egui::Context) {
        self.cfg.pos_x = 16.0;
        self.cfg.pos_y = 16.0;
        self.cfg.save();
        if let Some(h) = self.hwnd {
            win32::platform::move_resize(
                h,
                16,
                16,
                self.cfg.width.round() as i32,
                self.cfg.height.round() as i32,
                self.cfg.always_on_top,
            );
        } else {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(16.0, 16.0)));
        }
    }

    fn apply_size_preset(&mut self, w: f32, h: f32, ctx: &egui::Context) {
        self.cfg.width = w;
        self.cfg.height = h;
        self.cfg.save();
        if let Some(hwnd) = self.hwnd {
            win32::platform::move_resize(
                hwnd,
                self.cfg.pos_x.round() as i32,
                self.cfg.pos_y.round() as i32,
                w.round() as i32,
                h.round() as i32,
                self.cfg.always_on_top,
            );
        } else {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, h)));
        }
    }

    fn handle_keybind_capture(&mut self, ctx: &egui::Context) {
        let Some(target) = self.binding_target else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(25));

        if win32::platform::is_escape_down() {
            self.binding_target = None;
            self.capture_wait_release = false;
            self.capture_started_at = None;
            self.sync_hotkey_thread();
            return;
        }

        if let Some(started) = self.capture_started_at {
            if started.elapsed() < Duration::from_millis(180) {
                return;
            }
        }

        if let Some(kb) = win32::platform::poll_any_key_pressed() {
            if self.capture_wait_release {
                return;
            }
            match target {
                BindingTarget::ToggleVisible => self.cfg.toggle_visible_key = kb,
                BindingTarget::TogglePassthrough => self.cfg.toggle_passthrough_key = kb,
                BindingTarget::ToggleMode => self.cfg.toggle_mode_key = kb,
            }
            self.cfg.save();
            self.binding_target = None;
            self.capture_started_at = None;
            self.sync_hotkey_thread();
        } else {
            self.capture_wait_release = false;
        }
    }
}

impl eframe::App for RmrpOverlayApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Force Win32 overlay styles & exact position after winit finishes window creation
        if self.style_frames < 3 {
            if self.hwnd.is_none() {
                if let Ok(wh) = frame.window_handle() {
                    if let RawWindowHandle::Win32(win32_h) = wh.as_raw() {
                        self.hwnd = Some(win32_h.hwnd.get());
                    }
                }
            }
            if let Some(h) = self.hwnd {
                win32::platform::init_overlay_style(h, self.cfg.always_on_top);
                win32::platform::move_resize(
                    h,
                    self.cfg.pos_x.round() as i32,
                    self.cfg.pos_y.round() as i32,
                    self.cfg.width.round() as i32,
                    self.cfg.height.round() as i32,
                    self.cfg.always_on_top,
                );
                if self.passthrough {
                    win32::platform::set_click_through(h, true, self.cfg.always_on_top);
                }
                self.style_frames += 1;
                if self.style_frames < 3 {
                    ctx.request_repaint();
                }
            }
        }

        // Apply freshly downloaded laws/rules if background updater finished
        self.apply_pending_updates();

        // Trigger silent GitHub release check once shortly after startup
        if !self.startup_update_checked
            && self.cfg.auto_check_updates
            && self.started_at.elapsed() > Duration::from_millis(1800)
        {
            self.startup_update_checked = true;
            app_update::spawn_check(Arc::clone(&self.app_update_state), ctx.clone(), true);
        }

        // Exit cleanly if self-updater downloaded & spawned installer/swapper
        let should_exit_for_update = {
            let mut st = self.app_update_state.lock().unwrap();
            if st.ready_to_exit {
                st.ready_to_exit = false;
                true
            } else {
                false
            }
        };
        if should_exit_for_update {
            self.cfg.save();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Process global hotkey signals
        if self.want_toggle_visible.swap(false, Ordering::SeqCst) {
            self.toggle_visibility(ctx);
        }
        if self.want_toggle_passthrough.swap(false, Ordering::SeqCst) {
            self.set_passthrough(!self.passthrough, ctx);
        }
        if self.want_toggle_mode.swap(false, Ordering::SeqCst) {
            let next = match self.cfg.mode {
                AppMode::Gos => AppMode::Admin,
                AppMode::Admin => AppMode::Gos,
            };
            self.switch_mode(next);
            ctx.request_repaint();
        }

        // Handle interactive keybind capture
        self.handle_keybind_capture(ctx);

        // Save position/size changes quietly (skip initial startup frames)
        if self.style_frames >= 3 && self.started_at.elapsed() > Duration::from_millis(1200) {
            if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
                let geom = (outer.min.x, outer.min.y, outer.width(), outer.height());
                if (geom.0 - self.last_geometry.0).abs() > 2.0
                    || (geom.1 - self.last_geometry.1).abs() > 2.0
                    || (geom.2 - self.last_geometry.2).abs() > 2.0
                    || (geom.3 - self.last_geometry.3).abs() > 2.0
                {
                    if self.last_pos_save.elapsed() > Duration::from_millis(600) {
                        self.cfg.pos_x = geom.0;
                        self.cfg.pos_y = geom.1;
                        self.cfg.width = geom.2.max(290.0);
                        self.cfg.height = geom.3.max(260.0);
                        self.cfg.save();
                        self.last_geometry = geom;
                        self.last_pos_save = Instant::now();
                    }
                }
            }
        }

        // Clear toast timer
        if let Some((_, t)) = &self.copied_toast {
            if t.elapsed() > Duration::from_secs(2) {
                self.copied_toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        let pal = self.pal();
        let op = self.cfg.bg_opacity;
        let shell_rounding = CornerRadius::same(14);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(pal.bg(op))
                    .corner_radius(shell_rounding)
                    .stroke(Stroke::new(
                        if self.passthrough { 1.2_f32 } else { 1.0_f32 },
                        if self.passthrough {
                            Color32::from_rgba_unmultiplied(245, 179, 66, 150)
                        } else {
                            pal.border_subtle
                        },
                    ))
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                // === 1. COMPACT DRAGGABLE HEADER ===
                let header_h = 38.0;
                let (header_rect, header_resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), header_h),
                    Sense::drag(),
                );
                if header_resp.drag_started() && !self.passthrough {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }

                ui.painter().rect_filled(
                    header_rect,
                    CornerRadius {
                        nw: 14,
                        ne: 14,
                        sw: 0,
                        se: 0,
                    },
                    pal.header(op),
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(header_rect.left() + 10.0, header_rect.bottom()),
                        Pos2::new(header_rect.right() - 10.0, header_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );

                // Title & dot
                let dot_center = Pos2::new(header_rect.left() + 16.0, header_rect.center().y);
                ui.painter().circle_filled(
                    dot_center,
                    4.0,
                    if self.passthrough {
                        GHOST_TEXT
                    } else {
                        pal.accent
                    },
                );
                let header_title = match self.cfg.mode {
                    AppMode::Gos => "РМРП Законы",
                    AppMode::Admin => "РМРП Правила",
                };
                ui.painter().text(
                    Pos2::new(header_rect.left() + 27.0, header_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    header_title,
                    FontId::proportional(13.5),
                    pal.text_main,
                );

                // Header action buttons (right side)
                let btn_ui_rect = Rect::from_min_max(
                    Pos2::new(header_rect.right() - 186.0, header_rect.top() + 5.0),
                    Pos2::new(header_rect.right() - 8.0, header_rect.bottom() - 5.0),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(btn_ui_rect), |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        if header_icon_btn(ui, pal, "×", "Закрыть программу", true) {
                            self.cfg.save();
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        if header_icon_btn(
                            ui,
                            pal,
                            "—",
                            &format!("Скрыть ({})", self.cfg.toggle_visible_key.display()),
                            false,
                        ) {
                            self.toggle_visibility(ctx);
                        }
                        let in_settings = self.view == ActiveView::Settings;
                        if header_toggle_btn(ui, pal, "⚙", "Настройки", in_settings) {
                            self.view = if in_settings {
                                ActiveView::Browse
                            } else {
                                ActiveView::Settings
                            };
                            self.binding_target = None;
                            self.sync_hotkey_thread();
                        }
                        if header_ghost_pill(
                            ui,
                            pal,
                            self.passthrough,
                            &format!(
                                "Пропускать клики мыши сквозь окно (вернуть: {})",
                                self.cfg.toggle_passthrough_key.display()
                            ),
                        ) {
                            self.set_passthrough(!self.passthrough, ctx);
                        }
                    });
                });

                // === 2. GHOST MODE BANNER ===
                if self.passthrough {
                    let banner_rect = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover())
                        .0;
                    ui.painter().rect_filled(banner_rect, 0, GHOST_BG);
                    ui.painter().text(
                        banner_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!(
                            "Сквозь мышь • нажмите {} чтобы вернуть",
                            self.cfg.toggle_passthrough_key.display()
                        ),
                        FontId::proportional(11.0),
                        GHOST_TEXT,
                    );
                }

                // === 2b. UPDATE AVAILABLE BANNER ===
                let banner_update = {
                    let st = self.app_update_state.lock().unwrap();
                    if !st.dismissed_banner && !st.downloading {
                        st.available.clone()
                    } else {
                        None
                    }
                };
                if let Some(info) = banner_update {
                    let b_rect = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover())
                        .0;
                    ui.painter().rect_filled(b_rect, 0, pal.accent_soft);
                    ui.painter().line_segment(
                        [
                            Pos2::new(b_rect.left(), b_rect.bottom()),
                            Pos2::new(b_rect.right(), b_rect.bottom()),
                        ],
                        Stroke::new(1.0_f32, pal.border_accent),
                    );
                    let row_rect = Rect::from_min_max(
                        Pos2::new(b_rect.left() + 10.0, b_rect.top() + 2.0),
                        Pos2::new(b_rect.right() - 8.0, b_rect.bottom() - 2.0),
                    );
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row_rect), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Доступна v{}", info.version))
                                    .size(11.0)
                                    .strong()
                                    .color(pal.accent),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×").size(12.0).color(pal.text_muted),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .min_size(Vec2::new(20.0, 20.0)),
                                    )
                                    .clicked()
                                {
                                    self.app_update_state.lock().unwrap().dismissed_banner = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Обновить")
                                                .size(10.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(pal.accent_active)
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(0.0, 20.0)),
                                    )
                                    .clicked()
                                {
                                    app_update::spawn_download_and_install(
                                        Arc::clone(&self.app_update_state),
                                        info,
                                        ctx.clone(),
                                    );
                                }
                            });
                        });
                    });
                }

                // === 3. MAIN BODY ===
                let footer_h = 24.0;
                let body_h = (ui.available_height() - footer_h).max(60.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        Frame::new()
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| match self.view {
                                ActiveView::Settings => self.render_settings(ui, ctx, pal),
                                ActiveView::AllLawsMenu => self.render_all_laws_menu(ui, pal),
                                ActiveView::Favorites => self.render_favorites(ui, pal),
                                ActiveView::Calculator => self.render_calculator(ui, pal),
                                ActiveView::Browse => self.render_browse(ui, pal),
                            });
                    },
                );

                // === 4. SLIM FOOTER + RESIZE GRIP ===
                let (footer_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), footer_h),
                    Sense::hover(),
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(footer_rect.left() + 10.0, footer_rect.top()),
                        Pos2::new(footer_rect.right() - 10.0, footer_rect.top()),
                    ],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );

                let status_text = if let Some((msg, _)) = &self.copied_toast {
                    msg.clone()
                } else {
                    format!(
                        "{} скрыть  •  {} мышь  •  {} режим",
                        self.cfg.toggle_visible_key.display(),
                        self.cfg.toggle_passthrough_key.display(),
                        self.cfg.toggle_mode_key.display(),
                    )
                };
                ui.painter().text(
                    Pos2::new(footer_rect.left() + 12.0, footer_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    status_text,
                    FontId::proportional(10.5),
                    if self.copied_toast.is_some() {
                        pal.accent
                    } else {
                        pal.text_muted
                    },
                );

                if !self.passthrough {
                    let grip = Rect::from_min_max(
                        Pos2::new(footer_rect.right() - 18.0, footer_rect.top() + 2.0),
                        Pos2::new(footer_rect.right() - 2.0, footer_rect.bottom() - 2.0),
                    );
                    let grip_resp = ui.interact(grip, ui.id().with("resize_grip"), Sense::drag());
                    if grip_resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                    }
                    if grip_resp.drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::BeginResize(
                            egui::ResizeDirection::SouthEast,
                        ));
                    }
                    let c = if grip_resp.hovered() {
                        pal.accent
                    } else {
                        pal.text_muted
                    };
                    for i in 0..2 {
                        let off = (i as f32) * 4.5 + 3.0;
                        ui.painter().line_segment(
                            [
                                Pos2::new(grip.right() - off - 3.0, grip.bottom() - 2.0),
                                Pos2::new(grip.right() - 2.0, grip.bottom() - off - 3.0),
                            ],
                            Stroke::new(1.2_f32, c),
                        );
                    }
                }
            });
    }
}

impl RmrpOverlayApp {
    fn is_in_calc(&self, doc_id: &str, article_num: &str) -> bool {
        self.calc_entries
            .iter()
            .any(|e| e.doc_id == doc_id && e.article_num == article_num)
    }

    fn toggle_calc_entry(&mut self, doc_idx: usize, item_idx: usize) {
        let entry = {
            let doc = &self.laws_db.laws[doc_idx];
            let item = &doc.items[item_idx];
            build_entry(doc, item)
        };
        if let Some(pos) = self
            .calc_entries
            .iter()
            .position(|e| e.doc_id == entry.doc_id && e.article_num == entry.article_num)
        {
            let removed = self.calc_entries.remove(pos);
            self.toast(format!("Убрано: {}", removed.short_label()));
        } else {
            let lbl = entry.short_label();
            let summary = entry.active().summary();
            self.calc_entries.push(entry);
            self.toast(format!("+ {} ({})", lbl, summary));
        }
    }

    fn render_quick_tabs(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let fav_count = self.cfg.bookmarks_for(self.cfg.mode).len();
        let calc_count = self.calc_entries.len();
        let pinned: &[(&str, &str)] = match self.cfg.mode {
            AppMode::Gos => &[
                ("uk", "УК"),
                ("upk", "УПК"),
                ("pdd", "ДК"),
                ("koap", "КоАП"),
                ("pk", "ПК"),
                ("constitution", "КРФ"),
            ],
            AppMode::Admin => &[
                ("main", "Проект"),
                ("admins", "Адм"),
                ("leaders", "Лид"),
                ("families", "Семьи"),
                ("crime_main", "Крайм"),
                ("gos_main", "Гос"),
                ("kidnap", "Похищ"),
            ],
        };
        ScrollArea::horizontal()
            .id_salt(("tabs_scroll", self.cfg.mode as u8))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.5;
                    let fav_label = if fav_count > 0 {
                        format!("★{}", fav_count)
                    } else {
                        "★".into()
                    };
                    if tab_pill(ui, pal, &fav_label, self.view == ActiveView::Favorites) {
                        self.view = if self.view == ActiveView::Favorites {
                            ActiveView::Browse
                        } else {
                            ActiveView::Favorites
                        };
                        self.selected_article = None;
                    }
                    if self.cfg.mode == AppMode::Gos {
                        let calc_label = if calc_count > 0 {
                            format!("Срок{}", calc_count)
                        } else {
                            "Срок".into()
                        };
                        if tab_pill(ui, pal, &calc_label, self.view == ActiveView::Calculator) {
                            self.view = if self.view == ActiveView::Calculator {
                                ActiveView::Browse
                            } else {
                                ActiveView::Calculator
                            };
                            self.selected_article = None;
                        }
                    }
                    for &(id, label) in pinned {
                        if let Some(idx) = self.active_db().laws.iter().position(|l| l.id == id) {
                            let active = self.view == ActiveView::Browse
                                && self.selected_law_idx == Some(idx)
                                && !self.search_scope_all;
                            if tab_pill(ui, pal, label, active) {
                                self.view = ActiveView::Browse;
                                self.selected_law_idx = Some(idx);
                                self.selected_article = None;
                                self.search_scope_all = false;
                            }
                        }
                    }
                    if tab_pill(ui, pal, "Все+", self.view == ActiveView::AllLawsMenu) {
                        self.view = ActiveView::AllLawsMenu;
                        self.selected_article = None;
                    }
                });
            });
    }

    fn render_browse(&mut self, ui: &mut egui::Ui, pal: Palette) {
        self.render_quick_tabs(ui, pal);
        ui.add_space(6.0);

        // Search box + scope toggle
        let hint = match self.cfg.mode {
            AppMode::Gos => "Поиск: 105, убийство, пдд...",
            AppMode::Admin => "Поиск: DM, PG, 1.1, читы...",
        };
        let scope_tip = match self.cfg.mode {
            AppMode::Gos => {
                if self.search_scope_all {
                    "Поиск по всем 31 законам"
                } else {
                    "Поиск только в выбранном законе"
                }
            }
            AppMode::Admin => {
                if self.search_scope_all {
                    "Поиск по всем правилам проекта"
                } else {
                    "Поиск только в выбранном разделе правил"
                }
            }
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let search_w = (ui.available_width() - 56.0).max(120.0);
            let resp = ui.add_sized(
                Vec2::new(search_w, 28.0),
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text(RichText::new(hint).color(pal.text_muted))
                    .text_color(pal.text_main)
                    .background_color(pal.input())
                    .margin(Margin::symmetric(9, 5)),
            );
            if resp.changed() {
                self.selected_article = None;
            }
            let scope_label = if self.search_scope_all { "Везде" } else { "Тут" };
            if small_pill_btn(ui, pal, scope_label, scope_tip, self.search_scope_all) {
                self.search_scope_all = !self.search_scope_all;
                self.selected_article = None;
            }
        });

        ui.add_space(6.0);

        if let Some((law_idx, item_idx)) = self.selected_article {
            self.render_article_detail(ui, pal, law_idx, item_idx);
            return;
        }

        let op = self.cfg.bg_opacity;
        let fs = self.cfg.font_size;
        let is_admin = self.cfg.mode == AppMode::Admin;
        let mode = self.cfg.mode;

        // Search mode
        if !self.search_query.trim().is_empty() {
            let scope = if self.search_scope_all {
                None
            } else {
                self.selected_law_idx
            };
            let hits = search_laws(self.active_db(), &self.search_query, scope, 80);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Найдено: {}", hits.len()))
                        .size(11.0)
                        .color(pal.text_muted),
                );
                if ui
                    .small_button(RichText::new("Сброс").size(10.5).color(pal.accent))
                    .clicked()
                {
                    self.search_query.clear();
                }
            });
            ui.add_space(3.0);

            let mut open_req: Option<(usize, usize)> = None;
            let mut star_req: Option<Bookmark> = None;
            let mut copy_req: Option<String> = None;
            let mut calc_req: Option<(usize, usize)> = None;

            ScrollArea::vertical()
                .id_salt(("search_results_scroll", mode as u8))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if hits.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Ничего не найдено")
                                    .size(fs)
                                    .color(pal.text_muted),
                            );
                            if !self.search_scope_all {
                                let btn_txt = match mode {
                                    AppMode::Gos => "Искать во всех законах",
                                    AppMode::Admin => "Искать во всех правилах",
                                };
                                if ui.button(btn_txt).clicked() {
                                    self.search_scope_all = true;
                                }
                            }
                        });
                        return;
                    }
                    let db = match mode {
                        AppMode::Gos => &self.laws_db,
                        AppMode::Admin => &self.rules_db,
                    };
                    for hit in hits {
                        let doc = &db.laws[hit.law_idx];
                        let item = &doc.items[hit.item_idx];
                        let preview = make_snippet(&item.body, &self.search_query, 125);
                        let starred = self.cfg.is_bookmarked(mode, &doc.id, &item.header);
                        let calc_state = if !is_admin
                            && item.kind == "article"
                            && is_calculable_doc(&doc.id)
                        {
                            Some(self.is_in_calc(&doc.id, &item.number))
                        } else {
                            None
                        };
                        let badge = if self.search_scope_all {
                            Some(doc.short_name.as_str())
                        } else {
                            None
                        };
                        match article_card(
                            ui,
                            pal,
                            badge,
                            item,
                            &preview,
                            starred,
                            calc_state,
                            op,
                            fs,
                            ("sr", hit.law_idx, hit.item_idx),
                        ) {
                            CardAction::Open => open_req = Some((hit.law_idx, hit.item_idx)),
                            CardAction::ToggleStar => {
                                star_req = Some(Bookmark {
                                    doc_id: doc.id.clone(),
                                    item_header: item.header.clone(),
                                    item_number: item.number.clone(),
                                });
                            }
                            CardAction::CopyTemplate => {
                                copy_req = Some(format_copy_template(is_admin, doc, item));
                            }
                            CardAction::ToggleCalc => {
                                calc_req = Some((hit.law_idx, hit.item_idx));
                            }
                            CardAction::None => {}
                        }
                        ui.add_space(4.0);
                    }
                });

            self.apply_card_actions(
                ctx_copy_placeholder(ui),
                open_req,
                star_req,
                copy_req,
                calc_req,
            );
            return;
        }

        // Normal browse mode
        let Some(law_idx) = self.selected_law_idx else {
            self.view = ActiveView::AllLawsMenu;
            return;
        };
        let doc_len = match mode {
            AppMode::Gos => self.laws_db.laws.len(),
            AppMode::Admin => self.rules_db.laws.len(),
        };
        if law_idx >= doc_len {
            self.selected_law_idx = Some(0);
            return;
        }

        let (doc_id, doc_short, doc_count, doc_url) = {
            let doc = match mode {
                AppMode::Gos => &self.laws_db.laws[law_idx],
                AppMode::Admin => &self.rules_db.laws[law_idx],
            };
            (
                doc.id.clone(),
                doc.short_name.clone(),
                doc.article_count,
                doc.url.clone(),
            )
        };
        let count_unit = if is_admin { "п." } else { "ст." };

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&doc_short)
                    .size(fs + 0.5)
                    .strong()
                    .color(pal.accent),
            );
            if doc_count > 0 {
                ui.label(
                    RichText::new(format!("• {} {}", doc_count, count_unit))
                        .size(11.0)
                        .color(pal.text_muted),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Форум ↗").size(10.5).color(pal.text_muted))
                            .fill(Color32::TRANSPARENT),
                    )
                    .on_hover_text(&doc_url)
                    .clicked()
                {
                    win32::platform::open_url(&doc_url);
                }
            });
        });
        ui.add_space(3.0);

        let mut open_req: Option<(usize, usize)> = None;
        let mut star_req: Option<Bookmark> = None;
        let mut copy_req: Option<String> = None;
        let mut calc_req: Option<(usize, usize)> = None;

        ScrollArea::vertical()
            .id_salt(("law_items_scroll", mode as u8, law_idx))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let doc = match mode {
                    AppMode::Gos => &self.laws_db.laws[law_idx],
                    AppMode::Admin => &self.rules_db.laws[law_idx],
                };
                for (item_idx, item) in doc.items.iter().enumerate() {
                    let is_hdr = item.kind == "section" || item.kind == "chapter";
                    if is_hdr && item.body.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(&item.header)
                                .size((fs - 1.5).max(10.5))
                                .strong()
                                .color(pal.section_text),
                        );
                        ui.add_space(2.0);
                        continue;
                    }
                    let preview = make_snippet(&item.body, "", 115);
                    let starred = self.cfg.is_bookmarked(mode, &doc_id, &item.header);
                    let calc_state = if !is_admin
                        && item.kind == "article"
                        && is_calculable_doc(&doc_id)
                    {
                        Some(self.is_in_calc(&doc_id, &item.number))
                    } else {
                        None
                    };
                    if is_hdr {
                        ui.add_space(4.0);
                    }
                    match article_card(
                        ui,
                        pal,
                        None,
                        item,
                        &preview,
                        starred,
                        calc_state,
                        op,
                        fs,
                        ("it", law_idx, item_idx),
                    ) {
                        CardAction::Open => open_req = Some((law_idx, item_idx)),
                        CardAction::ToggleStar => {
                            star_req = Some(Bookmark {
                                doc_id: doc_id.clone(),
                                item_header: item.header.clone(),
                                item_number: item.number.clone(),
                            });
                        }
                        CardAction::CopyTemplate => {
                            copy_req = Some(format_copy_template(is_admin, doc, item));
                        }
                        CardAction::ToggleCalc => {
                            calc_req = Some((law_idx, item_idx));
                        }
                        CardAction::None => {}
                    }
                    ui.add_space(4.0);
                }
            });

        self.apply_card_actions(
            ctx_copy_placeholder(ui),
            open_req,
            star_req,
            copy_req,
            calc_req,
        );
    }

    fn apply_card_actions(
        &mut self,
        ctx: egui::Context,
        open_req: Option<(usize, usize)>,
        star_req: Option<Bookmark>,
        copy_req: Option<String>,
        calc_req: Option<(usize, usize)>,
    ) {
        if let Some(target) = open_req {
            self.selected_article = Some(target);
        }
        if let Some((di, ii)) = calc_req {
            self.toggle_calc_entry(di, ii);
        }
        if let Some(bm) = star_req {
            let added = self.cfg.toggle_bookmark(self.cfg.mode, bm);
            self.toast(if added {
                "Добавлено в избранное ★"
            } else {
                "Убрано из избранного"
            });
        }
        if let Some(tpl) = copy_req {
            ctx.copy_text(tpl.clone());
            let short = if tpl.chars().count() > 28 {
                format!("{}…", tpl.chars().take(26).collect::<String>())
            } else {
                tpl
            };
            self.toast(format!("Скопировано: {}", short));
        }
    }

    fn render_favorites(&mut self, ui: &mut egui::Ui, pal: Palette) {
        self.render_quick_tabs(ui, pal);
        ui.add_space(6.0);

        if let Some((law_idx, item_idx)) = self.selected_article {
            self.render_article_detail(ui, pal, law_idx, item_idx);
            return;
        }

        let op = self.cfg.bg_opacity;
        let fs = self.cfg.font_size;
        let mode = self.cfg.mode;
        let is_admin = mode == AppMode::Admin;
        let list: Vec<Bookmark> = self.cfg.bookmarks_for(mode).to_vec();

        ui.label(
            RichText::new(format!("Избранное • {}", list.len()))
                .size(fs)
                .strong()
                .color(pal.accent),
        );
        ui.add_space(4.0);

        if list.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Пока пусто")
                        .size(fs + 0.5)
                        .color(pal.text_muted),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Нажми ☆ на любой статье или пункте, чтобы закрепить его здесь.")
                        .size(11.5)
                        .color(pal.text_muted),
                );
            });
            return;
        }

        let mut open_req: Option<(usize, usize)> = None;
        let mut star_req: Option<Bookmark> = None;
        let mut copy_req: Option<String> = None;
        let mut calc_req: Option<(usize, usize)> = None;

        ScrollArea::vertical()
            .id_salt(("fav_scroll", mode as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let db = match mode {
                    AppMode::Gos => &self.laws_db,
                    AppMode::Admin => &self.rules_db,
                };
                for (bi, bm) in list.iter().enumerate() {
                    let found = db
                        .laws
                        .iter()
                        .enumerate()
                        .find(|(_, d)| d.id == bm.doc_id)
                        .and_then(|(di, d)| {
                            d.items
                                .iter()
                                .enumerate()
                                .find(|(_, it)| it.header == bm.item_header)
                                .map(|(ii, it)| (di, d, ii, it))
                        });
                    if let Some((di, doc, ii, item)) = found {
                        let preview = make_snippet(&item.body, "", 115);
                        let calc_state = if !is_admin
                            && item.kind == "article"
                            && is_calculable_doc(&doc.id)
                        {
                            Some(self.is_in_calc(&doc.id, &item.number))
                        } else {
                            None
                        };
                        match article_card(
                            ui,
                            pal,
                            Some(&doc.short_name),
                            item,
                            &preview,
                            true,
                            calc_state,
                            op,
                            fs,
                            ("fv", bi, ii),
                        ) {
                            CardAction::Open => open_req = Some((di, ii)),
                            CardAction::ToggleStar => star_req = Some(bm.clone()),
                            CardAction::CopyTemplate => {
                                copy_req = Some(format_copy_template(is_admin, doc, item));
                            }
                            CardAction::ToggleCalc => calc_req = Some((di, ii)),
                            CardAction::None => {}
                        }
                        ui.add_space(4.0);
                    }
                }
            });

        self.apply_card_actions(
            ctx_copy_placeholder(ui),
            open_req,
            star_req,
            copy_req,
            calc_req,
        );
    }

    fn render_calculator(&mut self, ui: &mut egui::Ui, pal: Palette) {
        self.render_quick_tabs(ui, pal);
        ui.add_space(6.0);

        let op = self.cfg.bg_opacity;
        let fs = self.cfg.font_size;
        let summary = compute_summary(&self.calc_entries, self.calc_cap_15);
        let mut reason_text = format_reason_text(&self.calc_entries, self.calc_full_style);

        // === TOP SUMMARY CARD ===
        Frame::new()
            .fill(pal.card(op))
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0_f32, pal.border_accent))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let main_term = if self.calc_entries.is_empty() {
                        "0 лет".to_string()
                    } else if summary.total_years > 0 {
                        format_years(summary.total_years)
                    } else if summary.arrest_days_only > 0 {
                        format!("{} сут.", summary.arrest_days_only)
                    } else if summary.fine_max > 0 {
                        "Штраф".to_string()
                    } else {
                        "0 лет".to_string()
                    };
                    ui.label(
                        RichText::new(main_term)
                            .size(20.0)
                            .strong()
                            .color(pal.accent),
                    );
                    if summary.capped_by_30_2 {
                        ui.label(
                            RichText::new(format!("(из {} • ст. 30.2)", summary.raw_years))
                                .size(10.5)
                                .color(GHOST_TEXT),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if summary.max_stars > 0 {
                            ui.label(
                                RichText::new("★".repeat(summary.max_stars as usize))
                                    .size(12.0)
                                    .color(STAR_ACTIVE),
                            );
                        }
                        if summary.fine_max > 0 {
                            let f_txt = if summary.fine_min == summary.fine_max {
                                format!("{} ₽", format_rub(summary.fine_max))
                            } else {
                                format!(
                                    "{}–{} ₽",
                                    format_rub(summary.fine_min),
                                    format_rub(summary.fine_max)
                                )
                            };
                            Frame::new()
                                .fill(pal.accent_soft)
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(f_txt).size(10.5).color(pal.text_main),
                                    );
                                });
                        }
                    });
                });

                if summary.koap_arrest_converted || summary.license_revoke {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if summary.koap_arrest_converted {
                            ui.label(
                                RichText::new("+1 год за арест КоАП (ст. 30.4 УК)")
                                    .size(10.0)
                                    .color(pal.text_muted),
                            );
                        }
                        if summary.license_revoke {
                            ui.label(
                                RichText::new("• Лишение прав")
                                    .size(10.0)
                                    .color(GHOST_TEXT),
                            );
                        }
                    });
                }

                ui.add_space(5.0);
                // Generated text to write + copy button
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let text_w = (ui.available_width() - 80.0).max(120.0);
                    ui.add_sized(
                        Vec2::new(text_w, 26.0),
                        egui::TextEdit::singleline(&mut reason_text)
                            .hint_text(
                                RichText::new("Выбери статьи ниже (напр. 31 УК, 38 УК, 39 УК)")
                                    .color(pal.text_muted),
                            )
                            .text_color(pal.text_main)
                            .background_color(pal.input())
                            .margin(Margin::symmetric(8, 4))
                            .interactive(true),
                    );
                    let copy_txt = format_reason_text(&self.calc_entries, self.calc_full_style);
                    let can_copy = !copy_txt.is_empty();
                    let c_btn = egui::Button::new(
                        RichText::new("Копир.")
                            .size(11.0)
                            .strong()
                            .color(if can_copy {
                                Color32::WHITE
                            } else {
                                pal.text_muted
                            }),
                    )
                    .fill(if can_copy {
                        pal.accent_active
                    } else {
                        pal.accent_soft
                    })
                    .stroke(Stroke::new(1.0_f32, pal.border_accent))
                    .corner_radius(CornerRadius::same(7))
                    .min_size(Vec2::new(72.0, 26.0));
                    if ui.add_enabled(can_copy, c_btn).clicked() {
                        ui.ctx().copy_text(copy_txt.clone());
                        self.toast(format!("Скопировано: {}", copy_txt));
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.checkbox(
                        &mut self.calc_cap_15,
                        RichText::new("Лимит 15 лет").size(10.5).color(pal.text_muted),
                    );
                    let style_lbl = if self.calc_full_style {
                        "Полн."
                    } else {
                        "Коротко"
                    };
                    if small_pill_btn(
                        ui,
                        pal,
                        style_lbl,
                        "Переключить: «31 УК, 38 УК» / «ст. 31 УК РФ, ч.1 ст. 38 УК РФ»",
                        self.calc_full_style,
                    ) {
                        self.calc_full_style = !self.calc_full_style;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !self.calc_entries.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Очистить").size(10.5).color(ERR_RED),
                                    )
                                    .fill(Color32::TRANSPARENT),
                                )
                                .clicked()
                        {
                            self.calc_entries.clear();
                            self.toast("Калькулятор очищен");
                        }
                    });
                });
            });

        ui.add_space(6.0);

        // === QUICK ADD SEARCH BAR ===
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let sw = ui.available_width();
            ui.add_sized(
                Vec2::new(sw, 26.0),
                egui::TextEdit::singleline(&mut self.calc_search)
                    .hint_text(
                        RichText::new("+ Добавить статью: 37, 38, 39, кража, 9.1...")
                            .color(pal.text_muted),
                    )
                    .text_color(pal.text_main)
                    .background_color(pal.input())
                    .margin(Margin::symmetric(8, 4)),
            );
        });
        ui.add_space(4.0);

        let mut toggle_req: Option<(usize, usize)> = None;
        let mut remove_idx: Option<usize> = None;

        ScrollArea::vertical()
            .id_salt("calc_list_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Quick search results for adding articles inline
                if !self.calc_search.trim().is_empty() {
                    let matches = search_calculable(&self.laws_db, &self.calc_search, 16);
                    if matches.is_empty() {
                        ui.label(
                            RichText::new("Нет подходящих статей УК / КоАП")
                                .size(11.0)
                                .color(pal.text_muted),
                        );
                    } else {
                        for (di, ii, doc, item) in matches {
                            let added = self.is_in_calc(&doc.id, &item.number);
                            let temp = build_entry(doc, item);
                            let tag = if doc.id == "uk" { "УК" } else { "КоАП" };
                            let sum_txt = if temp.variants.len() > 1 {
                                format!(
                                    "{} – {}",
                                    temp.variants[0].summary(),
                                    temp.variants.last().unwrap().part_label
                                )
                            } else {
                                temp.active().summary()
                            };
                            Frame::new()
                                .fill(pal.card(op))
                                .corner_radius(CornerRadius::same(7))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if added {
                                        pal.border_accent
                                    } else {
                                        pal.border_subtle
                                    },
                                ))
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let left_w = (ui.available_width() - 32.0).max(80.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(left_w, 0.0),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    Frame::new()
                                                        .fill(pal.accent_active)
                                                        .corner_radius(CornerRadius::same(4))
                                                        .inner_margin(Margin::symmetric(4, 0))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(tag)
                                                                    .size(9.5)
                                                                    .strong()
                                                                    .color(Color32::WHITE),
                                                            );
                                                        });
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} {}",
                                                            item.number, temp.title
                                                        ))
                                                        .size((fs - 1.0).max(10.5))
                                                        .strong()
                                                        .color(pal.text_main),
                                                    );
                                                });
                                                ui.label(
                                                    RichText::new(sum_txt)
                                                        .size(10.0)
                                                        .color(pal.text_muted),
                                                );
                                            },
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let btn = egui::Button::new(
                                                    RichText::new(if added { "✓" } else { "+" })
                                                        .size(13.0)
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(if added {
                                                    pal.accent_active
                                                } else {
                                                    pal.accent_soft
                                                })
                                                .stroke(Stroke::new(1.0_f32, pal.border_accent))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(26.0, 24.0));
                                                if ui.add(btn).clicked() {
                                                    toggle_req = Some((di, ii));
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(3.0);
                        }
                    }
                    return;
                }

                // Selected articles list
                if self.calc_entries.is_empty() {
                    ui.add_space(18.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Пока ничего не добавлено")
                                .size(fs)
                                .color(pal.text_muted),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("Вбей номер статьи выше или жми «+» на карточках УК / КоАП.")
                                .size(11.0)
                                .color(pal.text_muted),
                        );
                    });
                    return;
                }

                ui.label(
                    RichText::new(format!("Выбранные статьи ({}):", self.calc_entries.len()))
                        .size(11.0)
                        .color(pal.text_muted),
                );
                ui.add_space(3.0);

                for idx in 0..self.calc_entries.len() {
                    let entry = &mut self.calc_entries[idx];
                    Frame::new()
                        .fill(pal.card(op))
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                        .inner_margin(Margin::symmetric(9, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let lw = (ui.available_width() - 28.0).max(80.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(lw, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                            Frame::new()
                                                .fill(pal.accent_active)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(Margin::symmetric(4, 1))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(entry.short_label())
                                                            .size(10.5)
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    );
                                                });
                                            if entry.variants.len() > 1 {
                                                for vi in 0..entry.variants.len() {
                                                    let act = entry.selected_variant == vi;
                                                    let lbl = &entry.variants[vi].part_label;
                                                    let vb = egui::Button::new(
                                                        RichText::new(lbl).size(9.8).color(
                                                            if act {
                                                                Color32::WHITE
                                                            } else {
                                                                pal.text_muted
                                                            },
                                                        ),
                                                    )
                                                    .fill(if act {
                                                        pal.accent_active
                                                    } else {
                                                        pal.accent_soft
                                                    })
                                                    .corner_radius(CornerRadius::same(4))
                                                    .min_size(Vec2::new(0.0, 17.0));
                                                    if ui.add(vb).clicked() {
                                                        entry.selected_variant = vi;
                                                    }
                                                }
                                            }
                                            ui.label(
                                                RichText::new(entry.active().summary())
                                                    .size(10.5)
                                                    .color(pal.accent),
                                            );
                                        });
                                        if !entry.title.is_empty() {
                                            ui.label(
                                                RichText::new(&entry.title)
                                                    .size(10.2)
                                                    .color(pal.text_muted),
                                            );
                                        }
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×").size(13.5).color(ERR_RED),
                                            )
                                            .fill(Color32::TRANSPARENT)
                                            .min_size(Vec2::new(22.0, 22.0)),
                                        )
                                        .on_hover_text("Убрать из расчёта")
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                });
                            });
                        });
                    ui.add_space(3.0);
                }
            });

        if let Some((di, ii)) = toggle_req {
            self.toggle_calc_entry(di, ii);
        }
        if let Some(idx) = remove_idx {
            let removed = self.calc_entries.remove(idx);
            self.toast(format!("Убрано: {}", removed.short_label()));
        }
    }

    fn render_article_detail(
        &mut self,
        ui: &mut egui::Ui,
        pal: Palette,
        law_idx: usize,
        item_idx: usize,
    ) {
        let mode = self.cfg.mode;
        let is_admin = mode == AppMode::Admin;
        let (doc_id, doc_short, hdr, body, template, prev_idx, next_idx) = {
            let doc = match mode {
                AppMode::Gos => &self.laws_db.laws[law_idx],
                AppMode::Admin => &self.rules_db.laws[law_idx],
            };
            let item = &doc.items[item_idx];
            let prev = (0..item_idx)
                .rev()
                .find(|&i| doc.items[i].kind == "article");
            let next = ((item_idx + 1)..doc.items.len()).find(|&i| doc.items[i].kind == "article");
            (
                doc.id.clone(),
                doc.short_name.clone(),
                item.header.clone(),
                item.body.clone(),
                format_copy_template(is_admin, doc, item),
                prev,
                next,
            )
        };
        let item_num = match mode {
            AppMode::Gos => self.laws_db.laws[law_idx].items[item_idx].number.clone(),
            AppMode::Admin => self.rules_db.laws[law_idx].items[item_idx].number.clone(),
        };
        let fs = self.cfg.font_size;
        let op = self.cfg.bg_opacity;
        let starred = self.cfg.is_bookmarked(mode, &doc_id, &hdr);
        let (prev_lbl, next_lbl) = if is_admin {
            ("← Пред. пункт", "След. пункт →")
        } else {
            ("← Пред. статья", "След. статья →")
        };

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if small_pill_btn(ui, pal, "← Назад", "Вернуться к списку", false) {
                self.selected_article = None;
            }
            let star_glyph = if starred { "★" } else { "☆" };
            let star_btn = egui::Button::new(
                RichText::new(star_glyph)
                    .size(13.5)
                    .color(if starred { STAR_ACTIVE } else { pal.text_muted }),
            )
            .fill(pal.accent_soft)
            .stroke(Stroke::new(1.0_f32, pal.border_subtle))
            .corner_radius(CornerRadius::same(7))
            .min_size(Vec2::new(28.0, 26.0));
            if ui
                .add(star_btn)
                .on_hover_text(if starred {
                    "Убрать из избранного"
                } else {
                    "Добавить в избранное"
                })
                .clicked()
            {
                let added = self.cfg.toggle_bookmark(
                    mode,
                    Bookmark {
                        doc_id: doc_id.clone(),
                        item_header: hdr.clone(),
                        item_number: item_num.clone(),
                    },
                );
                self.toast(if added {
                    "Добавлено в избранное ★"
                } else {
                    "Убрано из избранного"
                });
            }
            if !is_admin && is_calculable_doc(&doc_id) {
                let in_calc = self.is_in_calc(&doc_id, &item_num);
                let calc_lbl = if in_calc { "✓ В сроке" } else { "+ Срок" };
                if small_pill_btn(
                    ui,
                    pal,
                    calc_lbl,
                    "Добавить или убрать статью в калькуляторе срока",
                    in_calc,
                ) {
                    self.toggle_calc_entry(law_idx, item_idx);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if small_pill_btn(ui, pal, "Текст", "Скопировать весь текст", false) {
                    let full = if body.is_empty() {
                        hdr.clone()
                    } else {
                        format!("{}\n\n{}", hdr, body)
                    };
                    ui.ctx().copy_text(full);
                    self.toast("Весь текст скопирован");
                }
                if small_pill_btn(
                    ui,
                    pal,
                    "Шаблон",
                    &format!("Скопировать: {}", template),
                    true,
                ) {
                    ui.ctx().copy_text(template.clone());
                    self.toast(format!("Скопировано: {}", template));
                }
            });
        });

        ui.add_space(4.0);
        ui.label(RichText::new(&doc_short).size(11.0).color(pal.text_muted));
        ui.add_space(3.0);

        ScrollArea::vertical()
            .id_salt(("article_detail", mode as u8, law_idx, item_idx))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::new()
                    .fill(pal.card(op))
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(&hdr)
                                .size(fs + 1.5)
                                .strong()
                                .color(pal.accent),
                        );
                        if !body.is_empty() {
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&body).size(fs).color(pal.text_main),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        }
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Some(prev) = prev_idx {
                        if small_pill_btn(ui, pal, prev_lbl, "", false) {
                            self.selected_article = Some((law_idx, prev));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(next) = next_idx {
                            if small_pill_btn(ui, pal, next_lbl, "", false) {
                                self.selected_article = Some((law_idx, next));
                            }
                        }
                    });
                });
            });
    }

    fn render_all_laws_menu(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let op = self.cfg.bg_opacity;
        let fs = self.cfg.font_size;
        let (menu_title, unit_lbl) = match self.cfg.mode {
            AppMode::Gos => ("Все законы", "ст."),
            AppMode::Admin => ("Все правила проекта", "п."),
        };
        let active_len = self.active_db().laws.len();
        let active_total = self.active_db().total_articles();

        ui.horizontal(|ui| {
            if small_pill_btn(ui, pal, "← Назад", "", false) {
                self.view = ActiveView::Browse;
            }
            ui.label(
                RichText::new(format!(
                    "{} ({} / {} {})",
                    menu_title, active_len, active_total, unit_lbl
                ))
                .size(fs)
                .strong()
                .color(pal.text_main),
            );
        });
        ui.add_space(6.0);

        ScrollArea::vertical()
            .id_salt(("all_laws_scroll", self.cfg.mode as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut last_cat = String::new();
                let mut chosen: Option<usize> = None;

                for (idx, law) in self.active_db().laws.iter().enumerate() {
                    if law.category != last_cat {
                        if !last_cat.is_empty() {
                            ui.add_space(6.0);
                        }
                        ui.label(
                            RichText::new(law.category.to_uppercase())
                                .size(10.5)
                                .strong()
                                .color(pal.accent),
                        );
                        ui.add_space(2.0);
                        last_cat = law.category.clone();
                    }

                    let is_sel = self.selected_law_idx == Some(idx);
                    let resp = Frame::new()
                        .fill(if is_sel { pal.accent_soft } else { pal.card(op) })
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_sel {
                                pal.border_accent
                            } else {
                                pal.border_subtle
                            },
                        ))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&law.short_name)
                                        .size(fs)
                                        .strong()
                                        .color(pal.text_main),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if law.article_count > 0 {
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {}",
                                                law.article_count, unit_lbl
                                            ))
                                            .size(10.5)
                                            .color(pal.text_muted),
                                        );
                                    }
                                });
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        chosen = Some(idx);
                    }
                    ui.add_space(3.0);
                }

                if let Some(idx) = chosen {
                    self.selected_law_idx = Some(idx);
                    self.selected_article = None;
                    self.search_query.clear();
                    self.search_scope_all = false;
                    self.view = ActiveView::Browse;
                }
            });
    }

    fn render_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: Palette) {
        let op = self.cfg.bg_opacity;
        ui.horizontal(|ui| {
            if small_pill_btn(ui, pal, "← Назад", "", false) {
                self.view = ActiveView::Browse;
                self.binding_target = None;
                self.sync_hotkey_thread();
            }
            ui.label(
                RichText::new("Настройки")
                    .size(14.0)
                    .strong()
                    .color(pal.text_main),
            );
        });
        ui.add_space(8.0);

        ScrollArea::vertical()
            .id_salt("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Mode switcher card
                let mut new_mode: Option<AppMode> = None;
                let current_mode = self.cfg.mode;
                settings_card(ui, pal, op, "Режим работы", |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let half_w = ((ui.available_width() - 6.0) * 0.5).max(100.0);

                        for (m, label) in [
                            (AppMode::Gos, "Госник (законы)"),
                            (AppMode::Admin, "Админ (правила)"),
                        ] {
                            let active = current_mode == m;
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(12.0)
                                    .strong()
                                    .color(if active { Color32::WHITE } else { pal.text_muted }),
                            )
                            .fill(if active {
                                pal.accent_active
                            } else {
                                pal.accent_soft
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active {
                                    pal.border_accent
                                } else {
                                    pal.border_subtle
                                },
                            ))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(half_w, 30.0));
                            if ui.add(btn).clicked() {
                                new_mode = Some(m);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    let desc = match current_mode {
                        AppMode::Gos => {
                            "Показывает все 31 закон и кодекс РМРП (УК, УПК, ПДД/ДК, КоАП и др.)."
                        }
                        AppMode::Admin => {
                            "Убирает все гос-законы и показывает правила проекта, админов, лидеров, крайма и гос. орг."
                        }
                    };
                    ui.label(RichText::new(desc).size(10.8).color(pal.text_muted));
                });
                if let Some(m) = new_mode {
                    self.switch_mode(m);
                }

                ui.add_space(8.0);

                // Hotkeys card
                settings_card(ui, pal, op, "Горячие клавиши", |ui| {
                    self.render_keybind_row(
                        ui,
                        pal,
                        "Показать / скрыть:",
                        BindingTarget::ToggleVisible,
                        &self.cfg.toggle_visible_key.display(),
                    );
                    ui.add_space(5.0);
                    self.render_keybind_row(
                        ui,
                        pal,
                        "Сквозь мышь (вкл/выкл):",
                        BindingTarget::TogglePassthrough,
                        &self.cfg.toggle_passthrough_key.display(),
                    );
                    ui.add_space(5.0);
                    self.render_keybind_row(
                        ui,
                        pal,
                        "Смена режима (Гос/Адм):",
                        BindingTarget::ToggleMode,
                        &self.cfg.toggle_mode_key.display(),
                    );
                    if self.binding_target.is_some() {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Нажмите любую клавишу (или Esc для отмены)…")
                                .size(11.0)
                                .color(GHOST_TEXT),
                        );
                    }
                });

                ui.add_space(8.0);

                // Theme & Appearance card
                let mut new_theme: Option<AppTheme> = None;
                let cur_theme = self.cfg.theme;
                settings_card(ui, pal, op, "Тема и внешний вид", |ui| {
                    ui.label(RichText::new("Цветовая тема:").size(11.5).color(pal.text_muted));
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let third_w = ((ui.available_width() - 10.0) / 3.0).max(60.0);
                        for (t, name, swatch) in [
                            (AppTheme::Blue, "Синяя", Color32::from_rgb(86, 172, 255)),
                            (AppTheme::Indigo, "Индиго", Color32::from_rgb(145, 155, 255)),
                            (AppTheme::Cyan, "Циан", Color32::from_rgb(68, 206, 232)),
                        ] {
                            let active = cur_theme == t;
                            let btn = egui::Button::new(
                                RichText::new(format!("● {}", name))
                                    .size(11.5)
                                    .color(if active { Color32::WHITE } else { swatch }),
                            )
                            .fill(if active {
                                pal.accent_active
                            } else {
                                pal.accent_soft
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active {
                                    pal.border_accent
                                } else {
                                    pal.border_subtle
                                },
                            ))
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(third_w, 26.0));
                            if ui.add(btn).clicked() {
                                new_theme = Some(t);
                            }
                        }
                    });

                    ui.add_space(8.0);
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Прозрачность фона:")
                                .size(12.0)
                                .color(pal.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{}%", (self.cfg.bg_opacity * 100.0).round()))
                                    .size(11.5)
                                    .color(pal.accent),
                            );
                        });
                    });
                    if ui
                        .add(
                            egui::Slider::new(&mut self.cfg.bg_opacity, 0.30..=1.0)
                                .show_value(false),
                        )
                        .changed()
                    {
                        changed = true;
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Размер текста:")
                                .size(12.0)
                                .color(pal.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{:.0} px", self.cfg.font_size))
                                    .size(11.5)
                                    .color(pal.accent),
                            );
                        });
                    });
                    if ui
                        .add(
                            egui::Slider::new(&mut self.cfg.font_size, 11.0..=18.0)
                                .show_value(false),
                        )
                        .changed()
                    {
                        changed = true;
                    }

                    ui.add_space(8.0);
                    if ui
                        .checkbox(
                            &mut self.cfg.always_on_top,
                            RichText::new("Всегда поверх игры")
                                .size(12.0)
                                .color(pal.text_main),
                        )
                        .changed()
                    {
                        changed = true;
                        if let Some(h) = self.hwnd {
                            win32::platform::set_always_on_top(h, self.cfg.always_on_top);
                        }
                    }

                    ui.add_space(8.0);
                    ui.label(RichText::new("Размер окна:").size(11.5).color(pal.text_muted));
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        if small_pill_btn(ui, pal, "Мини", "330×420", false) {
                            self.apply_size_preset(330.0, 420.0, ctx);
                        }
                        if small_pill_btn(ui, pal, "Норм", "400×520", false) {
                            self.apply_size_preset(400.0, 520.0, ctx);
                        }
                        if small_pill_btn(ui, pal, "Больше", "480×640", false) {
                            self.apply_size_preset(480.0, 640.0, ctx);
                        }
                    });

                    ui.add_space(8.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Вернуть в левый верхний угол")
                                    .size(12.0)
                                    .color(pal.text_main),
                            )
                            .fill(pal.accent_soft)
                            .stroke(Stroke::new(1.0_f32, pal.border_accent))
                            .corner_radius(CornerRadius::same(7)),
                        )
                        .clicked()
                    {
                        self.reset_top_left(ctx);
                    }

                    if changed {
                        self.cfg.save();
                    }
                });
                if let Some(t) = new_theme {
                    self.set_theme(t, ctx);
                }

                ui.add_space(8.0);

                let (
                    au_checking,
                    au_downloading,
                    au_status,
                    au_available,
                    au_up_to_date,
                    au_error,
                ) = {
                    let st = self.app_update_state.lock().unwrap();
                    (
                        st.checking,
                        st.downloading,
                        st.status_text.clone(),
                        st.available.clone(),
                        st.up_to_date,
                        st.error.clone(),
                    )
                };
                let mut auto_chk_changed = false;
                let releases_url = format!(
                    "https://github.com/{}/releases",
                    app_update::GITHUB_REPO
                );
                settings_card(ui, pal, op, "Обновление программы", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Текущая версия: v{}", CURRENT_VERSION))
                                .size(11.5)
                                .color(pal.text_main),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("GitHub ↗").size(10.5).color(pal.text_muted),
                                    )
                                    .fill(Color32::TRANSPARENT),
                                )
                                .on_hover_text(&releases_url)
                                .clicked()
                            {
                                win32::platform::open_url(&releases_url);
                            }
                        });
                    });
                    ui.add_space(3.0);
                    if ui
                        .checkbox(
                            &mut self.cfg.auto_check_updates,
                            RichText::new("Проверять обновления при запуске")
                                .size(11.5)
                                .color(pal.text_muted),
                        )
                        .changed()
                    {
                        auto_chk_changed = true;
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let chk_lbl = if au_checking {
                            "Проверяю…"
                        } else {
                            "Проверить обновления"
                        };
                        let chk_btn = egui::Button::new(
                            RichText::new(chk_lbl)
                                .size(11.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(if au_checking || au_downloading {
                            pal.accent_soft
                        } else {
                            pal.accent_active
                        })
                        .stroke(Stroke::new(1.0_f32, pal.border_accent))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(0.0, 26.0));
                        if ui
                            .add_enabled(!au_checking && !au_downloading, chk_btn)
                            .clicked()
                        {
                            app_update::spawn_check(
                                Arc::clone(&self.app_update_state),
                                ctx.clone(),
                                false,
                            );
                        }
                    });
                    if !au_status.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(au_status).size(11.0).color(pal.accent));
                        ctx.request_repaint_after(Duration::from_millis(120));
                    } else if let Some(info) = au_available {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("Доступно обновление: v{}", info.version))
                                .size(11.5)
                                .strong()
                                .color(OK_GREEN),
                        );
                        if !info.notes.is_empty() {
                            ui.add_space(2.0);
                            ui.label(RichText::new(&info.notes).size(10.5).color(pal.text_muted));
                        }
                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            let dl_btn = egui::Button::new(
                                RichText::new(if au_downloading {
                                    "Скачиваю…"
                                } else {
                                    "Скачать и установить"
                                })
                                .size(11.5)
                                .strong()
                                .color(Color32::WHITE),
                            )
                            .fill(pal.accent_active)
                            .stroke(Stroke::new(1.0_f32, pal.border_accent))
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(0.0, 26.0));
                            if ui.add_enabled(!au_downloading, dl_btn).clicked() {
                                app_update::spawn_download_and_install(
                                    Arc::clone(&self.app_update_state),
                                    info.clone(),
                                    ctx.clone(),
                                );
                            }
                            if small_pill_btn(ui, pal, "Релиз ↗", &info.html_url, false) {
                                win32::platform::open_url(&info.html_url);
                            }
                        });
                    } else if au_up_to_date {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Установлена последняя версия ✓")
                                .size(11.0)
                                .color(OK_GREEN),
                        );
                    } else if let Some(err) = au_error {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Ошибка: {}", err))
                                .size(11.0)
                                .color(ERR_RED),
                        );
                    }
                });
                if auto_chk_changed {
                    self.cfg.save();
                }

                ui.add_space(8.0);

                // Database & auto-updater card
                let (upd_running, upd_progress, upd_result) = {
                    let st = self.update_state.lock().unwrap();
                    (st.running, st.progress.clone(), st.last_result.clone())
                };
                let laws_len = self.laws_db.laws.len();
                let laws_arts = self.laws_db.total_articles();
                let rules_len = self.rules_db.laws.len();
                let rules_pts = self.rules_db.total_articles();
                let laws_date = self.laws_db.fetched_at.clone();
                let active_source = self.active_db().source.clone();

                settings_card(ui, pal, op, "База данных RMRP", |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Госник: {} законов • {} статей\nАдмин: {} разделов правил • {} пунктов\nОбновлено: {}",
                            laws_len, laws_arts, rules_len, rules_pts, laws_date
                        ))
                        .size(11.5)
                        .color(pal.text_muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let btn_lbl = if upd_running {
                            "Обновляю…"
                        } else {
                            "Обновить с форума"
                        };
                        let upd_btn = egui::Button::new(
                            RichText::new(btn_lbl)
                                .size(11.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(if upd_running {
                            pal.accent_soft
                        } else {
                            pal.accent_active
                        })
                        .stroke(Stroke::new(1.0_f32, pal.border_accent))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(0.0, 26.0));
                        if ui.add_enabled(!upd_running, upd_btn).clicked() {
                            updater::spawn_update(Arc::clone(&self.update_state), ctx.clone());
                        }
                        if small_pill_btn(ui, pal, "Форум ↗", &active_source, false) {
                            win32::platform::open_url(&active_source);
                        }
                    });
                    if upd_running && !upd_progress.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(upd_progress).size(11.0).color(pal.accent));
                        ctx.request_repaint_after(Duration::from_millis(120));
                    } else if let Some(res) = upd_result {
                        ui.add_space(4.0);
                        match res {
                            Ok(msg) => {
                                ui.label(RichText::new(msg).size(11.0).color(OK_GREEN));
                            }
                            Err(err) => {
                                ui.label(
                                    RichText::new(format!("Ошибка: {}", err))
                                        .size(11.0)
                                        .color(ERR_RED),
                                );
                            }
                        }
                    }
                    ui.add_space(5.0);
                    ui.label(
                        RichText::new("Обновлённые базы сохраняются в %APPDATA%\\RMRP-Laws\\ и применяются сразу без перезапуска.")
                            .size(10.0)
                            .color(pal.text_muted),
                    );
                });
            });
    }

    fn render_keybind_row(
        &mut self,
        ui: &mut egui::Ui,
        pal: Palette,
        label: &str,
        target: BindingTarget,
        current_text: &str,
    ) {
        let capturing_this = self.binding_target == Some(target);
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.0).color(pal.text_main));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let btn_text = if capturing_this {
                    "Нажмите…".to_string()
                } else {
                    current_text.to_string()
                };
                let btn = egui::Button::new(
                    RichText::new(btn_text)
                        .size(12.0)
                        .strong()
                        .color(if capturing_this {
                            GHOST_TEXT
                        } else {
                            pal.text_main
                        }),
                )
                .fill(if capturing_this {
                    GHOST_BG
                } else {
                    pal.accent_active
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if capturing_this {
                        GHOST_TEXT
                    } else {
                        pal.border_accent
                    },
                ))
                .corner_radius(CornerRadius::same(7))
                .min_size(Vec2::new(88.0, 26.0));
                if ui.add(btn).clicked() {
                    if capturing_this {
                        self.binding_target = None;
                    } else {
                        self.binding_target = Some(target);
                        self.capture_wait_release = true;
                        self.capture_started_at = Some(Instant::now());
                    }
                    self.sync_hotkey_thread();
                }
            });
        });
    }
}

fn ctx_copy_placeholder(ui: &egui::Ui) -> egui::Context {
    ui.ctx().clone()
}

// ---------- UI Helper Components ----------
fn header_icon_btn(ui: &mut egui::Ui, pal: Palette, glyph: &str, tip: &str, danger: bool) -> bool {
    let btn = egui::Button::new(RichText::new(glyph).size(14.5).color(pal.text_main))
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(26.0, 24.0));
    let resp = ui.add(btn).on_hover_text(tip);
    if resp.hovered() && danger {
        ui.painter()
            .rect_filled(resp.rect, CornerRadius::same(6), DANGER_HOVER);
        ui.painter().text(
            resp.rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(14.5),
            Color32::WHITE,
        );
    }
    resp.clicked()
}

fn header_ghost_pill(ui: &mut egui::Ui, pal: Palette, active: bool, tip: &str) -> bool {
    let label = if active { "Сквозь: ВКЛ" } else { "Сквозь" };
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.0)
            .strong()
            .color(if active { GHOST_TEXT } else { pal.text_main }),
    )
    .fill(if active { GHOST_BG } else { pal.accent_soft })
    .stroke(Stroke::new(
        1.0_f32,
        if active { GHOST_TEXT } else { pal.border_subtle },
    ))
    .corner_radius(CornerRadius::same(7))
    .min_size(Vec2::new(54.0, 22.0));
    ui.add(btn).on_hover_text(tip).clicked()
}

fn header_toggle_btn(ui: &mut egui::Ui, pal: Palette, glyph: &str, tip: &str, active: bool) -> bool {
    let btn = egui::Button::new(
        RichText::new(glyph)
            .size(13.0)
            .color(if active { Color32::WHITE } else { pal.text_main }),
    )
    .fill(if active {
        pal.accent_active
    } else {
        Color32::TRANSPARENT
    })
    .stroke(if active {
        Stroke::new(1.0_f32, pal.border_accent)
    } else {
        Stroke::NONE
    })
    .corner_radius(CornerRadius::same(6))
    .min_size(Vec2::new(26.0, 24.0));
    ui.add(btn).on_hover_text(tip).clicked()
}

fn tab_pill(ui: &mut egui::Ui, pal: Palette, label: &str, active: bool) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.0)
            .strong()
            .color(if active { Color32::WHITE } else { pal.text_muted }),
    )
    .fill(if active {
        pal.accent_active
    } else {
        pal.accent_soft
    })
    .stroke(Stroke::new(
        1.0_f32,
        if active {
            pal.border_accent
        } else {
            pal.border_subtle
        },
    ))
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 23.0));
    ui.add(btn).clicked()
}

fn small_pill_btn(ui: &mut egui::Ui, pal: Palette, label: &str, tip: &str, active: bool) -> bool {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.0)
            .color(if active { Color32::WHITE } else { pal.text_main }),
    )
    .fill(if active {
        pal.accent_active
    } else {
        pal.accent_soft
    })
    .stroke(Stroke::new(
        1.0_f32,
        if active {
            pal.border_accent
        } else {
            pal.border_subtle
        },
    ))
    .corner_radius(CornerRadius::same(7))
    .min_size(Vec2::new(0.0, 26.0));
    let r = ui.add(btn);
    let r = if !tip.is_empty() {
        r.on_hover_text(tip)
    } else {
        r
    };
    r.clicked()
}

#[allow(clippy::too_many_arguments)]
fn article_card(
    ui: &mut egui::Ui,
    pal: Palette,
    law_badge: Option<&str>,
    item: &LawItem,
    preview: &str,
    starred: bool,
    calc_state: Option<bool>,
    op: f32,
    fs: f32,
    id_salt: (&str, usize, usize),
) -> CardAction {
    let mut action = CardAction::None;
    let mut star_rect = Rect::NOTHING;
    let mut copy_rect = Rect::NOTHING;
    let mut calc_rect = Rect::NOTHING;

    let frame_resp = Frame::new()
        .fill(pal.card(op))
        .corner_radius(CornerRadius::same(9))
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Top row: badge + title + right quick buttons (+, Коп, ★)
            ui.horizontal(|ui| {
                let right_reserve = if calc_state.is_some() { 82.0 } else { 56.0 };
                let left_w = (ui.available_width() - right_reserve).max(80.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 0.0),
                    Layout::left_to_right(Align::Center).with_main_wrap(true),
                    |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 2.0);
                        if let Some(badge) = law_badge {
                            Frame::new()
                                .fill(pal.accent_active)
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(badge)
                                            .size(9.8)
                                            .strong()
                                            .color(Color32::WHITE),
                                    );
                                });
                        }
                        ui.label(
                            RichText::new(&item.header)
                                .size(fs)
                                .strong()
                                .color(pal.text_main),
                        );
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // Star button
                    let s_btn = egui::Button::new(
                        RichText::new(if starred { "★" } else { "☆" })
                            .size(12.5)
                            .color(if starred { STAR_ACTIVE } else { pal.text_muted }),
                    )
                    .fill(Color32::TRANSPARENT)
                    .corner_radius(CornerRadius::same(5))
                    .min_size(Vec2::new(22.0, 20.0));
                    let s_resp = ui.add(s_btn).on_hover_text(if starred {
                        "Убрать из избранного"
                    } else {
                        "В избранное"
                    });
                    star_rect = s_resp.rect;
                    if s_resp.clicked() {
                        action = CardAction::ToggleStar;
                    }

                    // Quick copy template button
                    let c_btn = egui::Button::new(
                        RichText::new("Коп").size(9.8).color(pal.text_muted),
                    )
                    .fill(pal.accent_soft)
                    .corner_radius(CornerRadius::same(5))
                    .min_size(Vec2::new(28.0, 19.0));
                    let c_resp = ui.add(c_btn).on_hover_text("Скопировать шаблон");
                    copy_rect = c_resp.rect;
                    if c_resp.clicked() {
                        action = CardAction::CopyTemplate;
                    }

                    // Quick add/remove in sentence calculator (UK / KoAP)
                    if let Some(added) = calc_state {
                        let p_btn = egui::Button::new(
                            RichText::new(if added { "✓" } else { "+" })
                                .size(11.5)
                                .strong()
                                .color(if added { Color32::WHITE } else { pal.accent }),
                        )
                        .fill(if added {
                            pal.accent_active
                        } else {
                            pal.accent_soft
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if added {
                                pal.border_accent
                            } else {
                                pal.border_subtle
                            },
                        ))
                        .corner_radius(CornerRadius::same(5))
                        .min_size(Vec2::new(22.0, 19.0));
                        let p_resp = ui.add(p_btn).on_hover_text(if added {
                            "Убрать из калькулятора срока"
                        } else {
                            "Добавить в калькулятор срока"
                        });
                        calc_rect = p_resp.rect;
                        if p_resp.clicked() {
                            action = CardAction::ToggleCalc;
                        }
                    }
                });
            });

            if !preview.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(preview)
                        .size((fs - 1.2).max(10.5))
                        .color(pal.text_muted),
                );
            }
        });

    let card_resp = ui.interact(frame_resp.response.rect, ui.id().with(id_salt), Sense::click());
    if card_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            frame_resp.response.rect,
            CornerRadius::same(9),
            Stroke::new(1.2_f32, pal.border_accent),
            egui::StrokeKind::Inside,
        );
    }

    if matches!(action, CardAction::None) && card_resp.clicked() {
        let on_btn = card_resp
            .interact_pointer_pos()
            .map(|p| star_rect.contains(p) || copy_rect.contains(p) || calc_rect.contains(p))
            .unwrap_or(false);
        if !on_btn {
            action = CardAction::Open;
        }
    }
    action
}

fn settings_card(
    ui: &mut egui::Ui,
    pal: Palette,
    op: f32,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    Frame::new()
        .fill(pal.card(op))
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .inner_margin(Margin::same(11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(12.0).strong().color(pal.accent));
            ui.add_space(6.0);
            add_contents(ui);
        });
}

fn extract_hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    if let Ok(wh) = cc.window_handle() {
        if let RawWindowHandle::Win32(h) = wh.as_raw() {
            return Some(h.hwnd.get());
        }
    }
    None
}

fn install_russian_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        ("segoe_ui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("arial", r"C:\Windows\Fonts\arial.ttf"),
        ("tahoma", r"C:\Windows\Fonts\tahoma.ttf"),
    ];
    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, name.to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push(name.to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn apply_visuals(ctx: &egui::Context, pal: Palette) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::TRANSPARENT;
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = pal.input();
    visuals.override_text_color = None;
    visuals.widgets.inactive.bg_fill = pal.card(0.95);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border_subtle);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_main);
    visuals.widgets.hovered.bg_fill = pal.accent_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.border_accent);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    visuals.widgets.active.bg_fill = pal.accent_active;
    visuals.widgets.active.corner_radius = CornerRadius::same(7);
    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals(visuals);
}

fn main() -> eframe::Result<()> {
    let cfg = AppConfig::load();
    let laws_db = LawsDatabase::load();
    let rules_db = LawsDatabase::load_rules();

    let viewport = ViewportBuilder::default()
        .with_title("RMRP Законы")
        .with_position([cfg.pos_x, cfg.pos_y])
        .with_inner_size([cfg.width, cfg.height])
        .with_min_inner_size([290.0, 260.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_resizable(true);

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "RMRP Законы",
        options,
        Box::new(move |cc| Ok(Box::new(RmrpOverlayApp::new(cc, cfg, laws_db, rules_db)))),
    )
}
