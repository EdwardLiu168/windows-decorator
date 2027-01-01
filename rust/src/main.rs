#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Windows Decorator — Rust 地基骨架版。
//! 逐条对照 C# 版 91 条迭代：覆盖情况见 rust/MIGRATION.md，没覆盖的明说不假装。
mod assets;
mod calendar;
mod media;
mod notify;
mod settings;
mod system;
mod weather;

use eframe::egui;
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke};
use settings::Settings;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const WIN_W: f32 = 660.0;
const WIN_H: f32 = 580.0;
const EXPANDED_W: f32 = 480.0; // C# ExpandedWidth
const DETAIL_H: f32 = 432.0;   // C# DetailHeight
const CAPSULE_H: f32 = 48.0;   // 第 88 条后胶囊高 48

#[derive(PartialEq, Clone, Copy)]
enum Page { Main, Weather, Resource, Settings, Calendar }

struct App {
    s: Settings,
    expanded: bool,
    page: Page,
    // 弹簧（第 42/46/64 条）：刚度 215，阻尼 29-15*弹性，子步积分
    spring_p: f32,
    spring_v: f32,
    last_frame: Instant,
    weather: Option<weather::Weather>,
    weather_rx: Option<Receiver<Option<weather::Weather>>>,
    weather_fetched: Option<Instant>,
    media: media::MediaInfo,
    last_player: Option<media::MediaInfo>,
    media_rx: Receiver<media::MediaInfo>,
    warning_dismissed_session: bool,
    power_ac: Option<bool>,
    power_notice: Option<(String, Instant)>,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
    centered: bool,
    sort_by_cpu: bool,
    sort_open: bool,
    city_input: String,
    hex_input: String,
    textures: std::collections::HashMap<String, egui::TextureHandle>,
    cover_hash: u64,
    album_bg: Option<Color32>,
    album_accent: Option<Color32>,
    bg_current: Color32,
    weather_retry_at: Option<Instant>,
    cpu_prev: Option<(u64, u64)>,
    cpu_pct: f32,
    mem_pct: f32,
    mem_text: String,
    // 审计修复批新增状态
    hidden: bool,
    summon_since: Option<Instant>,
    summoned: bool,
    hotkey_rx: Receiver<()>,
    hotkey_tid: Option<u32>,
    hotkey_error: String,
    recording_hotkey: bool,
    tray_rx: Receiver<&'static str>,
    proc_rows: Vec<system::ProcRow>,
    proc_prev: std::collections::HashMap<String, (u64, Instant)>,
    proc_at: Option<Instant>,
    city_results: Vec<String>,
    city_rx: Option<Receiver<Vec<String>>>,
    city_searched: String,
    album_raw: Option<(f32, f32, f32)>,
    selected_music: std::sync::Arc<std::sync::Mutex<String>>,
    vol_at: Option<Instant>,
    vol_rx: Receiver<f32>,
    bright_rx: Receiver<Option<f32>>,
    bright_set_tx: std::sync::mpsc::Sender<f32>,
    brightness_known: bool,
    brightness_set_at: Option<Instant>,
    sort_anim_at: Option<Instant>,
    sort_p: f32,
    sort_v: f32,
    sort_last: Option<Instant>,
    sort_btn_rect: Option<Rect>,
    sort_pop_rect: Option<Rect>,
    cap_w_disp: Option<f32>,
    exp_h_disp: Option<f32>, exp_h_v: f32, player_p: f32, player_v: f32,
    compact_p: f32, compact_v: f32,
    cap_w_v: f32,
    pos_base: f64,
    pos_at: Option<Instant>,
    drag_moved: f32,
    prev_left: bool,
    passthrough: bool,
    hist_cpu: Vec<f32>,
    hist_gpu: Vec<f32>,
    gpu_pct: Option<f32>,
    hist_mem: Vec<f32>,
    hist_at: Option<Instant>,
    storage_pct: f32,
    storage_text: String,
    expand_started: Option<Instant>,
    pending_album_recalc: bool,
    title_key: String,
    title_since: f64,
    cpu_at: Option<Instant>,
    capsule_press: Option<(Pos2, Instant, bool)>,
    notice_p: f32, notice_v: f32, notice_key: String,
    notice_click_at: Option<Instant>, suppress_notices: bool, dismissed_kinds: Vec<notify::Kind>, dismiss_ghost: Option<(notify::Kind, Instant, Rect)>,
    vis_p: f32, vis_v: f32,
    // 果冻动画：动画期间冻结起止尺寸（C# AnimateTo 捕获 from/to 同理），
    // 歌词/页面中途变宽不许把正在跑的弹簧几何拽跳
    anim_capsule_w: Option<f32>,
    anim_exp_h: Option<f32>,
    power_cache: Option<(bool, u8, Instant)>,
    page_anim_at: Option<Instant>,
    page_dir: f32,
    mode_cache: Option<(system::DisplayMode, Instant)>,
    notices: Vec<notify::Notice>, last_notices: Vec<notify::Notice>,
    notice_icon_rects: Vec<Rect>,
    // 图标跳动根治：每应用图标位置/尺寸/透明度独立弹簧平滑，目标跳变不许硬跳
    notice_anim: std::collections::HashMap<&'static str,[f32;4]>, notice_anim_at: Option<Instant>,
    notice_empty_since: Option<Instant>, mem_log_at: Option<Instant>,
    dnd_p: f32, dnd_v: f32, dnd_last: Option<Instant>,
    batt_p: f32, batt_v: f32, batt_last: Option<Instant>, batt_init: bool,
    ime_native: Option<bool>, ime_show_until: Option<Instant>, ime_p: f32, ime_v: f32, ime_poll_at: Option<Instant>,
    notice_rx: Receiver<Vec<notify::Notice>>,
    cal_year: i32, cal_month: u32, cal_sel: (i32, u32, u32),
    cal_anim_at: Option<Instant>, cal_dir: f32,
    todo_input: String, todo_time_input: String, todo_check_at: Option<Instant>,
}

fn hex_color(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    if h.len() == 6 {
        if let Ok(v) = u32::from_str_radix(h, 16) {
            return Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
        }
    }
    Color32::from_rgb(0x1A, 0x1A, 0x20)
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// 强调色（第 41/54/57 条）：跟随开=专辑强调色，关=手动色；HSL 保底饱和>=0.55、亮度夹 0.38..0.58
fn accent_color(s: &Settings) -> Color32 { accent_with(s, None) }
fn accent_with(s: &Settings, album: Option<Color32>) -> Color32 {
    let base = if s.accent_follow {
        album.unwrap_or(Color32::from_rgb(0x4A, 0xDE, 0x80))
    } else { hex_color(&s.manual_accent) };
    hsl_clamp(base)
}
fn hsl_clamp(c: Color32) -> Color32 {
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let max = r.max(g).max(b); let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 0.01 { return Color32::from_rgb(0x4A, 0xDE, 0x80); }
    let sat = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let hue = if max == r { ((g - b) / d) % 6.0 } else if max == g { (b - r) / d + 2.0 }
              else { (r - g) / d + 4.0 } * 60.0;
    let hue = if hue < 0.0 { hue + 360.0 } else { hue };
    let sat = sat.max(0.55);
    let l = l.clamp(0.38, 0.58);
    let ch = (1.0 - (2.0 * l - 1.0).abs()) * sat;
    let x = ch * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = l - ch / 2.0;
    let (r, g, b) = match hue {
        h if h < 60.0 => (ch, x, 0.0), h if h < 120.0 => (x, ch, 0.0),
        h if h < 180.0 => (0.0, ch, x), h if h < 240.0 => (0.0, x, ch),
        h if h < 300.0 => (x, 0.0, ch), _ => (ch, 0.0, x),
    };
    Color32::from_rgb(((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let s = Settings::load();
        let selected_music = std::sync::Arc::new(std::sync::Mutex::new(
            if s.music_selector_lock { s.selected_music_app.clone() } else { String::new() }));
        let selected_thread = selected_music.clone();
        // 媒体线程：SMTC 轮询 + 切歌取歌词（切歌瞬间清空，绝不串歌 第 75 条）
        let (tx, media_rx) = channel();
        std::thread::spawn(move || {
            let mut last_key = String::new();       // 时钟/封面 key（带专辑）
            let mut lyric_key = String::new();      // 歌词 key（C# 只有 title|artist）
            // 歌词三态：None=加载中，Some(empty)=确认无歌词，Some(lines)=有歌词。
            // 旧版一为空就判纯音乐，加载中/失败全误报且永不重试。
            let mut lines: std::sync::Arc<std::sync::Mutex<Option<Vec<media::LyricLine>>>> =
                std::sync::Arc::new(std::sync::Mutex::new(Some(Vec::new())));
            let mut lyric_done_at: Option<Instant> = None;
            let mut last_info: Option<media::MediaInfo> = None;
            let mut clock_pos = 0.0f64;
            let mut clock_at = Instant::now();
            let mut last_reported = -1.0f64;
            // 封面缓存（C# MediaService 73 条）：切歌瞬间缩略图常还是上一首，
            // 字节相同先占位清空，15s 窗口重读，6s 后仍相同才接受（同专辑连播）
            let mut cover_key = String::new();
            let mut cover_changed_at = Instant::now();
            let mut cover_bytes: Vec<u8> = Vec::new();
            let mut stale_cover: Option<Vec<u8>> = None;
            let mut sent_cover: Vec<u8> = Vec::new();
            loop {
                let mut info = media::poll_selected(&selected_thread.lock().unwrap().clone());
                if info.sessions.is_empty() {
                    // 音乐软件被清掉：立即清播放器（旧版拿 last_info 复活，
                    // 播放器永远不消失，Edward 实测）
                    last_info = None;
                    last_key.clear(); lyric_key.clear();
                    cover_key.clear(); cover_bytes.clear(); sent_cover.clear();
                    stale_cover = None;
                    info = media::MediaInfo::default();
                } else if !info.has_session || info.title.is_empty() {
                    if let Some(prev) = &last_info {
                        info = prev.clone();
                        info.playing = false;
                    }
                }
                let key = format!("{}|{}|{}", info.title, info.artist, info.album);
                if key != last_key {
                    last_key = key.clone();
                    clock_pos = info.position_secs;
                    last_reported = info.position_secs;
                    clock_at = Instant::now();
                }
                // 封面 stale 判定
                if key != cover_key {
                    cover_key = key.clone();
                    cover_changed_at = Instant::now();
                    let first = std::mem::take(&mut info.cover);
                    stale_cover = Some(std::mem::replace(&mut cover_bytes, Vec::new()));
                    cover_bytes = if !first.is_empty()
                        && stale_cover.as_deref() == Some(&first[..]) {
                        Vec::new()
                    } else { first };
                } else if cover_changed_at.elapsed() < Duration::from_secs(15) {
                    let fresh = std::mem::take(&mut info.cover);
                    if !fresh.is_empty() && stale_cover.as_deref() != Some(&fresh[..]) {
                        cover_bytes = fresh;
                        stale_cover = None;
                    } else if cover_bytes.is_empty()
                        && cover_changed_at.elapsed() > Duration::from_secs(6) {
                        cover_bytes = if fresh.is_empty() {
                            stale_cover.take().unwrap_or_default()
                        } else { fresh };
                        stale_cover = None;
                    }
                }
                // 封面只在变化时发送（旧版每 400ms 全量克隆+通道传递，堆 churn）
                if cover_bytes != sent_cover {
                    sent_cover = cover_bytes.clone();
                    info.cover = cover_bytes.clone();
                    info.cover_changed = true;
                } else {
                    info.cover = Vec::new();
                    info.cover_changed = false;
                }
                // 歌词：切歌清空不串歌（75），失败 20s 后重试（C# 同）
                let lkey = format!("{}|{}", info.title, info.artist);
                let need_fetch = if lkey != lyric_key {
                    lyric_key = lkey;
                    lyric_done_at = None;
                    !info.title.is_empty()
                } else {
                    let empty_done = matches!(&*lines.lock().unwrap(), Some(l) if l.is_empty());
                    empty_done && !info.title.is_empty()
                        && lyric_done_at.map(|t| t.elapsed() > Duration::from_secs(20)).unwrap_or(false)
                };
                if need_fetch {
                    lines = std::sync::Arc::new(std::sync::Mutex::new(None));
                    let (t, a, slot) = (info.title.clone(), info.artist.clone(), lines.clone());
                    std::thread::spawn(move || {
                        let fetched = media::fetch_lyrics(&t, &a);
                        *slot.lock().unwrap() = Some(fetched);
                    });
                    lyric_done_at = Some(Instant::now());
                }
                // 歌词时钟校正：旧版仅 >2s 跳变才重置，初始偏差/暂停恢复后
                // 外推时钟与真实进度长期错位（歌词对不上）。每轮与 SMTC
                // 报告值（已按 LastUpdatedTime 修正）比对：大偏差直接吸附，
                // 小偏差半量修正防抖。
                if info.playing {
                    let predicted = clock_pos + clock_at.elapsed().as_secs_f64();
                    let err = info.position_secs - predicted;
                    if err.abs() > 0.6 {
                        clock_pos = info.position_secs;
                        clock_at = Instant::now();
                    } else if err.abs() > 0.05 {
                        clock_pos += err * 0.5;
                    }
                }
                last_reported = info.position_secs;
                let _ = last_reported;
                if info.playing {
                    info.position_secs = clock_pos + clock_at.elapsed().as_secs_f64();
                } else {
                    clock_pos = info.position_secs;
                    clock_at = Instant::now();
                }
                {
                    let cur = lines.lock().unwrap();
                    match &*cur {
                        None => { info.lyric.clear(); info.lyric_no_lyrics = false; }
                        Some(l) if l.is_empty() => {
                            info.lyric.clear();
                            info.lyric_no_lyrics = info.has_session && !info.title.is_empty();
                        }
                        Some(l) => {
                            let (text, start, next) =
                                media::current_line_timed(l, info.position_secs);
                            info.lyric = text;
                            info.lyric_start = start;
                            info.lyric_next = next;
                            info.lyric_no_lyrics = false;
                        }
                    }
                }
                if info.has_session && !info.title.is_empty() { last_info = Some(info.clone()); }
                if tx.send(info).is_err() { break; }
                std::thread::sleep(Duration::from_millis(400));
            }
        });
        // 全局热键真注册（第 34/55 条），冲突明确报错不静默
        let (hotkey_tx, hotkey_rx) = channel::<()>();
        let (hotkey_tid, hotkey_error) =
            match system::hotkey_start(s.hotkey_mods, s.hotkey_vk, hotkey_tx.clone()) {
                Ok(tid) => (Some(tid), String::new()),
                Err(e) => (None, format!("快捷键 {} 注册失败（可能冲突）：{e}", s.hotkey_text)),
            };
        // 亮度后台线程：WMI 读 1.5s 一次、写走通道（第 17/18 条，不阻塞 UI）
        let (bright_tx, bright_rx) = channel::<Option<f32>>();
        let (bright_set_tx, bright_set_rx) = channel::<f32>();
        std::thread::spawn(move || {
            // 写请求 200ms 内响应（旧版睡 1.5s，拖完半天才生效像没修好）；
            // 读回 1.5s 一次同步键盘改动
            let mut last_get = Instant::now() - Duration::from_secs(2);
            loop {
                match bright_set_rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(mut v) => {
                        // 拖动节流合并：35ms 窗口内只保留最新值，一次写入跟手不排队
                        let deadline = Instant::now() + Duration::from_millis(35);
                        loop {
                            let remain = deadline.saturating_duration_since(Instant::now());
                            if remain.is_zero() { break; }
                            match bright_set_rx.recv_timeout(remain) {
                                Ok(nv) => v = nv,
                                Err(_) => break,
                            }
                        }
                        system::brightness_set(v);
                        last_get = Instant::now() - Duration::from_secs(2);
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => {}
                }
                if last_get.elapsed() > Duration::from_millis(1500) {
                    last_get = Instant::now();
                    let _ = bright_tx.send(system::brightness_get());
                }
            }
        });
        // 托盘（第 33 条）：原生 Win32 实现，动作经通道到 UI 线程
        let (tray_tx, tray_rx) = channel::<&'static str>();
        system::tray_start(tray_tx);
        let (vol_tx, vol_rx) = channel::<f32>();
        system::volume_watch_start(vol_tx);
        Self {
            vol_rx,
            hex_input: s.island_color.clone(),
            expanded: !s.first_run_done, // 首次引导启动自动展开（第 37 条）
            s,
            page: Page::Main,
            spring_p: 0.0,
            spring_v: 0.0,
            last_frame: Instant::now(),
            weather: None,
            weather_rx: None,
            weather_fetched: None,
            media: Default::default(), last_player: None,
            media_rx,
            warning_dismissed_session: false,
            power_ac: None,
            power_notice: None,
            hover_since: None,
            leave_since: None,
            centered: false,
            sort_by_cpu: false,
            sort_open: false,
            city_input: String::new(),
            textures: Default::default(),
            cover_hash: 0,
            album_bg: None,
            album_accent: None,
            bg_current: Color32::from_rgb(0x1A, 0x1A, 0x20),
            weather_retry_at: None,
            cpu_prev: None,
            cpu_pct: 0.0,
            mem_pct: 0.0,
            mem_text: String::new(),
            hidden: false,
            summon_since: None,
            summoned: false,
            hotkey_rx: hotkey_rx,
            hotkey_tid,
            hotkey_error,
            recording_hotkey: false,
            #[cfg(windows)]
            tray_rx,
            proc_rows: Vec::new(),
            proc_prev: Default::default(),
            proc_at: None,
            city_results: Vec::new(),
            city_rx: None,
            city_searched: String::new(),
            album_raw: None,
            selected_music,
            vol_at: None,
            bright_rx,
            bright_set_tx,
            brightness_known: false,
            brightness_set_at: None,
            sort_anim_at: None,
            sort_p: 0.0,
            sort_v: 0.0,
            sort_last: None,
            sort_btn_rect: None,
            sort_pop_rect: None,
            cap_w_disp: None, exp_h_disp: None, exp_h_v: 0.0, player_p: 0.0, player_v: 0.0, compact_p: 0.0, compact_v: 0.0,
            cap_w_v: 0.0,
            pos_base: 0.0,
            pos_at: None,
            drag_moved: 0.0,
            prev_left: false,
            passthrough: false,
            hist_cpu: Vec::new(),
            hist_gpu: Vec::new(),
            gpu_pct: None,
            hist_mem: Vec::new(),
            hist_at: None,
            storage_pct: 0.0,
            storage_text: String::new(),
            expand_started: None,
            pending_album_recalc: false,
            title_key: String::new(),
            title_since: 0.0,
            cpu_at: None,
            capsule_press: None, notice_p: 0.0, notice_v: 0.0, notice_key: String::new(),
            notice_click_at: None, suppress_notices: false, dismissed_kinds: Vec::new(), dismiss_ghost: None, vis_p: 1.0, vis_v: 0.0,
            anim_capsule_w: None,
            anim_exp_h: None,
            power_cache: None,
            page_anim_at: None,
            page_dir: 1.0,
            mode_cache: None,
            notices: Vec::new(), last_notices: Vec::new(), notice_icon_rects: Vec::new(), notice_anim: Default::default(), notice_anim_at: None, notice_empty_since: None, mem_log_at: None, dnd_p: 0.0, dnd_v: 0.0, dnd_last: None, batt_p: 0.0, batt_v: 0.0, batt_last: None, batt_init: false, ime_native: None, ime_show_until: None, ime_p: 0.0, ime_v: 0.0, ime_poll_at: None,
            notice_rx: { let (tx,rx)=channel(); notify::start(tx); rx },
            cal_year: calendar::now_local().year, cal_month: calendar::now_local().month,
            cal_sel: { let d = calendar::now_local(); (d.year, d.month, d.day) },
            cal_anim_at: None, cal_dir: 1.0,
            todo_input: String::new(), todo_time_input: String::new(), todo_check_at: None,
        }
    }

    fn island_bg(&self) -> Color32 {
        with_alpha(self.bg_current, self.s.island_opacity)
    }
    fn accent(&self) -> Color32 {
        accent_with(&self.s, if self.s.album_color { self.album_accent } else { None })
    }
    /// 专辑色强度即时生效（第 38 条）：强度越大背景越暗（C# factor/intensity）
    fn apply_album_raw(&mut self) {
        if let Some((r, g, b)) = self.album_raw {
            let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
            let base = if lum > 0.6 { 0.30 } else if lum > 0.4 { 0.38 } else { 0.45 };
            let k = base / self.s.album_color_intensity.max(0.1);
            self.album_bg = Some(Color32::from_rgb((r * k) as u8, (g * k) as u8, (b * k) as u8));
            // 歌词色对比度迭代 >=4.5（第 10 条）
            let mut f = 1.4f32;
            loop {
                let c = Color32::from_rgb(
                    (r * f + 60.0).min(255.0) as u8,
                    (g * f + 60.0).min(255.0) as u8,
                    (b * f + 60.0).min(255.0) as u8);
                self.album_accent = Some(c);
                let bg = self.album_bg.unwrap();
                let lum_c = (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0;
                let lum_b = (0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32) / 255.0;
                let ratio = (lum_c + 0.05) / (lum_b + 0.05);
                if ratio >= 3.2 || f > 3.0 { break; }
                f += 0.3;
            }
        }
    }
    fn texture(&mut self, ctx: &egui::Context, key: &str, b64: &str) -> Option<egui::TextureId> {
        if let Some(t) = self.textures.get(key) { return Some(t.id()); }
        let bytes = b64_decode(b64)?;
        // 内存优化：图标显示最大 64px，纹理封顶 128px（原图多大都不全量进显存/内存）
        let img = image::load_from_memory(&bytes).ok()?
            .thumbnail(96,96).to_rgba8();
        // 电量图标 100 张只留当前+充电，旧的释放（TextureHandle drop 即释放）
        if key.starts_with("battery-") && key!="battery-charging" {
            self.textures.retain(|k,_| !k.starts_with("battery-") || k=="battery-charging" || k==key);
        }
        let (w, h) = img.dimensions();
        let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
        let tex = ctx.load_texture(key.to_string(), color, egui::TextureOptions::LINEAR);
        let id = tex.id();
        self.textures.insert(key.to_string(), tex);
        Some(id)
    }
    fn draw_tex(&mut self, ui: &egui::Ui, rect: Rect, key: &str, b64: &str) {
        if let Some(id) = self.texture(ui.ctx(), key, b64) {
            ui.painter().image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    fn fetch_weather(&mut self) {
        let (tx, rx) = channel();
        let city = self.s.manual_city.clone();
        std::thread::spawn(move || { let _ = tx.send(weather::fetch(&city)); });
        self.weather_rx = Some(rx);
        self.weather_fetched = Some(Instant::now());
    }

    /// 25/39：看过即关闭——持久化按天，同一条不再上胶囊；
    /// 新预警（文案不同）仍会上。旧版 session 布尔会把新预警也吞掉，已弃用。
    fn dismiss_warning(&mut self) {
        if let Some(w) = self.warning_active() {
            let d = calendar::now_local();
            self.s.dismissed_warning = w;
            self.s.dismissed_warning_date = format!("{}-{}-{}", d.year, d.month, d.day);
            self.s.save();
            self.warning_dismissed_session = true;
        }
    }

    fn warning_active(&self) -> Option<String> {
        let w = self.weather.as_ref()?.warning.clone()?;
        // 第 39 条：同一条只上一次（按天持久化）
        let today = {
            let d = calendar::now_local();
            format!("{}-{}-{}", d.year, d.month, d.day)
        };
        let norm = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        if norm(&self.s.dismissed_warning) == norm(&w) && self.s.dismissed_warning_date == today {
            return None;
        }
        Some(w)
    }

    /// 电源状态 120ms 缓存：240Hz 下每帧多次 GetSystemPowerStatus 白吃帧预算；
    /// 插拔通知延迟 ≤120ms（C# 150ms 定时器同级）
    fn power_cached(&mut self) -> Option<(bool, u8)> {
        if let Some((ac, pct, at)) = self.power_cache {
            if at.elapsed() < Duration::from_millis(120) {
                return Some((ac, pct));
            }
        }
        let v = power_status()?;
        self.power_cache = Some((v.0, v.1, Instant::now()));
        Some(v)
    }

    fn set_expanded(&mut self, on: bool) {
        if on && !self.expanded { self.title_key.clear(); } // 展开从歌名头停起
        self.expanded = on;
        // 收起不立刻切回主页：详情页高度 432 若瞬间变主页 360，果冻起跳就跳一截；
        // 等弹簧落稳再复位（见 update 落稳处），与 C# 收起保留当前页一致
        if !on { self.sort_open = false; }
    }

    /// 页面切换动画反馈（进上级/设置/返回都不许僵硬硬切）：
    /// 记录方向，draw_expanded 做 280ms 淡入+横移，返回主页反向滑回
    fn goto_page(&mut self, page: Page) {
        if self.page == page { return; }
        self.page_dir = if page == Page::Main { -1.0 } else { 1.0 };
        self.page = page;
        self.page_anim_at = Some(Instant::now());
    }

    fn main_height(&self) -> f32 {
        let base = if self.media.has_session && !self.media.title.is_empty() { 360.0 } else { 286.0 };
        if self.media.sessions.len() > 1 { base + 30.0 } else { base }
    }
}

/// 内存映射系统字体文件：页面与系统共享（文件映射），不进私有内存。
/// 旧版 fs::read 把雅黑常规+粗体+Segoe 等 ~40MB 全量读进堆，是 180MB 的大头之一。
/// 映射故意泄漏（进程生命周期内常驻，与字体同寿命）。
#[cfg(windows)]
fn mmap_font(path: &str) -> Option<&'static [u8]> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFileSizeEx, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_EXISTING,
    };
    use windows::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY,
    };
    unsafe {
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let file = CreateFileW(PCWSTR(wide.as_ptr()), GENERIC_READ.0, FILE_SHARE_READ,
            None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        if file == INVALID_HANDLE_VALUE { return None; }
        let mut size: i64 = 0;
        if GetFileSizeEx(file, &mut size).is_err() || size <= 0 {
            let _ = CloseHandle(file); return None;
        }
        let mapping = CreateFileMappingW(file, None, PAGE_READONLY, 0, 0, PCWSTR::null());
        let _ = CloseHandle(file);
        let mapping = mapping.ok()?;
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(mapping);
        if view.Value.is_null() { return None; }
        Some(std::slice::from_raw_parts(view.Value as *const u8, size as usize))
    }
}
fn install_fonts(ctx: &egui::Context) {
    // egui 无 CJK 回退：读系统微软雅黑（不打包字体进 exe）
    let mut fonts = egui::FontDefinitions::default();
    #[cfg(windows)]
    {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        for (name, file) in [("yahei", "msyh.ttc"), ("yahei-bold", "msyhbd.ttc")] {
            if let Some(bytes) = mmap_font(&format!(r"{windir}\Fonts\{file}")) {
                fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
            }
        }
        // 数字字体对齐 C#（YaHei UI, Segoe UI + SemiBold + Tabular）：
        // Segoe UI Semibold 数字等宽又好看，别用 Consolas 等宽体（Edward 说太丑）
        // 日韩/emoji 回退（歌词问号根治）：雅黑无谚文/部分假名，瘦身去掉 egui
        // 默认字体后无回退全变 ?。系统字体内存映射共享页，不进私有内存。
        for (name, file) in [("segoe-sb", "seguisb.ttf"), ("segoe", "segoeui.ttf"),
                             ("mdl2", "segmdl2.ttf"), ("yugothic", "YuGothM.ttc"),
                             ("yugothic-bold", "YuGothB.ttc"), ("malgun", "malgun.ttf"),
                             ("malgun-bold", "malgunbd.ttf"), ("emoji", "seguiemj.ttf"),
                             ("simsun", "simsun.ttc")] {
            if let Some(bytes) = mmap_font(&format!(r"{windir}\Fonts\{file}")) {
                fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
            }
        }
        if fonts.font_data.contains_key("yahei") {
            // 内存优化：雅黑在场就丢掉 egui 自带默认字体（Ubuntu/emoji 等几 MB + 字形图集）
            let keep: Vec<String> = fonts.font_data.keys()
                .filter(|k| !matches!(k.as_str(),"yahei"|"yahei-bold"|"segoe"|"segoe-sb"|"mdl2"|"yugothic"|"yugothic-bold"|"malgun"|"malgun-bold"|"emoji"|"simsun"))
                .cloned().collect();
            for k in keep { fonts.font_data.remove(&k); }
            for fam in fonts.families.values_mut() {
                fam.retain(|n| fonts.font_data.contains_key(n));
            }
            let prop = fonts.families.entry(egui::FontFamily::Proportional).or_default();
            prop.insert(0, "yahei".into());
            for fb in ["yugothic", "malgun", "simsun", "segoe", "emoji"] {
                if fonts.font_data.contains_key(fb) && !prop.iter().any(|n| n == fb) {
                    prop.push(fb.into());
                }
            }
            // 等宽数字（第 12 条）：Segoe UI 数字 tabular，中文回退雅黑
            let mono = fonts.families.entry(egui::FontFamily::Monospace).or_default();
            mono.insert(0, "yahei".into());
            if fonts.font_data.contains_key("segoe") { mono.insert(0, "segoe".into()); }
        }
        // bold 家族必须永远存在，否则所有粗体字变问号
        let mut bold_fam: Vec<String> = Vec::new();
        if fonts.font_data.contains_key("yahei-bold") { bold_fam.push("yahei-bold".into()); }
        if fonts.font_data.contains_key("yahei") { bold_fam.push("yahei".into()); }
        for fb in ["yugothic-bold", "malgun-bold", "yugothic", "malgun", "emoji"] {
            if fonts.font_data.contains_key(fb) { bold_fam.push(fb.into()); }
        }
        if bold_fam.is_empty() {
            bold_fam = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        }
        fonts.families.insert(egui::FontFamily::Name("bold".into()), bold_fam);
        // digits 家族：Segoe UI Semibold（C# 时钟 15 SemiBold Tabular），回退雅黑粗体
        let mut digits_fam: Vec<String> = Vec::new();
        if fonts.font_data.contains_key("segoe-sb") { digits_fam.push("segoe-sb".into()); }
        if fonts.font_data.contains_key("segoe") { digits_fam.push("segoe".into()); }
        if fonts.font_data.contains_key("yahei-bold") { digits_fam.push("yahei-bold".into()); }
        if fonts.font_data.contains_key("yahei") { digits_fam.push("yahei".into()); }
        if digits_fam.is_empty() {
            digits_fam = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        }
        fonts.families.insert(egui::FontFamily::Name("digits".into()), digits_fam);
        // MDL2 图标字体（C# 齿轮 E713/返回 E72B 同款 Segoe MDL2 Assets）
        let mut mdl2_fam: Vec<String> = Vec::new();
        if fonts.font_data.contains_key("mdl2") { mdl2_fam.push("mdl2".into()); }
        if fonts.font_data.contains_key("yahei") { mdl2_fam.push("yahei".into()); }
        if mdl2_fam.is_empty() {
            mdl2_fam = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        }
        fonts.families.insert(egui::FontFamily::Name("mdl2".into()), mdl2_fam);
    }
    #[cfg(not(windows))]
    {
        let fam = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        fonts.families.insert(egui::FontFamily::Name("bold".into()), fam.clone());
        fonts.families.insert(egui::FontFamily::Name("digits".into()), fam.clone());
        fonts.families.insert(egui::FontFamily::Name("mdl2".into()), fam);
    }
    ctx.set_fonts(fonts);
}

fn q(size: f32) -> f32 { (size * 2.0).round() / 2.0 } // 字号量化 0.5，防字形图集按连续字号膨胀
fn bold(size: f32) -> FontId {
    FontId::new(q(size), egui::FontFamily::Name("bold".into()))
}
fn font(size: f32) -> FontId { FontId::proportional(q(size)) }
/// 数字字体（C# SemiBold Tabular）：时钟/百分比/资源数字统一走这里
fn digits(size: f32) -> FontId {
    FontId::new(q(size), egui::FontFamily::Name("digits".into()))
}

fn text_w(p: &egui::Painter, text: &str, f: FontId) -> f32 {
    p.layout_no_wrap(text.to_string(), f, Color32::WHITE).size().x
}

fn ellipsize(p: &egui::Painter, text: &str, f: FontId, max_w: f32) -> String {
    if max_w <= 0.0 { return String::new(); }
    if text_w(p, text, f.clone()) <= max_w { return text.to_string(); }
    let mut s = text.to_string();
    while !s.is_empty() && text_w(p, &format!("{s}…"), f.clone()) > max_w { s.pop(); }
    format!("{s}…")
}


// ---------- 矢量图标（雅黑缺 ⏮⏸⚠♪ 等字形会变问号，全部自绘，对齐 C# Canvas 坐标） ----------
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().enumerate() {
        table[*c as usize] = i as u8;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32; let mut bits = 0;
    for &c in s.as_bytes() {
        if c == b'=' { break; }
        let v = table[c as usize];
        if v == 255 { continue; }
        acc = (acc << 6) | v as u32; bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); }
    }
    Some(out)
}
fn weather_kind(code: i32, night: bool) -> &'static str {
    match code {
        0 => if night { "clear-night" } else { "sunny" },
        1 | 2 => if night { "partly-night" } else { "partly" },
        3 => "overcast",
        45 | 48 => "fog",
        51 | 53 | 55 => "drizzle",
        66 | 67 => "sleet",
        71 | 73 | 75 | 77 | 85 | 86 => "snow",
        95 | 96 | 99 => "thunder",
        61 | 63 | 65 | 80 | 81 | 82 => "rain",
        _ => "cloudy",
    }
}
fn draw_note(p: &egui::Painter, center: Pos2, size: f32, col: Color32) {
    // ♪ 矢量：符头椭圆 + 符干 + 符尾
    let r = size / 2.0;
    p.add(egui::Shape::ellipse_filled(center + vec2(-r * 0.35, r * 0.55), vec2(r * 0.42, r * 0.32), col));
    p.line_segment([center + vec2(r * 0.05, r * 0.55), center + vec2(r * 0.05, -r * 0.75)],
                   Stroke::new(size * 0.11, col));
    let flag = vec![center + vec2(r * 0.05, -r * 0.75), center + vec2(r * 0.62, -r * 0.5),
                    center + vec2(r * 0.62, -r * 0.12), center + vec2(r * 0.05, -r * 0.38)];
    p.add(egui::Shape::convex_polygon(flag, col, Stroke::NONE));
}
fn draw_warning(p: &egui::Painter, center: Pos2, size: f32) {
    let r = size / 2.0;
    let tri = vec![center + vec2(0.0, -r * 0.85), center + vec2(r * 0.9, r * 0.7), center + vec2(-r * 0.9, r * 0.7)];
    p.add(egui::Shape::convex_polygon(tri, Color32::from_rgb(0xFF, 0xC5, 0x3D),
        Stroke::new(1.5, Color32::from_rgb(0xB4, 0x53, 0x09))));
    p.line_segment([center + vec2(0.0, -r * 0.32), center + vec2(0.0, r * 0.28)],
                   Stroke::new(size * 0.13, Color32::from_rgb(0x1A, 0x1A, 0x20)));
    p.circle_filled(center + vec2(0.0, r * 0.5), size * 0.07, Color32::from_rgb(0x1A, 0x1A, 0x20));
}
fn draw_chevron(p: &egui::Painter, center: Pos2, size: f32, col: Color32, down: bool) {
    let r = size / 2.0;
    let pts = if down {
        vec![center + vec2(-r, -r * 0.4), center + vec2(0.0, r * 0.5), center + vec2(r, -r * 0.4)]
    } else {
        vec![center + vec2(r * 0.4, -r), center + vec2(-r * 0.5, 0.0), center + vec2(r * 0.4, r)]
    };
    p.add(egui::Shape::line(pts, Stroke::new(2.2, col)));
}
/// 播放控制图标：C# 28x28 Canvas 原坐标（第 28 条对齐）
fn draw_control(p: &egui::Painter, center: Pos2, kind: &str, scale: f32) {
    let o = center - vec2(14.0, 14.0) * scale;
    let pt = |x: f32, y: f32| o + vec2(x, y) * scale;
    let rr = |x: f32, y: f32, w: f32, h: f32, rad: f32| {
        p.rect_filled(Rect::from_min_size(pt(x, y), vec2(w, h) * scale),
                      Rounding::same((rad * scale) as u8), Color32::WHITE);
    };
    // 真圆角三角：每条边两端收进圆角半径，顶点用二次贝塞尔采样，
    // 不再靠粗描边+圆点拼（那正是尖角扎眼的来源）
    let tri = |pts: [(f32, f32); 3]| {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
        let r = 3.2 * scale;
        let mut path: Vec<Pos2> = Vec::new();
        for i in 0..3 {
            let cur = v[i];
            let prev = v[(i + 2) % 3];
            let next = v[(i + 1) % 3];
            let d1 = (prev - cur).normalized();
            let d2 = (next - cur).normalized();
            let a = cur + d1 * r;
            let b = cur + d2 * r;
            path.push(a);
            for k in 1..=6 {
                let t = k as f32 / 6.0;
                let q = pos2(
                    a.x * (1.0 - t) * (1.0 - t) + cur.x * 2.0 * (1.0 - t) * t + b.x * t * t,
                    a.y * (1.0 - t) * (1.0 - t) + cur.y * 2.0 * (1.0 - t) * t + b.y * t * t);
                path.push(q);
            }
        }
        p.add(egui::Shape::convex_polygon(path, Color32::WHITE, Stroke::NONE));
    };
    match kind {
        "prev" => { rr(2.5, 4.0, 5.5, 20.0, 2.75); tri([(25.0, 4.5), (11.0, 14.0), (25.0, 23.5)]); }
        "next" => { tri([(3.0, 4.5), (17.0, 14.0), (3.0, 23.5)]); rr(20.0, 4.0, 5.5, 20.0, 2.75); }
        // 暂停与上下首同高 20、光学宽 21，中间不再格外小
        "pause" => { rr(3.5, 4.0, 7.0, 20.0, 3.5); rr(17.5, 4.0, 7.0, 20.0, 3.5); }
        _ => tri([(7.0, 3.5), (25.0, 14.0), (7.0, 24.5)]),
    }
}
/// 自定义滑杆：C# 样式 轨道5px #33FFFFFF + 强调色填充 + 白色16px圆钮
fn draw_slider(ui: &mut egui::Ui, rect: Rect, value: &mut f32, range: std::ops::RangeInclusive<f32>, accent: Color32, id: &str) -> bool {
    // 稳定 Id（不能用 rect 位置：缩放改变 zoom 后位置变、拖拽身份丢失，只能拖一点）
    let resp = ui.interact(rect, egui::Id::new(("slider", id)), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let mut changed = false;
    if resp.dragged() || resp.clicked() {
        let pointer = resp.interact_pointer_pos()
            .or_else(|| ui.ctx().input(|i| i.pointer.latest_pos()));
        if let Some(pos) = pointer {
            let t = ((pos.x - rect.min.x - 8.0) / (rect.width() - 16.0)).clamp(0.0, 1.0);
            let v = lo + t * (hi - lo);
            if (v - *value).abs() > f32::EPSILON { *value = v; changed = true; }
        }
    }
    let t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let p = ui.painter();
    let track = Rect::from_min_size(pos2(rect.min.x, rect.center().y - 2.5), vec2(rect.width(), 5.0));
    p.rect_filled(track, Rounding::same(3), Color32::from_rgba_unmultiplied(255, 255, 255, 51));
    p.rect_filled(Rect::from_min_size(track.min, vec2(8.0 + t * (rect.width() - 16.0), 5.0)),
                  Rounding::same(3), accent);
    let knob = pos2(rect.min.x + 8.0 + t * (rect.width() - 16.0), rect.center().y);
    p.circle_filled(knob + vec2(0.0, 1.0), 8.0, Color32::from_rgba_unmultiplied(0, 0, 0, 90));
    p.circle_filled(knob, 8.0, Color32::WHITE);
    changed
}

/// 彩色天气图标（第 27/40/53 条骨架：矢量自绘 + 轻动画；Meteocons 原图移植见 MIGRATION）
fn draw_weather_icon(p: &egui::Painter, center: Pos2, size: f32, code: i32, time: f64, night: bool) {
    let r = size / 2.0;
    let sun = Color32::from_rgb(0xFF, 0xC5, 0x3D);
    let cloud = Color32::from_rgb(0xC7, 0xD2, 0xE0);
    let drift = ((time * 0.8).sin() as f32 * size * 0.04);
    let draw_cloud = |c: Pos2, col: Color32| {
        p.circle_filled(c + vec2(-r * 0.35, r * 0.15), r * 0.42, col);
        p.circle_filled(c + vec2(r * 0.1, -r * 0.1), r * 0.52, col);
        p.circle_filled(c + vec2(r * 0.45, r * 0.18), r * 0.38, col);
        p.rect_filled(Rect::from_center_size(c + vec2(0.0, r * 0.35), vec2(r * 1.5, r * 0.5)),
                      Rounding::same((r * 0.25) as u8), col);
    };
    match code {
        0 | 1 if night => {
            // 金月牙 + 星
            p.circle_filled(center, r * 0.62, Color32::from_rgb(0xFF, 0xD9, 0x66));
            p.circle_filled(center + vec2(r * 0.38, -r * 0.22), r * 0.52, Color32::TRANSPARENT);
            p.circle_filled(center + vec2(r * 0.62, -r * 0.55), r * 0.09, Color32::WHITE);
        }
        0 | 1 => {
            let rot = (time * 0.25) as f32;
            for i in 0..8 {
                let a = rot + i as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([center + d * r * 0.62, center + d * r * 0.92],
                               Stroke::new(size * 0.09, sun));
            }
            p.circle_filled(center, r * 0.5, sun);
            p.circle_filled(center + vec2(-r * 0.15, -r * 0.15), r * 0.18,
                            Color32::from_rgb(0xFF, 0xE0, 0x8A));
        }
        2 => {
            p.circle_filled(center + vec2(-r * 0.35, -r * 0.35), r * 0.38, sun);
            draw_cloud(center + vec2(drift, r * 0.18), cloud);
        }
        45 | 48 => {
            draw_cloud(center + vec2(drift, -r * 0.15), cloud);
            for i in 0..3 {
                let y = center.y + r * (0.45 + i as f32 * 0.28);
                p.line_segment([pos2(center.x - r * 0.6, y), pos2(center.x + r * 0.6, y)],
                               Stroke::new(size * 0.07, Color32::from_rgb(0x9A, 0xA8, 0xB8)));
            }
        }
        71 | 73 | 75 | 77 | 85 | 86 => {
            draw_cloud(center + vec2(drift, -r * 0.2), cloud);
            for i in 0..3 {
                let x = center.x + (i as f32 - 1.0) * r * 0.55;
                let y = center.y + r * 0.55 + ((time * 0.7 + i as f64 * 0.33).fract() as f32) * r * 0.3;
                let fc = Color32::from_rgb(0xBF, 0xE3, 0xFF);
                for k in 0..3 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_3;
                    let d = vec2(a.cos(), a.sin()) * size * 0.13;
                    p.line_segment([pos2(x, y) - d, pos2(x, y) + d], Stroke::new(1.6, fc));
                }
            }
        }
        95 | 96 | 99 => {
            draw_cloud(center + vec2(drift, -r * 0.25), Color32::from_rgb(0x8A, 0x96, 0xA8));
            let bolt = vec![
                center + vec2(r * 0.08, r * 0.25), center + vec2(-r * 0.22, r * 0.72),
                center + vec2(r * 0.02, r * 0.72), center + vec2(-r * 0.1, r * 1.0),
                center + vec2(r * 0.3, r * 0.55), center + vec2(r * 0.05, r * 0.55),
            ];
            p.add(egui::Shape::convex_polygon(bolt, Color32::from_rgb(0xFF, 0xD9, 0x3D), Stroke::NONE));
        }
        51..=67 | 80..=82 => {
            draw_cloud(center + vec2(drift, -r * 0.25), cloud);
            for i in 0..3 {
                let x = center.x + (i as f32 - 1.0) * r * 0.55;
                let fall = ((time * 1.4 + i as f64 * 0.33).fract() as f32) * r * 0.45;
                let y = center.y + r * 0.42 + fall;
                p.line_segment([pos2(x, y), pos2(x - r * 0.08, y + r * 0.3)],
                               Stroke::new(size * 0.08, Color32::from_rgb(0x4D, 0xB8, 0xFF)));
            }
        }
        _ => draw_cloud(center + vec2(drift, 0.0), cloud),
    }
}

// ---------- 系统状态（Windows） ----------
#[cfg(windows)]
fn power_status() -> Option<(bool, u8)> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    unsafe {
        let mut st = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut st).ok()?;
        if st.BatteryLifePercent == 255 { return None; }
        Some((st.ACLineStatus == 1, st.BatteryLifePercent))
    }
}
#[cfg(not(windows))]
fn power_status() -> Option<(bool, u8)> { None }

#[cfg(windows)]
fn mem_status() -> Option<(f32, String)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut st = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        GlobalMemoryStatusEx(&mut st).ok()?;
        let total = st.ullTotalPhys as f64 / 1_073_741_824.0;
        let used = total - st.ullAvailPhys as f64 / 1_073_741_824.0;
        Some((st.dwMemoryLoad as f32, format!("{used:.1} / {total:.0} GB")))
    }
}
#[cfg(not(windows))]
fn mem_status() -> Option<(f32, String)> { None }

#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    unsafe {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        let v = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        Some((v(idle), v(kernel) + v(user)))
    }
}
#[cfg(not(windows))]
fn cpu_times() -> Option<(u64, u64)> { None }

impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] { [0.0; 4] }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        let time = ctx.input(|i| i.time);

        if !self.centered {
            self.centered = true;
            // 放到光标所在显示器顶部居中（第 32 条多屏）
            let ppp = ctx.pixels_per_point();
            if let Some((mx, my, mw, _)) = system::cursor_monitor() {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                    pos2((mx + (mw - WIN_W * ppp) / 2.0) / ppp, my / ppp)));
            } else if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                    pos2((monitor.x - WIN_W) / 2.0, 0.0)));
            }
            if let Some(v) = system::volume_get() { self.s.volume = v; }
        }
        // 托盘事件（第 33 条）：逐项动作
        while let Ok(action) = self.tray_rx.try_recv() {
            match action {
                "expand" => {
                    self.hidden = false;
                    let on = !self.expanded;
                    self.set_expanded(on);
                    if on { self.goto_page(Page::Main); }
                }
                "hide" => {
                    self.hidden = !self.hidden;
                    if self.hidden { self.set_expanded(false); self.summoned = false; }
                }
                "weather" => { self.hidden = false; self.set_expanded(true); self.goto_page(Page::Weather); }
                "resource" => { self.hidden = false; self.set_expanded(true); self.goto_page(Page::Resource); }
                "settings" => { self.hidden = false; self.set_expanded(true); self.goto_page(Page::Settings); }
                "quit" => { self.s.save(); std::process::exit(0); }
                _ => {}
            }
        }
        // 全局热键（第 34 条）：呼出/收起；全屏时按逻辑规则覆盖隐藏（第 44 条）
        while self.hotkey_rx.try_recv().is_ok() {
            if self.hidden {
                self.hidden = false; self.summoned = true; self.set_expanded(true);
            } else if self.expanded {
                self.set_expanded(false); self.summoned = false;
            } else {
                self.summoned = true; self.set_expanded(true);
            }
        }
        // 音量实时同步（第 18 条）：CoreAudio 事件回调推送，键盘改动立刻跟随；
        // 2s 慢轮询仅兜底（默认设备切换等事件丢失场景）
        while let Ok(v) = self.vol_rx.try_recv() {
            if (v - self.s.volume).abs() > 0.001 { self.s.volume = v; }
        }
        if self.vol_at.map(|t| t.elapsed() > Duration::from_secs(2)).unwrap_or(true) {
            self.vol_at = Some(now);
            if let Some(v) = system::volume_get() {
                if (v - self.s.volume).abs() > 0.005 { self.s.volume = v; }
            }
        }
        while let Ok(b) = self.bright_rx.try_recv() {
            if let Some(v) = b {
                self.brightness_known = true;
                // 用户刚拖过滑杆 2s 内不让读回值覆盖（WMI 生效有延迟，旧版拖动被拽回）
                let recent_set = self.brightness_set_at
                    .map(|t| t.elapsed() < Duration::from_secs(2)).unwrap_or(false);
                if !recent_set { self.s.brightness = v; }
            }
        }
        while let Ok(res) = self.city_rx.as_ref().map(|rx| rx.try_recv()).unwrap_or(Err(std::sync::mpsc::TryRecvError::Empty)) {
            self.city_results = res;
        }

        // 数据接收
        while let Ok(mut m) = self.media_rx.try_recv() {
            if !m.cover_changed { m.cover = std::mem::take(&mut self.media.cover); }
            // 本地播放时钟锚点（45/56）：媒体线程 400ms 一报，
            // 歌词偏移若直接用报告位置就是 400ms 一跳的 PPT
            self.pos_base = m.position_secs;
            self.pos_at = Some(now);
            if m.has_session && !m.title.is_empty() {
                let mut g=m.clone(); g.cover=Vec::new(); self.last_player=Some(g);
            }
            self.media = m;
        }
        if self.media.playing {
            if let Some(at) = self.pos_at {
                self.media.position_secs = self.pos_base + at.elapsed().as_secs_f64();
            }
        }
        if let Some(rx) = &self.weather_rx {
            match rx.try_recv() {
                Ok(w) => {
                    if w.is_some() { self.weather = w; self.weather_retry_at = None; }
                    else { self.weather_retry_at = Some(Instant::now() + Duration::from_secs(20)); }
                    self.weather_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.weather_rx = None;
                    self.weather_retry_at = Some(Instant::now() + Duration::from_secs(20));
                }
                Err(_) => {}
            }
        }
        let need_weather = self.weather_fetched
            .map(|t| t.elapsed() > Duration::from_secs(1800)) // 积极缓存 30 分钟
            .unwrap_or(true)
            && self.weather_retry_at.map(|t| Instant::now() >= t).unwrap_or(true);
        if need_weather && self.weather_rx.is_none() { self.fetch_weather(); }

        // 插拔通知（第 82/84 条）：AC 状态变化推小岛，3.5 秒消失
        if let Some((ac, pct)) = self.power_cached() {
            if let Some(prev) = self.power_ac {
                if prev != ac {
                    self.power_notice = Some((
                        if ac { format!("正在充电 {pct}") } else { format!("断开电源 {pct}") },
                        Instant::now(),
                    ));
                }
            }
            self.power_ac = Some(ac);
        }
        if self.power_notice.as_ref().map(|(n, t)| {
            let dur = if n.starts_with("待办") { 6500 } else { 3500 };
            t.elapsed() > Duration::from_millis(dur)
        }).unwrap_or(false) {
            self.power_notice = None;
        }
        // 待办提醒：到点胶囊弹出（只判本地时间，不联网）
        // 免打扰与待办关系是设置项（默认照常弹）：关掉该项后，免打扰期间不弹，
        // 且不把 reminded 吞掉——关免打扰后仍在提醒窗口内会补弹；已弹出的也收回。
        let todo_blocked_by_dnd = self.s.dnd && !self.s.todo_remind_in_dnd;
        if todo_blocked_by_dnd
            && self.power_notice.as_ref().map(|(n, _)| n.starts_with("待办")).unwrap_or(false) {
            self.power_notice = None;
        }
        if self.todo_check_at.map(|t| t.elapsed() > Duration::from_secs(1)).unwrap_or(true) {
            self.todo_check_at = Some(Instant::now());
            let d = calendar::now_local();
            let today = format!("{}-{}-{}", d.year, d.month, d.day);
            let mut fire: Option<String> = None;
            let now_min = d.hour * 60 + d.minute;
            for t in self.s.todos.iter_mut() {
                let due = t.time.split(':').collect::<Vec<_>>();
                let due_min = if due.len() == 2 {
                    due[0].parse::<u32>().unwrap_or(99) * 60 + due[1].parse::<u32>().unwrap_or(99)
                } else { u32::MAX };
                if self.s.todo_remind_enabled && !todo_blocked_by_dnd && !t.done && !t.reminded && t.date == today
                    && !t.time.is_empty()
                    && due_min.saturating_sub(self.s.todo_remind_lead) <= now_min
                    && now_min <= due_min + 5 {
                    t.reminded = true;
                    fire = Some(t.text.clone());
                    break;
                }
            }
            if let Some(text) = fire {
                self.s.save();
                self.power_notice = Some((format!("待办 · {text}"), Instant::now()));
                ctx.request_repaint();
            }
        }

        // 专辑封面色（第 10/41/73 条）：解码成功才消费 hash（旧版先更新 hash，
        // JPEG 解码失败后同封面永不再试）；灰阶封面全像素平均兜底不沿用上一首色
        if self.media.cover.is_empty() {
            if self.cover_hash != 0 {
                self.cover_hash = 0;
                self.album_raw = None;
                self.album_bg = None;
                self.album_accent = None;
            }
        } else {
            // 采样 hash（头/中/尾各 2KB + 长度）：旧版每帧全量 fold 整张封面，
            // 240Hz 下白吃帧预算；同封面采样恒定，切歌必变
            let cov = &self.media.cover;
            let mut hash = 1469598103934665603u64 ^ (cov.len() as u64).wrapping_mul(1099511628211);
            for seg in [0usize, cov.len() / 2, cov.len().saturating_sub(2048)] {
                for b in cov.iter().skip(seg).take(2048) {
                    hash = (hash ^ *b as u64).wrapping_mul(1099511628211);
                }
            }
            if hash != self.cover_hash {
                match image::load_from_memory(&self.media.cover) {
                    Ok(img) => {
                        self.cover_hash = hash;
                        let small = img.resize_exact(32, 32, image::imageops::FilterType::Triangle).to_rgb8();
                        let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                        let (mut ar, mut ag, mut ab) = (0u32, 0u32, 0u32);
                        for px in small.pixels() {
                            ar += px.0[0] as u32; ag += px.0[1] as u32; ab += px.0[2] as u32;
                            let (mx, mn) = (*px.0.iter().max().unwrap(), *px.0.iter().min().unwrap());
                            if mx - mn < 30 { continue; }
                            r += px.0[0] as u32; g += px.0[1] as u32; b += px.0[2] as u32; n += 1;
                        }
                        let total = (small.width() * small.height()).max(1);
                        self.album_raw = Some(if n > 0 {
                            ((r / n) as f32, (g / n) as f32, (b / n) as f32)
                        } else {
                            ((ar / total) as f32, (ag / total) as f32, (ab / total) as f32)
                        });
                        self.apply_album_raw();
                    }
                    Err(e) => eprintln!("[cover] decode failed ({} bytes): {e}", self.media.cover.len()),
                }
            }
        }
        let bg_target = if self.s.album_color && self.media.has_session {
            self.album_bg.unwrap_or_else(|| hex_color(&self.s.island_color))
        } else { hex_color(&self.s.island_color) };
        let lerp = (dt / 0.7 * 3.0).min(1.0);
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * lerp) as u8;
        self.bg_current = Color32::from_rgb(
            mix(self.bg_current.r(), bg_target.r()),
            mix(self.bg_current.g(), bg_target.g()),
            mix(self.bg_current.b(), bg_target.b()));

        // 弹簧积分（子步 ≤1/480s，第 64 条）。全区间丝滑映射（默认 0.65 与 C# 手感一致）：
        // 刚度 260→190、阻尼比 ζ 0.95→0.45 随弹性插值，阻尼=2ζ√k。
        // 旧映射低弹性 ζ≈0.99 临界阻尼拖尾发涩、高弹性过冲被 1.10 夹平峰顶发顿；
        // 新映射低弹性快收不拖、高弹性过冲放开到 1.18 峰顶圆润。
        // 帧时用 egui stable_dt：静止 50ms 刷新后点击，旧版 dt=50ms 一帧跳完
        // 前 50ms 行程（起步瞬移、无果冻）；stable_dt 在没请求重绘时用预测帧时，
        // 动画中则为真实 vsync 间隔（240Hz≈4.2ms），满帧顺滑。
        let target = if self.expanded { 1.0 } else { 0.0 };
        let e = self.s.elasticity.clamp(0.0, 1.0);
        let stiffness = 260.0 - 70.0 * e;
        let damping = 2.0 * (0.95 - 0.47 * e) * stiffness.sqrt();
        let spring_dt = ctx.input(|i| i.stable_dt).clamp(0.0005, 1.0 / 30.0);
        let mut remain = spring_dt;
        while remain > 0.0 {
            let h = remain.min(1.0 / 480.0);
            let force = stiffness * (target - self.spring_p) - damping * self.spring_v;
            self.spring_v += force * h;
            self.spring_p += self.spring_v * h;
            remain -= h;
        }
        if !self.spring_p.is_finite() || !self.spring_v.is_finite() {
            self.spring_p = target; self.spring_v = 0.0; // 状态机自愈，永不消失
        }
        if (self.spring_p - target).abs() < 0.002 && self.spring_v.abs() < 0.03 {
            self.spring_p = target;
            self.spring_v = 0.0;
        }
        // 1.4s 强制收尾（第 46/48 条）：弹簧永不卡末态
        if animating_check(self.spring_p, target) {
            let since = *self.expand_started.get_or_insert(now);
            if now.duration_since(since) > Duration::from_millis(1400) {
                self.spring_p = target; self.spring_v = 0.0;
            }
        } else { self.expand_started = None; }
        let animating = self.spring_p != target;
        if !animating && !self.expanded && self.page != Page::Main {
            self.page = Page::Main; // 收起落稳后复位主页，下次展开从主页起
        }
        // 25/39：天气页已打开=预警已看过，关闭之（胶囊不再常驻；
        // 天气页内横幅读原始 warning，仍可见）
        if self.expanded && self.page == Page::Weather {
            self.dismiss_warning();
        }
        // 通知弹簧：新消息胀开（图标缩放过冲+淡入+滑入），消失缩回，不许蹦
        notify::set_ctx(ctx.clone());
        while let Ok(n)=self.notice_rx.try_recv(){
            // 闪烁/toast 通道偶发一帧空表会让图标消失又蹦回=跳动；
            // 空表先宽限 600ms，期间有新表立刻取消（点图标清除走 dismissed 过滤，不受影响）
            if n.is_empty() && !self.notices.is_empty() {
                if self.notice_empty_since.is_none() { self.notice_empty_since=Some(Instant::now()); }
            } else { self.notice_empty_since=None; self.notices=n; }
        }
        if self.notice_empty_since.map(|t|t.elapsed()>Duration::from_millis(600)).unwrap_or(false) {
            self.notice_empty_since=None; self.notices=Vec::new();
        }
        {
            self.dismissed_kinds.retain(|k| self.notices.iter().any(|n| n.kind==*k));
            let ns=self.active_notices();
            if !ns.is_empty() { self.last_notices=ns.clone(); }
            let key=ns.iter().map(|n|n.kind.key()).collect::<Vec<_>>().join(",");
            if key!=self.notice_key {
                // 只在从无到有时胀开；已有通知再来一家不许把 notice_p 打回，
                // 否则老图标跟着缩一截再胀回，看着就是跳
                if !key.is_empty() && self.notice_key.is_empty() {
                    self.notice_p=self.notice_p.min(0.15); self.notice_v=0.0;
                }
                self.notice_key=key;
            }
            let tgt=if ns.is_empty(){0.0}else{1.0};
            let mut rem=spring_dt;
            while rem>0.0{let h=rem.min(1.0/480.0);
                let f=stiffness*(tgt-self.notice_p)-damping*self.notice_v;
                self.notice_v+=f*h; self.notice_p+=self.notice_v*h; rem-=h;}
            if (self.notice_p-tgt).abs()<0.002 && self.notice_v.abs()<0.03 {
                self.notice_p=tgt; self.notice_v=0.0;
            }
        }
        // 内存日志：每 60s 报工作集/私有内存/纹理数到 memory.log，优化有据可查
        if self.mem_log_at.map(|t|t.elapsed()>Duration::from_secs(5)).unwrap_or(true) {
            self.mem_log_at=Some(Instant::now());
            if !self.expanded { system::trim_working_set(); }
            system::log_memory(self.textures.len());
        }
        // 输入法中英指示：Shift 切换时天气图标淡出显示中/英 1.6s 淡回
        if self.s.ime_indicator && self.ime_poll_at.map(|t|t.elapsed()>Duration::from_millis(80)).unwrap_or(true) {
            self.ime_poll_at=Some(Instant::now());
            if let Some(native)=system::ime_native() {
                if let Some(prev)=self.ime_native {
                    if prev!=native { self.ime_show_until=Some(Instant::now()+Duration::from_millis(1600)); }
                }
                self.ime_native=Some(native);
            }
        }
        {
            let tgt=if self.s.ime_indicator && self.ime_show_until.map(|t|Instant::now()<t).unwrap_or(false){1.0}else{0.0};
            let mut rem=spring_dt;
            while rem>0.0{let h=rem.min(1.0/480.0);
                let f=stiffness*(tgt-self.ime_p)-damping*self.ime_v;
                self.ime_v+=f*h; self.ime_p+=self.ime_v*h; rem-=h;}
            if (self.ime_p-tgt).abs()<0.002 && self.ime_v.abs()<0.03 { self.ime_p=tgt; self.ime_v=0.0; }
        }
        // 满帧动画；静止 50ms 刷新（胶囊图标动画/托盘/穿透判定，第 53 条）
        if animating || self.media.playing || self.power_notice.is_some()
            || (self.notice_p - if self.active_notices().is_empty() {0.0} else {1.0}).abs() > 0.002
            || (self.sort_p - if self.sort_open { 1.0 } else { 0.0 }).abs() > 0.002
            || self.ime_p > 0.002 || self.ime_show_until.map(|t|Instant::now()<t).unwrap_or(false)
            || self.page_anim_at.map(|t| t.elapsed() < Duration::from_millis(320)).unwrap_or(false) {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        // 整体等比缩放（第 31/44/49 条）：egui zoom 缩放全部内容含字体图标，
        // 窗口逻辑尺寸反向调整保持物理尺寸不变
        let scale = self.s.island_scale.clamp(0.85, 1.12);
        if (ctx.zoom_factor() - scale).abs() > 0.001 {
            ctx.set_zoom_factor(scale);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(
                vec2(WIN_W / scale, WIN_H / scale)));
        }
        let view_w = WIN_W / scale;
        let view_h = WIN_H / scale;
        let p = self.spring_p.clamp(-0.08, 1.18); // 过冲夹紧（46 条）：放开峰顶不夹平，窗内仍容得下
        // 显示模式（第 29 条）：真全屏隐藏（热键召唤可覆盖），最大化紧凑胶囊。
        // 100ms 缓存（C# 150ms 定时器同理）：240Hz 下每帧 Win32 查询白吃帧预算
        while let Ok(n)=self.notice_rx.try_recv(){ self.notices=n; }
        let mode = match self.mode_cache {
            Some((m, at)) if at.elapsed() < Duration::from_millis(33) => m,
            _ => {
                let m = system::display_mode();
                self.mode_cache = Some((m, now));
                m
            }
        };
        let fullscreen_hidden = mode == system::DisplayMode::Fullscreen
            && !(self.summoned && self.s.hotkey_overrides_fullscreen);
        let compact = mode == system::DisplayMode::Maximized && !self.expanded && !self.summoned;
        // 紧凑↔正常同弹簧连续过渡：compact_p 1=紧凑 0=正常，展开时与 p 同时跑，
        // 紧凑胶囊直接果冻长成大岛，不先变正常胶囊（两段式已废）
        {
            let tgt = if compact {1.0} else {0.0};
            let mut rem = spring_dt;
            while rem > 0.0 { let h=rem.min(1.0/480.0);
                let f = stiffness*(tgt-self.compact_p)-damping*self.compact_v;
                self.compact_v += f*h; self.compact_p += self.compact_v*h; rem-=h; }
            if (self.compact_p-tgt).abs()<0.002 && self.compact_v.abs()<0.03 {
                self.compact_p=tgt; self.compact_v=0.0;
            } else { ctx.request_repaint(); }
        }
        let cp = self.compact_p.clamp(-0.08,1.18);
        // 动画期间冻结起止尺寸（C# AnimateTo 捕获 from/to）：歌词换行/页面
        // 高度中途变化不许拽跳正在跑的果冻；落稳后释放，下一动画重新捕获
        if animating {
            if self.anim_capsule_w.is_none() {
                self.anim_capsule_w = Some(self.capsule_width(ctx));
                self.anim_exp_h = Some(if self.page == Page::Main { self.main_height() } else { DETAIL_H });
            }
        } else {
            self.anim_capsule_w = None;
            self.anim_exp_h = None;
        }
        let capsule_w = self.anim_capsule_w
            .unwrap_or_else(|| self.capsule_width(ctx));
        let exp_h = self.anim_exp_h
            .unwrap_or_else(|| if self.page == Page::Main { self.main_height() } else { DETAIL_H });
        // 播放器出现/消失动画：player_p 弹簧驱动淡入淡出+高度弹簧收缩，
        // 音乐软件清掉时大岛高度果冻缩回，不许硬切（Edward 铁律全动画）
        {
            let has_player = self.media.has_session && !self.media.title.is_empty();
            let tgt = if has_player {1.0} else {0.0};
            let mut rem=spring_dt;
            while rem>0.0{let h=rem.min(1.0/480.0);
                let f=stiffness*(tgt-self.player_p)-damping*self.player_v;
                self.player_v+=f*h; self.player_p+=self.player_v*h; rem-=h;}
            if (self.player_p-tgt).abs()<0.002 && self.player_v.abs()<0.03 {
                self.player_p=tgt; self.player_v=0.0;
            } else { ctx.request_repaint(); }
        }
        // 大岛高度弹簧：播放器消失/出现、选择器增减改高时平滑伸缩
        let exp_h = if animating {
            self.exp_h_disp = Some(exp_h); self.exp_h_v = 0.0; exp_h
        } else {
            let mut disp = self.exp_h_disp.unwrap_or(exp_h);
            if (disp-exp_h).abs()>0.5 || self.exp_h_v.abs()>1.0 {
                let mut rem=spring_dt;
                while rem>0.0{let h=rem.min(1.0/480.0);
                    let f=stiffness*(exp_h-disp)-damping*self.exp_h_v;
                    self.exp_h_v+=f*h; disp+=self.exp_h_v*h; rem-=h;}
                if (disp-exp_h).abs()<0.5 && self.exp_h_v.abs()<8.0 {
                    disp=exp_h; self.exp_h_v=0.0;
                } else { ctx.request_repaint(); }
            } else { disp=exp_h; self.exp_h_v=0.0; }
            self.exp_h_disp=Some(disp); disp
        };
        // 胶囊宽度弹簧：歌词换行/预警/通知/天气变化改宽时平滑伸缩不跳变，
        // 参数与展开弹簧同套（刚度/阻尼随弹性）；展开动画期间用冻结宽不参与
        let capsule_w = if animating {
            self.cap_w_disp = Some(capsule_w);
            self.cap_w_v = 0.0;
            capsule_w
        } else {
            let mut disp = self.cap_w_disp.unwrap_or(capsule_w);
            if (disp - capsule_w).abs() > 0.5 || self.cap_w_v.abs() > 1.0 {
                let mut rem = spring_dt;
                while rem > 0.0 {
                    let h = rem.min(1.0 / 480.0);
                    let force = stiffness * (capsule_w - disp) - damping * self.cap_w_v;
                    self.cap_w_v += force * h;
                    disp += self.cap_w_v * h;
                    rem -= h;
                }
                if (disp - capsule_w).abs() < 0.5 && self.cap_w_v.abs() < 8.0 {
                    disp = capsule_w;
                    self.cap_w_v = 0.0;
                } else {
                    ctx.request_repaint(); // 宽度动画中满帧，不等 50ms 静止刷新
                }
            } else {
                disp = capsule_w;
                self.cap_w_v = 0.0;
            }
            self.cap_w_disp = Some(disp);
            disp.clamp(180.0, 560.0)
        };
        // 宽/高/圆角/顶距全部随弹簧 p（含过冲）插值，与 C# OnRenderingFrame 一致：
        // 顶距胶囊 12 → 大岛 8，展开时整岛微微上浮，果冻感一半来自这里
        let base_w = capsule_w + (110.0 - capsule_w) * cp;
        let w = (base_w + (EXPANDED_W - base_w) * p).max(60.0);
        let base_h = CAPSULE_H + (30.0 - CAPSULE_H) * cp;
        let mut h = (base_h + (exp_h - base_h) * p).max(28.0);
        // 88：收起态过冲不许矮过胶囊高，否则内容下半截被裁
        if !self.expanded { h = h.max(base_h); }
        let top = 12.0 + (8.0 - 12.0) * p.max(cp);
        // 偏移夹紧不许出窗被裁（第 31/46 条）
        let max_off = ((view_w - w) / 2.0 - 4.0).max(0.0);
        let cx = view_w / 2.0 + self.s.island_offset_x.clamp(-max_off, max_off);
        let island = Rect::from_min_size(pos2(cx - w / 2.0, top), vec2(w, h));
        let radius = ((24.0 + (36.0 - 24.0) * p) + (15.0 - 24.0) * cp * (1.0-p)).max(0.0);
        // 全局光标（物理像素→窗口逻辑坐标）：穿透/悬停召唤/点岛外都靠它
        let ppp = ctx.pixels_per_point();
        let outer = ctx.input(|i| i.viewport().outer_rect);
        let global_pointer = match (system::cursor_pos(), outer) {
            (Some((gx, gy)), Some(o)) => Some(pos2(gx / ppp - o.min.x, gy / ppp - o.min.y)),
            _ => ctx.input(|i| i.pointer.hover_pos()),
        };
        let pointer_in_island = global_pointer.map(|pp| island.contains(pp)).unwrap_or(false);
        // 隐藏态悬停召唤（第 33/44 条）：停岛位 2.5s 只呼胶囊不展开，离开缩回
        if self.hidden {
            let zone = Rect::from_min_size(
                pos2(view_w / 2.0 + self.s.island_offset_x.clamp(-max_off, max_off) - 110.0, 0.0),
                vec2(220.0, 60.0));
            let in_zone = global_pointer.map(|pp| zone.contains(pp)).unwrap_or(false);
            if in_zone {
                let since = *self.summon_since.get_or_insert(now);
                if now.duration_since(since) > Duration::from_millis(2500) {
                    self.hidden = false; self.summoned = true;
                    self.summon_since = None;
                }
            } else { self.summon_since = None; }
        }
        // 悬停召唤后离开缩回（44 条：只呼胶囊，离开回隐藏；展开后不缩）
        if self.summoned && !self.hidden && !self.expanded && !pointer_in_island
            && self.power_notice.is_none() {
            let since = *self.leave_since.get_or_insert(now);
            if now.duration_since(since) > Duration::from_millis(4000) {
                // 4s 无操作才缩回，避免召唤后还没点就消失
                self.hidden = true;
                self.summoned = false;
                self.leave_since = None;
            }
        }
        // 全局动画审计：隐藏/全屏/召唤不再硬切，vis_p 弹簧缩没/胀出
        let vis_tgt = if !self.hidden && !fullscreen_hidden {1.0} else {0.0};
        {
            let mut rem=spring_dt;
            while rem>0.0{let h=rem.min(1.0/480.0);
                let f=stiffness*(vis_tgt-self.vis_p)-damping*self.vis_v;
                self.vis_v+=f*h; self.vis_p+=self.vis_v*h; rem-=h;}
            if (self.vis_p-vis_tgt).abs()<0.002 && self.vis_v.abs()<0.03 {
                self.vis_p=vis_tgt; self.vis_v=0.0;
            } else { ctx.request_repaint(); }
        }
        let island_visible = vis_tgt>0.5 || self.vis_p>0.02;
        // 透明区点击穿透：光标不在岛上时整窗穿透；判定区外扩 8px，
        // 提前关穿透，避免光标刚进岛就点、穿透还没关导致点不开
        let pointer_near_island = global_pointer
            .map(|pp| island.expand(8.0).contains(pp)).unwrap_or(false);
        let want_passthrough = !island_visible || !pointer_near_island;
        if want_passthrough != self.passthrough {
            self.passthrough = want_passthrough;
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(want_passthrough));
        }
        // 全局左键边沿：点岛外收起（穿透后 egui 收不到，靠全局判定）
        let left = system::left_down();
        let global_clicked = left && !self.prev_left;
        self.prev_left = left;
        if global_clicked && island_visible && !pointer_in_island && self.expanded {
            self.set_expanded(false);
            self.summoned = false;
        }
        // 点胶囊展开走全局判定兜底（穿透竞态时 egui 收不到点击，不能点不开）：
        // 按下记位置，松开位移<6px 才算点击展开，拖拽移位不误展开（50 条）
        if global_clicked && island_visible && pointer_in_island && !self.expanded {
            // Edward 定：小岛有消息时点图标跳转，点别处展开大岛
            let had = global_pointer.map(|pp|
                self.notice_icon_rects.iter().any(|r| r.contains(pp))).unwrap_or(false);
            self.capsule_press = global_pointer.map(|pp| (pp, now, had));
        }
        if !left {
            if let Some((press_pos, press_at, press_had_notice)) = self.capsule_press.take() {
                let moved = global_pointer
                    .map(|pp| (pp - press_pos).length()).unwrap_or(99.0);
                if island_visible && !self.expanded && moved < 6.0
                    && press_at.elapsed() < Duration::from_millis(600)
                    && self.s.expand_mode != "hover" {
                    self.summoned = false;
                    // 25/39：胶囊有预警时点击直达天气页并关闭预警。
                    // 必须在这里判——全局兜底先于 Area 点击处理展开，
                    // 旧版只在 Area 里关预警，展开后 !expanded 不成立，永远关不掉
                    if press_had_notice {
                        // 点在通知图标上：只跳转不展开（图标点击已处理跳转）
                    } else if self.warning_active().is_some() && self.active_notices().is_empty() {
                        self.dismiss_warning();
                        self.set_expanded(true);
                        self.goto_page(Page::Weather);
                    } else {
                        self.set_expanded(true);
                    }
                }
            }
        }
        if !island_visible {
            return;
        }

        // 全窗透明层
        egui::Area::new(egui::Id::new("island"))
            .fixed_pos(pos2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_size(vec2(view_w, view_h));
                ui.set_opacity(self.vis_p.clamp(0.0,1.0));
                let painter = ui.painter().clone();
                // 岛体背景：竖向渐变（顶部浅→中部原色→底部深），专辑色/手动色
                // 都走这条；液态玻璃已按 Edward 要求直接删除，不再有开关/高光层。
                {
                    let base = self.bg_current;
                    let op = self.s.island_opacity.clamp(0.0, 1.0);
                    let mixw = |c: u8, t: f32| (c as f32 + (255.0 - c as f32) * t) as u8;
                    let top = Color32::from_rgba_unmultiplied(
                        mixw(base.r(), 0.35), mixw(base.g(), 0.35), mixw(base.b(), 0.35),
                        (255.0 * op) as u8);
                    let mid = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(),
                        (255.0 * op) as u8);
                    let bot = Color32::from_rgba_unmultiplied(
                        (base.r() as f32 * 0.55) as u8, (base.g() as f32 * 0.55) as u8,
                        (base.b() as f32 * 0.55) as u8, (255.0 * op) as u8);
                    let lerp_c = |a: Color32, b: Color32, t: f32| Color32::from_rgba_unmultiplied(
                        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
                        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
                        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
                        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t) as u8);
                    // 92: mesh rows follow rounded corners exactly; strips left
                    // mid-colour (black) inside top corners.
                    let rows = 64;
                    let mut mesh = egui::Mesh::default();
                    for i in 0..=rows {
                        let t = i as f32 / rows as f32;
                        let col = if t < 0.45 { lerp_c(top, mid, t / 0.45) }
                                  else { lerp_c(mid, bot, (t - 0.45) / 0.55) };
                        let y = island.min.y + t * island.height();
                        let d = (y - island.min.y).min(island.max.y - y);
                        let ins = if d < radius {
                            radius - (radius * radius - (radius - d).powi(2)).max(0.0).sqrt()
                        } else { 0.0 };
                        mesh.colored_vertex(pos2(island.min.x + ins, y), col);
                        mesh.colored_vertex(pos2(island.max.x - ins, y), col);
                        if i > 0 {
                            let b = (i * 2) as u32;
                            mesh.add_triangle(b - 2, b - 1, b);
                            mesh.add_triangle(b - 1, b + 1, b);
                        }
                    }
                    painter.add(egui::Shape::mesh(mesh));
                }
                painter.rect_stroke(island, Rounding::same(radius.round() as u8),
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 28)), egui::StrokeKind::Inside);

                let resp = ui.interact(island, egui::Id::new("island-body"),
                                       Sense::click_and_drag());
                let pointer = global_pointer;
                let inside = pointer_in_island;

                // 悬停展开（第 30 条）：280ms 展开，移开 650ms 收起，设置页不误收
                if self.s.expand_mode == "hover" {
                    if inside && !self.expanded
                        && self.notice_click_at.map(|t|t.elapsed()>Duration::from_millis(900)).unwrap_or(true) {
                        let since = *self.hover_since.get_or_insert(now);
                        if now.duration_since(since) > Duration::from_millis(280) {
                            self.set_expanded(true);
                        }
                        self.leave_since = None;
                    } else if !inside && self.expanded && self.page != Page::Settings {
                        let since = *self.leave_since.get_or_insert(now);
                        if now.duration_since(since) > Duration::from_millis(650) {
                            self.set_expanded(false);
                        }
                        self.hover_since = None;
                    } else {
                        self.hover_since = None;
                        self.leave_since = None;
                    }
                }

                // 拖拽改横向位置（第 50/54/60 条）：收起态拖胶囊，只改偏移不重布局
                if resp.drag_started() { self.drag_moved = 0.0; }
                if !self.expanded && self.s.drag_position_enabled && resp.dragged() {
                    self.drag_moved += resp.drag_delta().x.abs();
                    if self.drag_moved > 6.0 {
                        self.s.island_offset_x =
                            (self.s.island_offset_x + resp.drag_delta().x).clamp(-300.0, 300.0);
                    }
                }
                if resp.drag_stopped() { self.s.save(); }

                // 点击：胶囊展开；预警点击直达天气页并关闭提醒（第 21/25/39 条）
                // 岛内点空白无动作（第 58 条）；点岛外收起
                let clicked = ctx.input(|i| i.pointer.primary_clicked());
                if clicked {
                    if let Some(pp) = pointer {
                        if island.contains(pp) {
                            if !self.expanded && self.drag_moved <= 6.0
                                && !self.notice_icon_rects.iter().any(|r| r.contains(pp)) {
                                if self.warning_active().is_some() && self.active_notices().is_empty() {
                                    self.dismiss_warning();
                                    self.set_expanded(true);
                                    self.goto_page(Page::Weather);
                                } else if self.s.expand_mode == "click" {
                                    self.set_expanded(true);
                                }
                            } else if self.sort_open
                                && !self.sort_btn_rect.map(|r| r.contains(pp)).unwrap_or(false)
                                && !self.sort_pop_rect.map(|r| r.contains(pp)).unwrap_or(false) {
                                // 点岛内其他地方收回（81 条）；排序按钮与弹层本身除外——
                                // 旧版不排除弹层，点击先被这里关掉，选项永远收不到点击
                                self.sort_open = false;
                            }
                        } else if self.expanded {
                            self.set_expanded(false);
                        }
                    }
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    if self.sort_open { self.sort_open = false; }
                    else if self.expanded { self.set_expanded(false); }
                }

                // 通知图标单层过渡：大岛↔小岛/紧凑岛期间只画一份，
                // 位置/尺寸/可用宽全部随同一弹簧 p/cp 插值，禁止两份交叉淡入造成卡住跳变
                let notice_transition = !self.active_notices().is_empty()
                    && ((p > 0.02 && p < 0.98) || (cp > 0.02 && cp < 0.98));
                self.suppress_notices = notice_transition;
                // 内容：展开程度决定画胶囊还是大岛（过渡中交叉淡入淡出）
                if cp > 0.02 && p < 0.45 {
                    ui.set_opacity((cp * (1.0 - p / 0.45)).clamp(0.0,1.0));
                    self.draw_compact(ui, island);
                    ui.set_opacity(1.0);
                }
                if !(cp > 0.98 && p < 0.02) {
                    // 交叉淡入淡出 + 内容缩放，公式与 C# OnRenderingFrame 一致：
                    // contentP=clamp((t-0.1)/0.9)，大岛透明度展开=contentP/收起=1-contentP，
                    // 内容 0.96→1.0 EaseOutCubic、原点顶部中心。
                    // 旧版对 painter 克隆 set_opacity 后丢弃，淡入从未生效，内容硬切。
                    let t = p.clamp(0.0, 1.0);
                    let content_p = ((t - 0.1) / 0.9).clamp(0.0, 1.0);
                    let ease = 1.0 - (1.0 - content_p).powi(3);
                    // 透明度/缩放只由弹簧位置 p 决定，展开收起同一曲线：
                    // 旧版收起用 1-content_p，p=1 起步瞬间 alpha=0，
                    // 大岛内容先闪没、岛体再缩，就是 Edward 说的闪一下
                    let (exp_alpha, scale) = (content_p, 0.96 + 0.04 * ease);
                    let cap_alpha = ((0.45 - p) / 0.35).clamp(0.0, 1.0) * (1.0 - cp).clamp(0.0,1.0);
                    if cap_alpha > 0.0 {
                        ui.set_opacity(cap_alpha);
                        self.draw_capsule(ui, island, time, cap_alpha);
                        ui.set_opacity(1.0);
                    }
                    if exp_alpha > 0.0 && (self.expanded || p > 0.02) {
                        // 内容按最终尺寸布局（C# BitmapCache 固定布局同理），
                        // 不随中间岛宽每帧重排挤压；岛体圆角区裁剪，展开像揭开
                        let fw = (EXPANDED_W - 36.0) * scale;
                        let fh = (exp_h - 22.0) * scale;
                        let content = Rect::from_min_size(
                            pos2(island.center().x - fw / 2.0, island.min.y + 11.0),
                            vec2(fw, fh));
                        let prev_clip = ui.clip_rect();
                        ui.set_clip_rect(island);
                        ui.set_opacity(exp_alpha);
                        self.draw_expanded(ui, content, time, exp_alpha);
                        ui.set_opacity(1.0);
                        ui.set_clip_rect(prev_clip);
                    }
                }

                if notice_transition {
                    self.suppress_notices = false;
                    let ns = self.active_notices();
                    let smooth = |x: f32| { let x=x.clamp(0.0,1.0); x*x*(3.0-2.0*x) };
                    let (tp, tcp) = (smooth(p), smooth(cp));
                    // 小岛端点（正常胶囊→紧凑胶囊随 cp 连续）
                    let cap_x = cx - capsule_w/2.0 + 16.0;
                    let cmp_x = cx - 55.0 + 16.0;
                    let small_x = cap_x + (cmp_x-cap_x)*tcp;
                    let small_cy = (12.0+24.0) + ((8.0+15.0)-(12.0+24.0))*tcp;
                    let small_avail = (capsule_w-24.0) + (86.0-(capsule_w-24.0))*tcp;
                    let small_size = 30.0 + (22.0-30.0)*tcp;
                    // 大岛端点（顶栏通知槽，与 top_center 同几何）
                    let clock_w = text_w(&ui.painter().clone(), "00:00", digits(15.0));
                    let exp_cx = cx; // 内容固定布局居中于岛心
                    let exp_x = exp_cx - (EXPANDED_W-36.0)/2.0 + 74.0 + clock_w + 22.0;
                    let exp_cy = 8.0 + 11.0 + 21.0;
                    let n = ns.len() as f32;
                    let exp_avail = (n*36.0+84.0).min(220.0);
                    let x = small_x + (exp_x-small_x)*tp;
                    let cy = small_cy + (exp_cy-small_cy)*tp;
                    let avail = small_avail + (exp_avail-small_avail)*tp;
                    let max_size = small_size + (30.0-small_size)*tp;
                    ui.set_clip_rect(island);
                    self.draw_notices_at(ui, x, cy, avail, &ns, max_size);
                }
                self.suppress_notices = false;
                if let Some((kind, at, rect)) = self.dismiss_ghost {
                    let t = at.elapsed().as_secs_f32() / 0.28;
                    if t >= 1.0 { self.dismiss_ghost = None; } else {
                        ctx.request_repaint();
                        let e = 1.0 - (1.0 - t).powi(3);
                        let size = rect.width() * (1.0 - 0.7 * e);
                        let (key, b64) = match kind {
                            notify::Kind::Qq => ("notify-qq", assets::ICON_NOTIFY_QQ),
                            notify::Kind::Wechat => ("notify-wechat", assets::ICON_NOTIFY_WECHAT),
                            notify::Kind::WxWork => ("notify-wxwork", assets::ICON_NOTIFY_WXWORK),
                            notify::Kind::Dingtalk => ("notify-dingtalk", assets::ICON_NOTIFY_DINGTALK),
                            notify::Kind::Outlook => ("notify-outlook", assets::ICON_NOTIFY_OUTLOOK),
                        };
                        ui.set_opacity(1.0 - e);
                        self.draw_tex(ui, Rect::from_center_size(rect.center(), vec2(size, size)), key, b64);
                        ui.set_opacity(1.0);
                    }
                }
                // 电源通知（82/84）：展开/紧凑态也推（旧版只画在小胶囊，
                // 展开时插拔通知被吞、3.5s 后过期消失，看起来弹窗没了）
                if compact && self.power_notice.is_some() {
                    self.draw_power_notice_overlay(ui, island);
                }
                // 大岛通知已融入顶栏：时间左移+通知在顶栏空区弹出（top_center）
                if !self.s.first_run_done && self.expanded {
                    self.draw_first_run(ui, island);
                }
            });
    }
}

fn animating_check(p: f32, target: f32) -> bool { (p - target).abs() > 0.001 }

impl App {
    fn active_notices(&self) -> Vec<notify::Notice> {
        if !self.s.notify_enabled || self.s.dnd { return Vec::new(); }
        self.notices.iter().cloned().filter(|n| !self.dismissed_kinds.contains(&n.kind)).filter(|n| match n.kind {
            notify::Kind::Qq => self.s.notify_qq,
            notify::Kind::Wechat => self.s.notify_wechat,
            notify::Kind::WxWork => self.s.notify_wxwork,
            notify::Kind::Dingtalk => self.s.notify_dingtalk,
            notify::Kind::Outlook => self.s.notify_outlook,
        }).collect()
    }
    /// 左边排图标，右边「· 新消息」；图标等比缩放完整显示不截断，点图标跳转
    fn draw_notices_row(&mut self, ui: &mut egui::Ui, island: Rect, ns: &[notify::Notice]) {
        self.draw_notices_at(ui, island.min.x + 16.0, island.center().y, island.width() - 24.0, ns, if island.height() < 40.0 {22.0} else {30.0});
    }
    /// 通知行：图标+「· 新消息」，总宽约束在 avail 内，多应用自动缩图标/省略文字不溢出
    fn draw_notices_at(&mut self, ui: &mut egui::Ui, x0: f32, cy0: f32, avail: f32, ns: &[notify::Notice], max_size: f32) {
        let p = ui.painter().clone();
        let np = self.notice_p.clamp(-0.08, 1.18);
        let alpha = np.clamp(0.0, 1.0);
        let slide = -16.0 * (1.0 - alpha);
        let cy = cy0 + 6.0 * (1.0 - alpha);
        let n = ns.len().max(1) as f32;
        // 发送者名字（只名字不内容）：单应用「· 名字 · 新消息」，多应用名字并列；
        // 截断省略+布局约束：文字宽封顶，图标先保底，绝不溢出岛边界
        let raw_text = if self.s.notify_show_sender {
            let names: Vec<&str> = ns.iter().map(|n| n.sender.as_str())
                .filter(|x| !x.is_empty()).collect();
            if names.is_empty() { "· 新消息".to_string() }
            else if names.len() == 1 { format!("· {} · 新消息", names[0]) }
            else { format!("· {}", names.join("、")) }
        } else { "· 新消息".to_string() };
        let max_tw = (avail - n * 22.0 - 14.0).clamp(56.0, 280.0);
        let text = ellipsize(&p, &raw_text, bold(14.0), max_tw);
        let tw = text_w(&p, &text, bold(14.0));
        // 文字放得下才显示；图标尺寸按可用宽缩放，下限 16
        // 文字随可用宽连续淡入淡出并连续让位，禁止阈值翻转导致图标尺寸跳变/卡住
        let text_alpha = ((avail - (n * (max_size + 6.0) + 6.0)) / (tw + 8.0)).clamp(0.0, 1.0);
        let show_text = text_alpha > 0.02;
        let text_reserve = (tw + 8.0) * text_alpha;
        let size = (((avail - text_reserve) / n) - 6.0).clamp(14.0, max_size)
            * (0.55 + 0.45 * np.max(0.0));
        let mut x = x0 + slide;
        // 每图标独立平滑：多应用插入/胶囊变宽/文字让位导致的目标位置跳变，
        // 全部变成 ~120ms 滑移，不许一帧跳过去
        let now_i = Instant::now();
        let dt = self.notice_anim_at.map(|t| now_i.duration_since(t).as_secs_f32()).unwrap_or(1.0/60.0).clamp(0.0,0.05);
        self.notice_anim_at = Some(now_i);
        let k_smooth = 1.0 - (-dt*22.0).exp();
        self.notice_anim.retain(|key,_| ns.iter().any(|n| n.kind.key()==*key));
        self.notice_icon_rects.clear();
        for ntc in ns {
            let target = [x + size/2.0, cy, size, alpha];
            let cur = self.notice_anim.entry(ntc.kind.key())
                .or_insert([target[0], target[1], target[2]*0.55, 0.0]);
            // 目标大幅跳变（大岛↔小岛切换）直接贴合，防图标飞越岛面
            if (cur[0]-target[0]).abs()>140.0 || (cur[1]-target[1]).abs()>60.0 { *cur=target; }
            for i in 0..4 { cur[i] += (target[i]-cur[i])*k_smooth; }
            if (cur[0]-target[0]).abs()<0.05 { cur[0]=target[0]; }
            if (cur[2]-target[2]).abs()<0.05 { cur[2]=target[2]; }
            let (cx_i, cy_i, size_i, alpha_i) = (cur[0], cur[1], cur[2], cur[3]);
            let rect = Rect::from_center_size(pos2((cx_i*2.0).round()/2.0, (cy_i*2.0).round()/2.0), vec2(size_i, size_i));
            let (key, b64) = match ntc.kind {
                notify::Kind::Qq => ("notify-qq", assets::ICON_NOTIFY_QQ),
                notify::Kind::Wechat => ("notify-wechat", assets::ICON_NOTIFY_WECHAT),
                notify::Kind::WxWork => ("notify-wxwork", assets::ICON_NOTIFY_WXWORK),
                notify::Kind::Dingtalk => ("notify-dingtalk", assets::ICON_NOTIFY_DINGTALK),
                notify::Kind::Outlook => ("notify-outlook", assets::ICON_NOTIFY_OUTLOOK),
            };
            ui.set_opacity(alpha_i.clamp(0.0,1.0));
            self.draw_tex(ui, rect, key, b64);
            ui.set_opacity(1.0);
            self.notice_icon_rects.push(rect.expand(4.0));
            let resp = ui.interact(rect.expand(3.0), egui::Id::new(key), Sense::click());
            if resp.hovered() {
                p.rect_stroke(rect.expand(2.0), Rounding::same(8),
                    Stroke::new(1.5, Color32::from_rgba_unmultiplied(255,255,255,120)),
                    egui::StrokeKind::Outside);
            }
            if resp.clicked() { self.notice_click_at = Some(Instant::now());
                // Edward 定：QQ/微信/企微/钉钉图标点击都不打开，只留 Outlook 跳转；
                // 右键消除保留
                if ntc.kind == notify::Kind::Outlook { notify::activate_kind(ntc.kind, ntc.hwnd); } }
            if resp.secondary_clicked() {
                // 右键消除：图标缩小淡出 ghost 动画，消息清除不跳转
                self.notice_click_at = Some(Instant::now());
                if !self.dismissed_kinds.contains(&ntc.kind) { self.dismissed_kinds.push(ntc.kind); }
                self.dismiss_ghost = Some((ntc.kind, Instant::now(), rect));
                notify::clear_kind(ntc.kind);
                ui.ctx().request_repaint();
            }
            x += size + 6.0;
        }
        if show_text {
            p.text(pos2(x + 2.0, cy), Align2::LEFT_CENTER, &text,
                   bold(14.0), Color32::from_rgba_unmultiplied(255,255,255,(255.0*alpha*text_alpha) as u8));
        }
    }
    /// 最大化紧凑胶囊（第 29 条）：天气图标 + 时间
    fn draw_compact(&mut self, ui: &mut egui::Ui, island: Rect) {
        let ns = self.active_notices();
        if !ns.is_empty() { if !self.suppress_notices { self.draw_notices_row(ui, island, &ns); } return; }
        let p = ui.painter().clone();
        let d = calendar::now_local();
        let night = d.hour >= 19 || d.hour < 6;
        // 紧凑胶囊同样中英指示：天气图标弹簧淡出，中/英过冲弹出淡回
        let ime_t = self.ime_p.clamp(0.0, 1.0);
        if ime_t < 0.98 {
            ui.set_opacity(1.0 - ime_t);
            if let Some(wx) = self.weather.clone() {
                let kind = weather_kind(wx.code, night);
                if let Some(b64) = assets::weather_icon(kind) {
                    self.draw_tex(ui, Rect::from_center_size(
                        pos2(island.min.x + 22.0, island.center().y), vec2(20.0, 20.0)), kind, b64);
                }
            }
            ui.set_opacity(1.0);
        }
        if ime_t > 0.02 {
            let label = if self.ime_native.unwrap_or(true) { "中" } else { "英" };
            let pop = 1.0 + 0.25 * (ime_t * std::f32::consts::PI).sin() * (1.0 - ime_t);
            p.text(pos2(island.min.x + 22.0, island.center().y), Align2::CENTER_CENTER,
                   label, bold(14.0 * pop), with_alpha(self.accent(), ime_t));
        }
        p.text(pos2(island.center().x + 14.0, island.center().y), Align2::CENTER_CENTER,
               format!("{:02}:{:02}", d.hour, d.minute),
               digits(15.0), Color32::WHITE);
    }
    /// 胶囊自适应宽度（第 7 条）：按内容实测，夹 210..520
    fn capsule_width(&self, ctx: &egui::Context) -> f32 {
        let p = ctx.layer_painter(egui::LayerId::background());
        let d = calendar::now_local();
        let clock = format!("{:02}:{:02}", d.hour, d.minute);
        let ns = self.active_notices();
        if !ns.is_empty() {
            let label = if self.s.notify_show_sender {
                let names: Vec<&str> = ns.iter().map(|n| n.sender.as_str())
                    .filter(|x| !x.is_empty()).collect();
                if names.is_empty() { "· 新消息".to_string() }
                else if names.len() == 1 { format!("· {} · 新消息", names[0]) }
                else { format!("· {}", names.join("、")) }
            } else { "· 新消息".to_string() };
            let tw = text_w(&p, &label, bold(14.0)).min(280.0);
            return (44.0 + ns.len() as f32 * 32.0 + tw).clamp(210.0, 520.0);
        }
        let mut w = 36.0 + text_w(&p, &clock, digits(15.0));
        if let Some(warn) = self.warning_active() {
            if self.s.warning_top_priority || !self.media.playing {
                return (120.0 + text_w(&p, &warn, font(13.0))).clamp(210.0, 520.0);
            }
        }
        if let Some((notice, _)) = self.power_notice.clone() {
            return (110.0 + text_w(&p, &notice, font(14.0))).clamp(210.0, 520.0);
        }
        if self.media.playing && self.s.lyric_on_island && !self.media.lyric.is_empty() {
            w += 34.0 + text_w(&p, &self.media.lyric, font(self.s.lyric_font_size)).min(300.0);
        } else if let Some(wx) = &self.weather {
            w += 28.0 + text_w(&p, &format!("{}°C {}", wx.temp.round() as i32, wx.text), bold(13.0));
        } else {
            w += 62.0; // --°C 占位
        }
        if self.media.playing { w += 30.0; } // 音乐符预留（所有状态，别被挤掉）
        w.clamp(210.0, 520.0)
    }


    /// 电源通知浮层（展开/紧凑态）：顶部居中药丸，弹簧过冲弹出（82/84）
    fn draw_power_notice_overlay(&mut self, ui: &mut egui::Ui, island: Rect) {
        let Some((notice, at)) = self.power_notice.clone() else { return };
        let p = ui.painter().clone();
        let t = at.elapsed().as_secs_f32();
        // 弹出过冲：0->1.12->1（约 0.35s），消失前 0.3s 淡出
        let pop = if t < 0.35 {
            let x = t / 0.35;
            1.0 + 0.12 * (x * std::f32::consts::PI).sin() * (1.0 - x)
        } else { 1.0 };
        let dur = if notice.starts_with("待办") { 6.5 } else { 3.5 };
        let alpha = (t / 0.25).clamp(0.0, 1.0) * if t > dur - 0.3 { ((dur - t) / 0.3).clamp(0.0, 1.0) } else { 1.0 };
        let tw = text_w(&p, &notice, font(14.0));
        let w = (tw + 64.0) * pop;
        let rect = Rect::from_center_size(
            pos2(island.center().x, island.min.y + 24.0), vec2(w, 36.0 * pop));
        p.rect_filled(rect, Rounding::same(18),
                      Color32::from_rgba_unmultiplied(0x1A, 0x1A, 0x20, (235.0 * alpha) as u8));
        p.rect_stroke(rect, Rounding::same(18),
                      Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * alpha) as u8)),
                      egui::StrokeKind::Inside);
        if notice.starts_with("待办") {
            draw_calendar_icon(&p, pos2(rect.min.x + 22.0, rect.center().y), 18.0,
                               Color32::WHITE, self.accent());
        } else {
            let ac = self.power_ac.unwrap_or(false);
            let pct = self.power_cached().map(|(_, v)| v).unwrap_or(0);
            self.draw_battery_tex(ui, pos2(rect.min.x + 22.0, rect.center().y), 24.0, ac, pct);
        }
        p.text(pos2(rect.min.x + 40.0, rect.center().y), Align2::LEFT_CENTER, &notice,
               font(14.0), Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * alpha) as u8));
    }

    fn draw_capsule(&mut self, ui: &mut egui::Ui, island: Rect, time: f64, base_alpha: f32) {
        let p = ui.painter().clone();
        let d = calendar::now_local();
        let night = d.hour >= 19 || d.hour < 6;
        let cy = island.center().y;
        let accent = self.accent();

        // 优先级：消息通知 > 一切
        let ns = self.active_notices();
        if !ns.is_empty() {
            if !self.suppress_notices { self.draw_notices_row(ui, island, &ns); }
            return;
        }
        // 优先级：预警 > 电源通知 > 歌词 > 天气/时间（第 1/44/82 条）
        if let Some(warn) = self.warning_active() {
            if self.s.warning_top_priority || !self.media.playing {
                draw_warning(&p, pos2(island.min.x + 30.0, cy), 20.0);
                let clip = Rect::from_min_max(pos2(island.min.x + 46.0, island.min.y + 4.0),
                                              pos2(island.max.x - 16.0, island.max.y - 4.0));
                let pc = p.with_clip_rect(clip);
                let tw = text_w(&pc, &warn, font(13.0));
                let off = if tw > clip.width() {
                    -((time * 40.0) % (tw + 32.0) as f64) as f32
                } else { 0.0 };
                for k in 0..2 {
                    pc.text(pos2(clip.min.x + off + k as f32 * (tw + 32.0), cy),
                            Align2::LEFT_CENTER, &warn, font(13.0), Color32::WHITE);
                }
                return;
            }
        }
        if let Some((notice, at)) = self.power_notice.clone() {
            // 充电弹窗过渡：淡入+从左滑入+图标弹簧过冲，消失前淡出，
            // 不再无过渡直接蹦出来（胶囊宽度本身已有弹簧伸缩）
            let t = at.elapsed().as_secs_f32();
            let fin = (t / 0.28).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - fin).powi(3);
            let dur = if notice.starts_with("待办") { 6.5 } else { 3.5 };
            let fout = if t > dur - 0.3 { ((dur - t) / 0.3).clamp(0.0, 1.0) } else { 1.0 };
            let slide = -14.0 * (1.0 - ease);
            let pop = 1.0 + 0.18 * (fin * std::f32::consts::PI).sin() * (1.0 - fin);
            ui.set_opacity(base_alpha * ease * fout);
            if notice.starts_with("待办") {
                draw_calendar_icon(&p, pos2(island.min.x + 31.0 + slide, cy), 20.0 * pop,
                                   Color32::WHITE, accent);
            } else {
                let ac = self.power_ac.unwrap_or(false);
                let pct = self.power_cached().map(|(_, v)| v).unwrap_or(0);
                self.draw_battery_tex(ui, pos2(island.min.x + 31.0 + slide, cy), 26.0 * pop, ac, pct);
            }
            p.text(pos2(island.min.x + 52.0 + slide, cy), Align2::LEFT_CENTER, &notice,
                   font(14.0), Color32::WHITE);
            p.text(pos2(island.max.x - 20.0, cy), Align2::RIGHT_CENTER,
                   format!("{:02}:{:02}", d.hour, d.minute), bold(16.0), Color32::WHITE);
            ui.set_opacity(base_alpha);
            return;
        }

        let lyric_mode = self.media.playing && self.s.lyric_on_island && !self.media.lyric.is_empty();
        // 左：天气图标（歌词模式只留图标，天气文字淡出让位 第 1 条）
        let mut x = island.min.x + 18.0;
        if let Some(wx) = self.weather.clone() {
            let kind = weather_kind(wx.code, night);
            let bob = ((time * 1.6).sin() as f32) * 1.2; // 53 图标轻动画
            let ime_t = self.ime_p.clamp(0.0, 1.0);
            if ime_t < 0.98 {
                ui.set_opacity(base_alpha * (1.0 - ime_t));
                if let Some(b64) = assets::weather_icon(kind) {
                    self.draw_tex(ui, Rect::from_center_size(pos2(x + 11.0, cy + bob), vec2(22.0, 22.0)), kind, b64);
                } else {
                    draw_weather_icon(&p, pos2(x + 11.0, cy), 22.0, wx.code, time, night);
                }
                ui.set_opacity(base_alpha);
            }
            if ime_t > 0.02 {
                let label = if self.ime_native.unwrap_or(true) { "中" } else { "英" };
                let pop = 1.0 + 0.25 * (ime_t * std::f32::consts::PI).sin() * (1.0 - ime_t);
                p.text(pos2(x + 11.0, cy), Align2::CENTER_CENTER, label,
                       bold(15.0 * pop), with_alpha(accent, ime_t));
            }
            x += 28.0;
            if !lyric_mode {
                let t = format!("{}°C {}", wx.temp.round() as i32, wx.text);
                p.text(pos2(x, cy), Align2::LEFT_CENTER, &t, bold(13.0), Color32::WHITE);
                x += text_w(&p, &t, bold(13.0)) + 14.0;
            }
        } else {
            p.text(pos2(x, cy), Align2::LEFT_CENTER, "--°C", bold(13.0), Color32::WHITE);
            x += 44.0;
        }
        // 中：时间（等宽数字不抖，第 12 条）
        let clock = format!("{:02}:{:02}", d.hour, d.minute);
        let clock_w = text_w(&p, &clock, digits(15.0));
        // 防重叠（第 1 条）：时间在天气段与音乐符之间的剩余空间居中，
        // 天气文字再长也不许压到时间上（旧版死居中必重叠）
        let clock_x = if lyric_mode {
            x + clock_w / 2.0
        } else {
            let right_bound = island.max.x - if self.media.playing { 42.0 } else { 18.0 };
            ((x + right_bound) / 2.0).max(x + clock_w / 2.0 + 8.0)
        };
        p.text(pos2(clock_x, cy), Align2::CENTER_CENTER, &clock, digits(15.0), Color32::WHITE);

        if lyric_mode {
            // 歌词基线与时间对齐（第 89 条）：同字号行高、左对齐滚动区
            let lx = clock_x + clock_w / 2.0 + 14.0;
            let clip = Rect::from_min_max(pos2(lx, island.min.y + 6.0),
                                          pos2(island.max.x - 34.0, island.max.y - 6.0));
            let pc = p.with_clip_rect(clip);
            let lw = text_w(&pc, &self.media.lyric, font((self.s.lyric_font_size - 1.0).max(11.0)));
            let avail = clip.width();
            // 歌词滚动按本行时长适配（第 45 条）：首停 0.8s，唱完前滚完，切句重置
            let off = if lw > avail {
                let span = (self.media.lyric_next - self.media.lyric_start).max(1.0);
                let elapsed = (self.media.position_secs - self.media.lyric_start - 0.8).max(0.0);
                let prog = (elapsed / (span - 0.8).max(0.5)).clamp(0.0, 1.0) as f32;
                -(lw - avail) * prog
            } else { 0.0 };
            pc.text(pos2(lx + off, cy), Align2::LEFT_CENTER,
                    &self.media.lyric, font((self.s.lyric_font_size - 1.0).max(11.0)),
                    self.album_accent.unwrap_or(Color32::from_rgb(0x7D, 0xD3, 0xFC)));
        }
        // 右：音乐符脉冲（播放时，C# MusicNoteText ♪ 17px accent 色脉冲；
        // 最后画保证不被歌词盖住，右距留够不贴边截断）
        if self.media.playing {
            // 脉冲（C# MusicNoteText：650ms AutoReverse SineEase 透明度 0.45↔1）；
            // 尺寸同步呼吸 17↔20px，满帧正弦
            let ph = ((time / 0.65) % 2.0) as f32;
            let tri = if ph < 1.0 { ph } else { 2.0 - ph };
            let ease = 0.5 - 0.5 * (tri * std::f32::consts::PI).cos();
            draw_note(&p, pos2(island.max.x - 23.0, cy), 17.0 + 3.0 * ease,
                      with_alpha(accent, 0.45 + 0.55 * ease));
        }
    }

    fn draw_battery_tex(&mut self, ui: &egui::Ui, center: Pos2, size: f32, charging: bool, pct: u8) {
        // 拔插电源弹簧交叉淡入+缩放（batt_p: 1=充电图 0=电量图），不许硬切
        let target = if charging {1.0} else {0.0};
        if !self.batt_init { self.batt_p = target; self.batt_init = true; }
        let now = Instant::now();
        let dt = self.batt_last.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(0.0);
        self.batt_last = Some(now); // 必须无条件更新，否则首次 None 时 dt 恒 0、弹簧永不启动、图标冻住
        if dt > 0.001 {
            // 软弹簧（k=210, ζ≈0.72）：拔插过渡约 0.45s 带一点过冲，不硬不拖
            let mut rem = dt.clamp(0.0005, 1.0/30.0);
            while rem > 0.0 { let h = rem.min(1.0/480.0);
                let f = 210.0*(target-self.batt_p) - 20.9*self.batt_v;
                self.batt_v += f*h; self.batt_p += self.batt_v*h; rem -= h; }
            if (self.batt_p-target).abs()<0.002 && self.batt_v.abs()<0.03 {
                self.batt_p=target; self.batt_v=0.0;
            }
        }
        if self.batt_p != target { ui.ctx().request_repaint(); }
        // 顺序交叉：旧图标先缩淡（t<0.5 退场），新图标后胀入（t>0.35 进场），
        // 中段不再两图同亮叠成一团；整体轻抬 2.5px 像被弹簧托起
        let t = self.batt_p.clamp(0.0, 1.0);
        let ss = |x: f32| { let x=x.clamp(0.0,1.0); x*x*(3.0-2.0*x) };
        let lift = -2.5 * (t*std::f32::consts::PI).sin();
        let pop = 1.0 + 0.06 * (t*std::f32::consts::PI).sin();
        let c = center + vec2(0.0, lift);
        let uv = Rect::from_min_max(pos2(0.0,0.0), pos2(1.0,1.0));
        let batt_alpha = 1.0 - ss((t-0.05)/0.45);
        if batt_alpha > 0.003 {
            let sc = (1.0 - 0.18*ss(t/0.6)) * pop;
            let rect = Rect::from_center_size(c, vec2(size*sc, size*sc));
            let idx = (pct.clamp(1, 100) - 1) as usize;
            if let Some(id)=self.texture(ui.ctx(), &format!("battery-{}", pct.clamp(1,100)), assets::BATTERY[idx]) {
                ui.painter().image(id, rect, uv,
                    Color32::from_rgba_unmultiplied(255,255,255,(batt_alpha*255.0) as u8));
            }
        }
        let chg_alpha = ss((t-0.35)/0.5);
        if chg_alpha > 0.003 {
            // 过冲段（p>1）额外胀一点，落稳回 1
            let sc = (0.78 + 0.22*ss((t-0.3)/0.7) + 0.10*(self.batt_p-1.0).max(0.0)) * pop;
            let rect = Rect::from_center_size(c, vec2(size*sc, size*sc));
            if let Some(id)=self.texture(ui.ctx(), "battery-charging", assets::BATTERY_CHARGING) {
                ui.painter().image(id, rect, uv,
                    Color32::from_rgba_unmultiplied(255,255,255,(chg_alpha*255.0) as u8));
            }
        }
    }
    fn draw_expanded(&mut self, ui: &mut egui::Ui, content: Rect, time: f64, base_alpha: f32) {
        // 页面切换反馈：280ms 淡入 + 按方向横移（进子页右滑入、返回左滑回）
        let (mut content, mut alpha) = (content, base_alpha);
        if let Some(at) = self.page_anim_at {
            let t = (at.elapsed().as_secs_f32() / 0.28).clamp(0.0, 1.0);
            if t >= 1.0 { self.page_anim_at = None; }
            let ease = 1.0 - (1.0 - t).powi(3);
            alpha = base_alpha * (0.25 + 0.75 * ease);
            content = content.translate(vec2(self.page_dir * 20.0 * (1.0 - ease),
                                             5.0 * (1.0 - ease)));
            ui.ctx().request_repaint();
        }
        ui.set_opacity(alpha);
        match self.page {
            Page::Main => self.page_main(ui, content, time),
            Page::Weather => self.page_weather(ui, content, time),
            Page::Resource => self.page_resource(ui, content),
            Page::Settings => self.page_settings(ui, content),
            Page::Calendar => self.page_calendar(ui, content, time),
        }
        ui.set_opacity(base_alpha);
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, content: Rect, time: f64, back: bool) {
        let p = ui.painter().clone();
        let d = calendar::now_local();
        let night = d.hour >= 19 || d.hour < 6;
        let cy = content.min.y + 21.0;
        if back {
            let r = Rect::from_center_size(pos2(content.min.x + 9.0, cy), vec2(34.0, 34.0));
            let resp = ui.interact(r, egui::Id::new("back"), Sense::click());
            if resp.hovered() {
                p.circle_filled(r.center(), 17.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36));
            }
            p.text(r.center(), Align2::CENTER_CENTER, "\u{E72B}",
                   FontId::new(14.0, egui::FontFamily::Name("mdl2".into())),
                   if resp.hovered() { Color32::WHITE }
                   else { Color32::from_rgba_unmultiplied(255, 255, 255, 153) });
            if resp.clicked() { self.goto_page(Page::Main); }
            self.top_center(ui, content, cy, &d);
        } else {
            if let Some(wx) = self.weather.clone() {
                let kind = weather_kind(wx.code, night);
                let bob = ((time * 1.6).sin() as f32) * 1.2;
                if let Some(b64) = assets::weather_icon(kind) {
                    self.draw_tex(ui, Rect::from_center_size(pos2(content.min.x + 11.0, cy + bob), vec2(22.0, 22.0)), kind, b64);
                }
                p.text(pos2(content.min.x + 28.0, cy), Align2::LEFT_CENTER,
                       format!("{}°C", wx.temp.round() as i32),
                       bold(13.0), Color32::WHITE);
            }
            self.top_center(ui, content, cy, &d);
        }
        // 右：日期/农历/星期/节日 + 电量（只在大岛，第 77/80 条）
        let mut rx = content.max.x;
        if self.s.show_battery {
            if let Some((ac, pct)) = self.power_cached() {
                self.draw_battery_tex(ui, pos2(rx - 20.0, cy), 40.0, ac, pct);
                rx -= 50.0;
            }
        }
        if self.s.show_date_info {
            let fest = calendar::festival_text(&d);
            let line1 = format!("{}月{}日 {}{}", d.month, d.day, calendar::WEEK[d.weekday],
                                if fest.is_empty() { String::new() } else { format!(" · {fest}") });
            let line2 = format!("农历{}", calendar::lunar_text(&d));
            p.text(pos2(rx, cy - 8.0), Align2::RIGHT_CENTER, line1, font(12.0), Color32::WHITE);
            p.text(pos2(rx, cy + 9.0), Align2::RIGHT_CENTER, line2, font(11.0),
                   Color32::from_rgb(0xAA, 0xB4, 0xC4));
        }
    }

    fn top_center(&mut self, ui: &mut egui::Ui, content: Rect, cy: f32, d: &calendar::DateTime) {
        let p = ui.painter().clone();
        let clock = format!("{:02}:{:02}", d.hour, d.minute);
        let clock_w = text_w(&p, &clock, digits(15.0));
        // 大岛通知：有消息时时间弹簧左移，通知在顶栏空区（时间右侧）弹簧弹出；
        // 消失时时间弹簧滑回、通知淡出缩回，一切同 notice_p 弹簧连续
        let ns = self.active_notices();
        let show_ns = if !ns.is_empty() { ns.clone() } else { self.last_notices.clone() };
        if !show_ns.is_empty() && self.notice_p > 0.02 {
            let n = show_ns.len() as f32;
            // Edward: 还是太挤，时间直接挪到天气右边，通知区独占中间空区宽裕不挤
            let e = self.notice_p.clamp(0.0, 1.0);
            let ease = e * e * (3.0 - 2.0 * e);
            // 天气区约 min.x..+62（图标+温度），时间左缘落在 +74
            let time_target_cx = content.min.x + 74.0 + clock_w / 2.0;
            let time_cx = content.center().x + (time_target_cx - content.center().x) * ease;
            let gap = 22.0;
            // 通知可用宽：时间右侧到日期/电量区（约右留 200）之间
            let avail = (content.max.x - 200.0 - (time_target_cx + clock_w / 2.0 + gap)).max(90.0);
            let notice_w = (n * 36.0 + 84.0).min(avail);
            p.text(pos2(time_cx, cy), Align2::CENTER_CENTER, &clock, digits(15.0), Color32::WHITE);
            let nx = time_cx + clock_w / 2.0 + gap;
            if !self.suppress_notices { self.draw_notices_at(ui, nx, cy, notice_w, &show_ns, 30.0); }
            return;
        }
        if let Some((notice, at)) = self.power_notice.clone() {
            let t = at.elapsed().as_secs_f32();
            let alpha = (t / 0.25).clamp(0.0, 1.0) * if t > 3.2 { ((3.5 - t) / 0.3).clamp(0.0, 1.0) } else { 1.0 };
            let pop = if t < 0.35 {
                let x = t / 0.35;
                1.0 + 0.12 * (x * std::f32::consts::PI).sin() * (1.0 - x)
            } else { 1.0 };
            let tw = text_w(&p, &notice, font(14.0));
            let cx = content.center().x;
            ui.set_opacity(alpha);
            let ac = self.power_ac.unwrap_or(false);
            let pct = self.power_cached().map(|(_, v)| v).unwrap_or(0);
            self.draw_battery_tex(ui, pos2(cx - tw / 2.0 - 16.0, cy), 26.0 * pop, ac, pct);
            p.text(pos2(cx - tw / 2.0 + 2.0, cy), Align2::LEFT_CENTER, &notice,
                   font(14.0), Color32::WHITE);
            ui.set_opacity(1.0);
        } else {
            p.text(pos2(content.center().x, cy), Align2::CENTER_CENTER,
                   clock, digits(15.0), Color32::WHITE);
        }
    }

    fn page_main(&mut self, ui: &mut egui::Ui, content: Rect, time: f64) {
        self.top_bar(ui, content, time, false);
        let p = ui.painter().clone();
        let accent = self.accent();
        let mut y = content.min.y + 60.0;

        // 播放器一行（有音乐才显示，第 4 条）
        let has_player = self.media.has_session && !self.media.title.is_empty();
        if has_player || self.player_p > 0.02 {
            // 消失动画：清掉音乐软件后用幽灵行淡出，高度/卡片随 player_p 滑移
            let mut pm: media::MediaInfo = if has_player { self.media.clone() }
                else if let Some(g) = &self.last_player { g.clone() } else { self.media.clone() };
            pm.cover = Vec::new(); // 封面走纹理缓存，克隆不带字节防每帧拷贝
            ui.set_opacity(self.player_p.clamp(0.0,1.0));
            let row = Rect::from_min_size(pos2(content.min.x + 4.0, y), vec2(content.width() - 8.0, 64.0));
            let cover = Rect::from_min_size(row.min, vec2(64.0, 64.0));
            p.rect_filled(cover, Rounding::same(12), Color32::from_rgba_unmultiplied(255, 255, 255, 46));
            if has_player && !self.media.cover.is_empty() {
                let key = format!("cover-{}", self.cover_hash);
                if self.textures.contains_key(&key) {
                    self.draw_tex(ui, cover, &key, "");
                } else if let Ok(img) = image::load_from_memory(&self.media.cover) {
                    // 内存泄漏根治：旧封面纹理全删（旧版每首歌留一张全尺寸纹理永不释放），
                    // 新封面封顶 160px（显示 64px，2.5 倍足够清晰）
                    self.textures.retain(|k,_| !k.starts_with("cover-"));
                    let rgba = img.thumbnail(128,128).to_rgba8();
                    let (iw, ih) = rgba.dimensions();
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [iw as usize, ih as usize], rgba.as_raw());
                    let tex = ui.ctx().load_texture(key.clone(), color, egui::TextureOptions::LINEAR);
                    let id = tex.id();
                    self.textures.insert(key, tex);
                    p.image(id, cover, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            } else {
                draw_note(&p, cover.center(), 30.0, accent);
            }
            // 应用徽标（真实图标，C# AppBadge 22px 右下 -5 偏移）
            let badge = if pm.app.to_lowercase().contains("qqmusic") {
                Some(("badge-qq", assets::ICON_QQMUSIC))
            } else if pm.app.to_lowercase().contains("cloudmusic")
                || pm.app.to_lowercase().contains("netease") {
                Some(("badge-netease", assets::ICON_NETEASE))
            } else if pm.app.to_lowercase().contains("kugou") {
                Some(("badge-kugou", assets::ICON_KUGOU))
            } else { None };
            if let Some((k, b64)) = badge {
                self.draw_tex(ui, Rect::from_center_size(
                    pos2(cover.max.x - 6.0, cover.max.y - 6.0), vec2(22.0, 22.0)), k, b64);
            }
            let tx = cover.max.x + 14.0;
            // 控制区总宽 220（C# 列 48/48/48/62+边距），三行共用右界不侵入按钮
            let text_right = (row.max.x - 220.0).max(tx);
            let avail = text_right - tx;
            // 歌名跑马灯：切歌/展开重置相位、首停 0.8s（旧版用全局时钟，
            // 打开瞬间歌名头已滚出左界，看起来左截断；对齐 C# SetMarqueeText）
            let tkey = format!("{}|{}", pm.title, pm.artist);
            if self.title_key != tkey {
                self.title_key = tkey;
                self.title_since = time;
            }
            let title_clip = Rect::from_min_max(pos2(tx, row.min.y), pos2(text_right, row.min.y + 24.0));
            let pc = p.with_clip_rect(title_clip);
            let tw = text_w(&pc, &pm.title, bold(17.0));
            let off = if tw > avail && avail > 24.0 {
                let cycle = 0.8 + (tw + 32.0) as f64 / 40.0;
                let phase = (time - self.title_since).max(0.0) % cycle;
                if phase < 0.8 { 0.0 }
                else { -(((phase - 0.8) * 40.0) as f32).min(tw + 32.0) }
            } else { 0.0 };
            if avail > 24.0 {
                for k in 0..if tw > avail { 2 } else { 1 } {
                    pc.text(pos2(tx + off + k as f32 * (tw + 32.0), row.min.y + 12.0),
                            Align2::LEFT_CENTER, &pm.title, bold(17.0), Color32::WHITE);
                }
            }
            // 歌手 clip+省略号（C# CharacterEllipsis；旧版未裁剪压到控制按钮）
            let artist_clip = Rect::from_min_max(
                pos2(tx, row.min.y + 24.0), pos2(text_right, row.min.y + 42.0));
            let apc = p.with_clip_rect(artist_clip);
            let artist = ellipsize(&apc, &pm.artist, font(12.0), avail);
            apc.text(pos2(tx, row.min.y + 33.0), Align2::LEFT_CENTER, artist,
                     font(12.0), Color32::from_rgba_unmultiplied(255, 255, 255, 153));
            // 歌词行：有歌词显示歌词；确认无歌词才显示纯音乐文案（只在展开页，
            // 不进胶囊）；加载中空白（对齐 C#）
            let lyric = if !pm.lyric.is_empty() {
                pm.lyric.clone()
            } else if pm.lyric_no_lyrics {
                "纯音乐 / 暂无歌词".to_string()
            } else { String::new() };
            let lclip = Rect::from_min_max(pos2(tx, row.min.y + 42.0),
                                           pos2(text_right, row.min.y + 64.0));
            let lpc = p.with_clip_rect(lclip);
            let lw2 = text_w(&lpc, &lyric, font(self.s.lyric_font_size));
            let loff = if lw2 > lclip.width() && !pm.lyric.is_empty() {
                let span = (pm.lyric_next - pm.lyric_start).max(1.0);
                let elapsed = (pm.position_secs - pm.lyric_start - 0.8).max(0.0);
                let prog = (elapsed / (span - 0.8).max(0.5)).clamp(0.0, 1.0) as f32;
                -(lw2 - lclip.width()) * prog
            } else { 0.0 };
            lpc.text(pos2(tx + loff, row.min.y + 53.0), Align2::LEFT_CENTER, lyric,
                   font(self.s.lyric_font_size),
                   self.album_accent.unwrap_or(Color32::from_rgb(0x7D, 0xD3, 0xFC)));
            // 控制键：上一首/播放暂停/下一首/词（52 列宽，第 2/3/28 条对齐）
            let kinds = ["prev", if pm.playing { "pause" } else { "play" }, "next"];
            for i in 0..3 {
                let c = pos2(row.max.x - 186.0 + i as f32 * 48.0, row.center().y);
                let r = Rect::from_center_size(c, vec2(48.0, 48.0));
                let resp = ui.interact(r, egui::Id::new(("ctl", i)), Sense::click());
                let scale = if resp.is_pointer_button_down_on() { 0.88 } else { 1.0 };
                draw_control(&p, c, kinds[i], scale);
                if resp.clicked() { media::control_selected(kinds[i], &self.s.selected_music_app); }
            }
            // 词按钮：开=实心药丸+圆点，关=描边幽灵（第 62/67 条）
            let pill = Rect::from_center_size(pos2(row.max.x - 35.0, row.center().y), vec2(56.0, 34.0));
            let resp = ui.interact(pill, egui::Id::new("lyric-toggle"), Sense::click());
            if self.s.lyric_on_island {
                p.rect_filled(pill, Rounding::same((17.0) as u8), accent);
                p.circle_filled(pos2(pill.min.x + 13.0, pill.center().y), 3.0, Color32::WHITE);
                p.text(pill.center() + vec2(5.0, 0.0), Align2::CENTER_CENTER, "词",
                       bold(16.0), Color32::from_rgb(0x10, 0x14, 0x10));
            } else {
                p.rect_stroke(pill, Rounding::same((17.0) as u8),
                              Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 90)), egui::StrokeKind::Inside);
                p.text(pill.center(), Align2::CENTER_CENTER, "词", font(16.0),
                       Color32::from_rgb(0x8A, 0x94, 0xA6));
            }
            if resp.clicked() {
                self.s.lyric_on_island = !self.s.lyric_on_island;
                self.s.save();
            }
            y += 64.0 * self.player_p.clamp(0.0,1.0);
            // 多音乐选择器（第 4 条）：多个音乐 App 时出 chips，点选锁定
            if pm.sessions.len() > 1 {
                let mut cx = content.min.x + 4.0;
                for (app_id, playing) in pm.sessions.clone() {
                    let label = format!("{}{}", media::friendly_app(&app_id),
                                        if playing { " ♪" } else { "" });
                    let label = label.replace('♪', "·播放中");
                    let wchip = text_w(&p, &label, font(11.0)) + 24.0;
                    let r = Rect::from_min_size(pos2(cx, y + 4.0), vec2(wchip, 24.0));
                    let resp = ui.interact(r, egui::Id::new(("music-sel", &app_id)), Sense::click());
                    let selected = self.s.selected_music_app == app_id
                        || (self.s.selected_music_app.is_empty() && app_id == pm.app);
                    p.rect_filled(r, Rounding::same(12),
                        if selected { with_alpha(accent, 0.4) }
                        else { Color32::from_rgba_unmultiplied(255, 255, 255, 26) });
                    p.text(r.center(), Align2::CENTER_CENTER, label, font(11.0), Color32::WHITE);
                    if resp.clicked() {
                        self.s.selected_music_app = app_id.clone();
                        *self.selected_music.lock().unwrap() =
                            if self.s.music_selector_lock { app_id } else { String::new() };
                        self.s.save();
                    }
                    cx += wchip + 8.0;
                }
                y += 30.0 * self.player_p.clamp(0.0,1.0);
            }
            ui.set_opacity(1.0);
        }

        // 天气 / 资源卡片（C# Card: #1AFFFFFF r14 padding12,7; Label11 Value13）
        y += 10.0;
        let card_w = (content.width() - 8.0 - 9.0) / 2.0;
        let weather_body = self.weather.as_ref()
            .map(|w| format!("{} {:.0}°C {}", w.city, w.temp, w.text))
            .unwrap_or_else(|| "天气暂时获取不到".into());
        let weather_sub = self.weather.as_ref()
            .map(|w| format!("体感 {:.0}°C · 湿度 {:.0}%", w.feels, w.humidity))
            .unwrap_or_else(|| "检查网络后自动重试".into());
        let cards = [
            (Page::Weather, "天气 ›", weather_body, weather_sub),
            (Page::Resource, "资源占用 ›", format!("CPU {:.0}%", self.cpu_pct),
             format!("内存 {} ({:.0}%)", self.mem_text, self.mem_pct)),
        ];
        for (i, (page, title, body, sub)) in cards.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(content.min.x + 4.0 + i as f32 * (card_w + 9.0), y), vec2(card_w, 56.0));
            let resp = ui.interact(r, egui::Id::new(("card", i)), Sense::click());
            let bg = if resp.hovered() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 46)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 26)
            };
            p.rect_filled(r, Rounding::same(14), bg);
            let muted = Color32::from_rgba_unmultiplied(255, 255, 255, 153);
            p.text(r.min + vec2(12.0, 13.0), Align2::LEFT_CENTER, *title, font(11.0), muted);
            p.text(r.min + vec2(12.0, 31.0), Align2::LEFT_CENTER, body, bold(13.0), Color32::WHITE);
            p.text(r.min + vec2(12.0, 47.0), Align2::LEFT_CENTER, sub, font(11.0), muted);
            if resp.clicked() { self.goto_page(*page); }
        }
        y += 56.0;

        // 音量 / 亮度双列滑杆（C# Label + 自定义滑杆）
        y += 12.0;
        let labels = ["音量", "亮度"];
        for i in 0..2 {
            let x = content.min.x + 6.0 + i as f32 * (card_w + 9.0);
            let muted = Color32::from_rgba_unmultiplied(255, 255, 255, 153);
            p.text(pos2(x, y + 6.0), Align2::LEFT_CENTER, labels[i], font(11.0), muted);
            let val = if i == 0 { &mut self.s.volume } else { &mut self.s.brightness };
            let label_pct = if i == 1 && !self.brightness_known {
                "--%".to_string()
            } else { format!("{}%", (*val * 100.0) as i32) };
            p.text(pos2(x + card_w - 4.0, y + 6.0), Align2::RIGHT_CENTER,
                   label_pct, digits(11.0), muted);
            let rect = Rect::from_min_size(pos2(x, y + 14.0), vec2(card_w - 4.0, 22.0));
            if draw_slider(ui, rect, val, 0.0..=1.0, accent, labels[i]) {
                // 真实系统控制（第 5/17 条）
                if i == 0 { system::volume_set(*val); }
                else { self.brightness_set_at = Some(Instant::now()); let _ = self.bright_set_tx.send(*val); }
                self.s.save();
            }
        }
        y += 38.0;

        // 底部个性签名 / 自动问候（第 22/41/52 条）
        let greeting = if !self.s.greeting_text.trim().is_empty() {
            self.s.greeting_text.clone()
        } else {
            auto_greeting(&calendar::now_local(), self.weather.as_ref())
        };
        // 底部功能行（从左往右）：首个日历，左下角；问候右移让位
        {
            let cal_c = pos2(content.min.x + 20.0, content.max.y - 20.0);
            let r = Rect::from_center_size(cal_c, vec2(32.0, 32.0));
            let resp = ui.interact(r, egui::Id::new("cal_icon"), Sense::click());
            let hover = resp.hovered();
            let sc = if hover { 1.12 } else { 1.0 };
            if hover { ui.ctx().request_repaint(); }
            let col = if hover { Color32::WHITE } else { Color32::from_rgba_unmultiplied(255,255,255,180) };
            draw_calendar_icon(&p, cal_c, 19.0 * sc, col, accent);
            // 今日有未完成待办：小红点
            let today = { let d = calendar::now_local(); format!("{}-{}-{}", d.year, d.month, d.day) };
            if self.s.todos.iter().any(|t| t.date == today && !t.done) {
                p.circle_filled(cal_c + vec2(9.0, -9.0), 3.5, Color32::from_rgb(0xF8, 0x71, 0x71));
            }
            if resp.clicked() {
                let d = calendar::now_local();
                self.cal_year = d.year; self.cal_month = d.month;
                self.cal_sel = (d.year, d.month, d.day);
                self.goto_page(Page::Calendar);
            }
        }
        p.text(pos2(content.min.x + 44.0, y + 14.0), Align2::LEFT_CENTER, greeting,
               font(12.0), accent);

        // 设置齿轮只在大岛主页右下（第 24 条过渡不与音符重叠：展开态才画）
        let gear_c = pos2(content.max.x - 24.0, content.max.y - 20.0); // 98 内缩不贴岛边
        let r = Rect::from_center_size(gear_c, vec2(32.0, 32.0));
        let resp = ui.interact(r, egui::Id::new("gear"), Sense::click());
        // 98: C# 原版无灰圆底，悬停只亮图标本身（旧版灰圆贴边重叠难看）
        let gear_col = if resp.hovered() { Color32::WHITE }
            else { Color32::from_rgba_unmultiplied(255, 255, 255, 153) };
        p.text(gear_c, Align2::CENTER_CENTER, "\u{E713}",
               FontId::new(15.0, egui::FontFamily::Name("mdl2".into())), gear_col);
        if resp.clicked() { self.goto_page(Page::Settings); }
        // 免打扰月亮：齿轮左边，开实心关空心，弹簧填充+缩放动画
        {
            let target = if self.s.dnd {1.0} else {0.0};
            let now = Instant::now();
            let dt = self.dnd_last.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(0.016).clamp(0.0005, 1.0/30.0);
            self.dnd_last = Some(now);
            let mut rem = dt;
            while rem > 0.0 { let h = rem.min(1.0/480.0);
                let f = 320.0*(target-self.dnd_p) - 26.0*self.dnd_v;
                self.dnd_v += f*h; self.dnd_p += self.dnd_v*h; rem -= h; }
            if (self.dnd_p-target).abs()<0.002 && self.dnd_v.abs()<0.03 { self.dnd_p=target; self.dnd_v=0.0; }
            if self.dnd_p != target { ui.ctx().request_repaint(); }
            let moon_c = pos2(content.max.x - 56.0, content.max.y - 20.0);
            let mr = Rect::from_center_size(moon_c, vec2(32.0,32.0));
            let mresp = ui.interact(mr, egui::Id::new("dnd_moon"), Sense::click());
            let t = self.dnd_p.clamp(0.0,1.15);
            let scale = 1.0 + 0.18*(t*(1.0-t.clamp(0.0,1.0))*4.0).clamp(0.0,1.0) + if mresp.hovered(){0.08}else{0.0};
            let r_out = 8.0*scale;
            let base_col = if mresp.hovered()||self.s.dnd { Color32::WHITE }
                else { Color32::from_rgba_unmultiplied(255,255,255,153) };
            // Phosphor moon：开=fill 实心，关=regular 空心，dnd_p 弹簧交叉淡入+缩放
            let moon_rect = Rect::from_center_size(moon_c, vec2(19.0*scale, 19.0*scale));
            let base_a = if mresp.hovered()||self.s.dnd {1.0} else {0.6};
            ui.set_opacity(base_a * (1.0 - t.clamp(0.0,1.0)));
            self.draw_tex(ui, moon_rect, "moon-regular", assets::ICON_MOON_REGULAR);
            ui.set_opacity(base_a * t.clamp(0.0,1.0));
            self.draw_tex(ui, moon_rect, "moon-fill", assets::ICON_MOON_FILL);
            ui.set_opacity(1.0);
            let _ = (r_out, base_col);
            if mresp.clicked() { self.s.dnd = !self.s.dnd; self.s.save(); ui.ctx().request_repaint(); }
        }


        self.update_resources();
    }


    /// 日历页：左待办右日历，全岛显示；风格同岛（圆角/强调色/弹簧页动画）
    fn page_calendar(&mut self, ui: &mut egui::Ui, content: Rect, time: f64) {
        self.top_bar(ui, content, time, true);
        let accent = self.accent();
        let p = ui.painter().clone();
        let today = calendar::now_local();
        let (sy, sm, sd) = self.cal_sel;
        let sel_date = format!("{sy}-{sm}-{sd}");
        let muted = Color32::from_rgba_unmultiplied(255, 255, 255, 153);
        let card = Color32::from_rgba_unmultiplied(255, 255, 255, 22);

        // ---------- 左：待办 ----------
        let left = Rect::from_min_max(pos2(content.min.x + 4.0, content.min.y + 56.0),
                                      pos2(content.min.x + 196.0, content.max.y - 4.0));
        p.rect_filled(left, Rounding::same(16), card);
        let lx = left.min.x + 14.0;
        p.text(pos2(lx, left.min.y + 20.0), Align2::LEFT_CENTER,
               format!("{sm}月{sd}日 {}", calendar::WEEK[calendar::weekday_of(sy, sm, sd)]),
               bold(15.0), Color32::WHITE);
        let sub = {
            let fest = calendar::festival_text(&calendar::DateTime{
                year: sy, month: sm, day: sd, hour: 0, minute: 0, second: 0, weekday: 0});
            if fest.is_empty() { format!("农历{}", calendar::lunar_ymd(sy, sm, sd)) }
            else { format!("农历{} · {fest}", calendar::lunar_ymd(sy, sm, sd)) }
        };
        p.text(pos2(lx, left.min.y + 40.0), Align2::LEFT_CENTER, sub, font(11.0), muted);

        // 待办列表（选中日）
        let mut idxs: Vec<usize> = self.s.todos.iter().enumerate()
            .filter(|(_, t)| t.date == sel_date).map(|(i, _)| i).collect();
        idxs.sort_by_key(|&i| (self.s.todos[i].done, self.s.todos[i].time.clone()));
        let list_top = left.min.y + 58.0;
        let list_bot = left.max.y - 92.0;
        if idxs.is_empty() {
            p.text(pos2(left.center().x, (list_top + list_bot) / 2.0), Align2::CENTER_CENTER,
                   "这天还没有待办", font(12.0), muted);
        }
        let mut changed = false;
        let mut delete: Option<usize> = None;
        for (row, &i) in idxs.iter().enumerate() {
            let y = list_top + row as f32 * 34.0;
            if y + 30.0 > list_bot { break; }
            let r = Rect::from_min_max(pos2(left.min.x + 8.0, y), pos2(left.max.x - 8.0, y + 30.0));
            let resp = ui.interact(r, egui::Id::new(("todo_row", i)), Sense::click());
            if resp.hovered() {
                p.rect_filled(r, Rounding::same(10),
                              Color32::from_rgba_unmultiplied(255, 255, 255, 26));
            }
            let done = self.s.todos[i].done;
            // 勾选圆：完成=强调色实心+白勾，未完成=空心圈
            let cc = pos2(r.min.x + 13.0, r.center().y);
            if done {
                p.circle_filled(cc, 8.0, accent);
                p.line_segment([cc + vec2(-3.5, 0.0), cc + vec2(-1.0, 2.8)],
                               Stroke::new(1.8, Color32::WHITE));
                p.line_segment([cc + vec2(-1.0, 2.8), cc + vec2(3.8, -2.8)],
                               Stroke::new(1.8, Color32::WHITE));
            } else {
                p.circle_stroke(cc, 8.0, Stroke::new(1.6, muted));
            }
            let text_col = if done { muted } else { Color32::WHITE };
            let label = if self.s.todos[i].time.is_empty() {
                self.s.todos[i].text.clone()
            } else {
                format!("{} {}", self.s.todos[i].time, self.s.todos[i].text)
            };
            let clip = Rect::from_min_max(pos2(r.min.x + 28.0, r.min.y),
                                          pos2(r.max.x - 24.0, r.max.y));
            p.with_clip_rect(clip).text(pos2(r.min.x + 28.0, r.center().y),
                Align2::LEFT_CENTER, &label, font(12.5), text_col);
            if done {
                let tw = text_w(&p, &label, font(12.5)).min(clip.width());
                p.line_segment([pos2(r.min.x + 28.0, r.center().y),
                                pos2(r.min.x + 28.0 + tw, r.center().y)],
                               Stroke::new(1.2, muted));
            }
            // 删除 ×（悬停显）
            let del_r = Rect::from_center_size(pos2(r.max.x - 12.0, r.center().y), vec2(20.0, 20.0));
            let dresp = ui.interact(del_r, egui::Id::new(("todo_del", i)), Sense::click());
            if resp.hovered() || dresp.hovered() {
                p.text(del_r.center(), Align2::CENTER_CENTER, "×", font(15.0),
                       if dresp.hovered() { Color32::WHITE } else { muted });
            }
            if dresp.clicked() { delete = Some(i); }
            else if resp.clicked() {
                self.s.todos[i].done = !done;
                if !self.s.todos[i].done { self.s.todos[i].reminded = false; }
                changed = true;
            }
        }
        if let Some(i) = delete { self.s.todos.remove(i); changed = true; }

        // 添加区：圆角输入（无方框）+ 时间 + 添加按钮
        let area = Rect::from_min_max(pos2(left.min.x + 10.0, left.max.y - 86.0),
                                      pos2(left.max.x - 10.0, left.max.y - 10.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        style_child(&mut child, accent);
        let r1 = child.add(egui::TextEdit::singleline(&mut self.todo_input)
            .hint_text("添加待办…").desired_width(area.width()));
        child.add_space(6.0);
        child.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.todo_time_input)
                .hint_text("09:30").desired_width(64.0));
            ui.label(egui::RichText::new("提醒").size(11.0).color(muted));
            let add = ui.add(egui::Button::new(
                egui::RichText::new("添加").color(Color32::WHITE))
                .fill(with_alpha(accent, 0.85)).rounding(Rounding::same(12)));
            let enter = r1.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (add.clicked() || enter) && !self.todo_input.trim().is_empty() {
                let tm = self.todo_time_input.trim().to_string();
                let tm = if valid_hm(&tm) { tm } else { String::new() };
                self.s.todos.push(settings::Todo {
                    text: self.todo_input.trim().to_string(),
                    date: sel_date.clone(), time: tm, done: false, reminded: false,
                });
                self.todo_input.clear();
                changed = true;
            }
        });
        if changed { self.s.save(); }

        // ---------- 右：日历 ----------
        let right = Rect::from_min_max(pos2(content.min.x + 208.0, content.min.y + 56.0),
                                       pos2(content.max.x - 4.0, content.max.y - 4.0));
        p.rect_filled(right, Rounding::same(16), card);
        // 月份标题 + 上/下月 + 回今天
        let hy = right.min.y + 22.0;
        p.text(pos2(right.min.x + 16.0, hy), Align2::LEFT_CENTER,
               format!("{}年{}月", self.cal_year, self.cal_month), bold(16.0), Color32::WHITE);
        for (k, (label, dx)) in [("‹", -1i32), ("›", 1)].iter().enumerate() {
            let c = pos2(right.max.x - 58.0 + k as f32 * 34.0, hy);
            let r = Rect::from_center_size(c, vec2(30.0, 30.0));
            let resp = ui.interact(r, egui::Id::new(("cal_nav", k)), Sense::click());
            if resp.hovered() {
                p.circle_filled(c, 14.0, Color32::from_rgba_unmultiplied(255,255,255,36));
            }
            p.text(c, Align2::CENTER_CENTER, *label, font(18.0),
                   if resp.hovered() { Color32::WHITE } else { muted });
            if resp.clicked() {
                let mut m = self.cal_month as i32 + dx;
                if m < 1 { m = 12; self.cal_year -= 1; }
                if m > 12 { m = 1; self.cal_year += 1; }
                self.cal_month = m as u32;
                self.cal_dir = *dx as f32;
                self.cal_anim_at = Some(Instant::now());
            }
        }
        if self.cal_year != today.year || self.cal_month != today.month {
            let r = Rect::from_center_size(pos2(right.max.x - 96.0, hy), vec2(40.0, 26.0));
            let resp = ui.interact(r, egui::Id::new("cal_today"), Sense::click());
            p.rect_filled(r, Rounding::same(13),
                          if resp.hovered() { with_alpha(accent, 0.5) }
                          else { Color32::from_rgba_unmultiplied(255,255,255,30) });
            p.text(r.center(), Align2::CENTER_CENTER, "今天", font(11.5), Color32::WHITE);
            if resp.clicked() {
                self.cal_dir = if (today.year, today.month) > (self.cal_year, self.cal_month) { 1.0 } else { -1.0 };
                self.cal_year = today.year; self.cal_month = today.month;
                self.cal_sel = (today.year, today.month, today.day);
                self.cal_anim_at = Some(Instant::now());
            }
        }
        // 星期头（周一起始可自定义）
        let grid_x = right.min.x + 12.0;
        let cell_w = (right.width() - 24.0) / 7.0;
        let head_y = right.min.y + 50.0;
        let names: [&str; 7] = if self.s.cal_week_monday {
            ["一","二","三","四","五","六","日"]
        } else { ["日","一","二","三","四","五","六"] };
        for (i, n) in names.iter().enumerate() {
            let weekend = if self.s.cal_week_monday { i >= 5 } else { i == 0 || i == 6 };
            p.text(pos2(grid_x + cell_w * (i as f32 + 0.5), head_y), Align2::CENTER_CENTER,
                   *n, font(11.0),
                   if weekend { with_alpha(accent, 0.9) } else { muted });
        }
        // 日期格：切月横滑淡入
        let (mut slide, mut alpha) = (0.0f32, 1.0f32);
        if let Some(at) = self.cal_anim_at {
            let t = (at.elapsed().as_secs_f32() / 0.28).clamp(0.0, 1.0);
            if t >= 1.0 { self.cal_anim_at = None; }
            let ease = 1.0 - (1.0 - t).powi(3);
            slide = self.cal_dir * 26.0 * (1.0 - ease);
            alpha = 0.25 + 0.75 * ease;
            ui.ctx().request_repaint();
        }
        ui.set_opacity(alpha);
        let first_wd = calendar::weekday_of(self.cal_year, self.cal_month, 1);
        let lead = if self.s.cal_week_monday { (first_wd + 6) % 7 } else { first_wd };
        let dim = calendar::days_in_month(self.cal_year, self.cal_month);
        let (py, pm) = if self.cal_month == 1 { (self.cal_year - 1, 12) } else { (self.cal_year, self.cal_month - 1) };
        let pdim = calendar::days_in_month(py, pm);
        let grid_y = right.min.y + 66.0;
        let cell_h = (right.max.y - 10.0 - grid_y) / 6.0;
        for cell in 0..42u32 {
            let (cy, cm, cd, in_month) = if cell < lead as u32 {
                (py, pm, pdim - lead as u32 + cell + 1, false)
            } else if cell < lead as u32 + dim {
                (self.cal_year, self.cal_month, cell - lead as u32 + 1, true)
            } else {
                let (ny, nm) = if self.cal_month == 12 { (self.cal_year + 1, 1) } else { (self.cal_year, self.cal_month + 1) };
                (ny, nm, cell - lead as u32 - dim + 1, false)
            };
            let col = (cell % 7) as f32;
            let row = (cell / 7) as f32;
            let c = pos2(grid_x + cell_w * (col + 0.5) + slide, grid_y + cell_h * (row + 0.5));
            let r = Rect::from_center_size(c, vec2(cell_w - 4.0, cell_h - 4.0));
            let resp = ui.interact(r, egui::Id::new(("cal_cell", cell)), Sense::click());
            let is_today = (cy, cm, cd) == (today.year, today.month, today.day);
            let is_sel = (cy, cm, cd) == self.cal_sel;
            if is_sel {
                p.rect_filled(r, Rounding::same(12), with_alpha(accent, 0.85));
            } else if is_today {
                p.rect_stroke(r, Rounding::same(12), Stroke::new(1.4, accent),
                              egui::StrokeKind::Inside);
            } else if resp.hovered() {
                p.rect_filled(r, Rounding::same(12),
                              Color32::from_rgba_unmultiplied(255,255,255,28));
            }
            let day_col = if is_sel { Color32::WHITE }
                else if !in_month { Color32::from_rgba_unmultiplied(255,255,255,70) }
                else if is_today { accent } else { Color32::WHITE };
            p.text(pos2(c.x, c.y - 7.0), Align2::CENTER_CENTER, format!("{cd}"),
                   if is_today || is_sel { bold(14.0) } else { font(14.0) }, day_col);
            if self.s.cal_show_lunar {
                let sub = calendar::cell_sub(cy, cm, cd);
                if !sub.is_empty() {
                    p.text(pos2(c.x, c.y + 9.0), Align2::CENTER_CENTER, sub, font(8.5),
                           if is_sel { Color32::from_rgba_unmultiplied(255,255,255,220) }
                           else if in_month { muted }
                           else { Color32::from_rgba_unmultiplied(255,255,255,55) });
                }
            }
            // 待办小点
            let date = format!("{cy}-{cm}-{cd}");
            if self.s.todos.iter().any(|t| t.date == date && !t.done) {
                p.circle_filled(pos2(c.x, r.max.y - 4.0), 2.2,
                                if is_sel { Color32::WHITE } else { accent });
            }
            if resp.clicked() {
                self.cal_sel = (cy, cm, cd);
                if !in_month {
                    self.cal_dir = if (cy, cm) > (self.cal_year, self.cal_month) { 1.0 } else { -1.0 };
                    self.cal_year = cy; self.cal_month = cm;
                    self.cal_anim_at = Some(Instant::now());
                }
            }
        }
        ui.set_opacity(1.0);
    }

    fn update_resources(&mut self) {
        if let Some((pct, text)) = mem_status() {
            self.mem_pct = pct;
            self.mem_text = text;
        }
        if self.hist_at.map(|t| t.elapsed() > Duration::from_secs(1)).unwrap_or(true) {
            self.hist_at = Some(Instant::now());
            self.gpu_pct = system::gpu_percent();
            self.hist_cpu.push(self.cpu_pct);
            self.hist_mem.push(self.mem_pct);
            self.hist_gpu.push(self.gpu_pct.unwrap_or(0.0));
            if self.hist_gpu.len() > 40 { self.hist_gpu.remove(0); }
            if self.hist_cpu.len() > 40 { self.hist_cpu.remove(0); }
            if self.hist_mem.len() > 40 { self.hist_mem.remove(0); }
            if let Some((pct, text)) = system::storage() {
                self.storage_pct = pct; self.storage_text = text;
            }
        }
        // 进程排行 1s 刷新（第 35/63 条：页面先开，数据后填）
        if self.page == Page::Resource
            && self.proc_at.map(|t| t.elapsed() > Duration::from_secs(1)).unwrap_or(true) {
            self.proc_at = Some(Instant::now());
            let mut rows = system::processes(&mut self.proc_prev);
            if self.sort_by_cpu {
                rows.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal));
            } else {
                rows.sort_by(|a, b| b.mem_mb.partial_cmp(&a.mem_mb).unwrap_or(std::cmp::Ordering::Equal));
            }
            rows.truncate(12);
            self.proc_rows = rows;
        }
        // CPU 采样 1s 门控 + EMA 平滑（C# SystemMonitor 800ms 缓存同节奏；
        // 旧版每帧重置基线恒 0%，裸采样值又每秒跳变闪烁，EMA alpha=0.35 压平）
        if self.cpu_at.map(|t| t.elapsed() > Duration::from_millis(1000)).unwrap_or(true) {
            self.cpu_at = Some(Instant::now());
            if let Some((idle, total)) = cpu_times() {
                if let Some((pi, pt)) = self.cpu_prev {
                    let dt = total.saturating_sub(pt);
                    if dt > 0 {
                        let raw = (100.0
                            * (1.0 - idle.saturating_sub(pi) as f64 / dt as f64))
                            .clamp(0.0, 100.0) as f32;
                        self.cpu_pct = if self.cpu_pct == 0.0 {
                            raw
                        } else {
                            self.cpu_pct + (raw - self.cpu_pct) * 0.35
                        };
                    }
                }
                self.cpu_prev = Some((idle, total));
            }
        }
    }
}

fn weekday_label(date: &str) -> String {
    if date == "今天" || date.len() < 10 { return date.to_string(); }
    let (y, m, d) = (date[0..4].parse::<i32>().unwrap_or(2027),
                     date[5..7].parse::<i32>().unwrap_or(1),
                     date[8..10].parse::<i32>().unwrap_or(1));
    // Zeller
    let (mut y, mut m) = (y, m);
    if m < 3 { m += 12; y -= 1; }
    let h = (d + 13 * (m + 1) / 5 + y + y / 4 - y / 100 + y / 400) % 7;
    ["周六", "周日", "周一", "周二", "周三", "周四", "周五"][(h as usize) % 7].into()
}
fn auto_greeting(d: &calendar::DateTime, w: Option<&weather::Weather>) -> String {
    if let Some(w) = w {
        let mut tips: Vec<String> = Vec::new();
        if w.text.contains('雨') || w.hourly.iter().take(6).any(|h| h.precip_prob >= 70.0) {
            tips.push("记得带伞".into());
        }
        if w.aqi.map(|a| a >= 151.0).unwrap_or(false) { tips.push("空气不太好，出门戴口罩".into()); }
        if w.temp < 3.0 { tips.push("天冷，注意保暖".into()); }
        if w.uv.map(|u| u >= 6.0).unwrap_or(false) { tips.push("紫外线强，注意防晒".into()); }
        let hm = format!("{:02}:{:02}", d.hour, d.minute);
        if !w.sunset.is_empty() && hm < w.sunset && w.sunset.as_str() < "19:30" && d.hour >= 16 {
            tips.push(format!("日落 {}", w.sunset));
        }
        if !tips.is_empty() { return tips.join(" · "); }
    }
    match d.hour {
        5..=8 => "早上好".into(),
        9..=11 => "上午好".into(),
        12..=13 => "中午好，记得吃饭".into(),
        14..=17 => "下午好".into(),
        18..=22 => "晚上好".into(),
        _ => "夜深了，早点休息".into(),
    }
}

/// 电量图标（骨架版矢量环；Edward 图标包移植见 MIGRATION.md 第 87/90/91 条）
fn draw_battery(p: &egui::Painter, center: Pos2, size: f32, charging: bool, pct: u8, accent: Color32) {
    let r = size / 2.0 - 2.0;
    let ring = |from: f32, to: f32, col: Color32, width: f32| {
        let pts: Vec<Pos2> = (0..=48).map(|i| {
            let a = from + (to - from) * i as f32 / 48.0;
            center + vec2(a.cos(), a.sin()) * r
        }).collect();
        p.add(egui::Shape::line(pts, Stroke::new(width, col)));
    };
    let top = -std::f32::consts::FRAC_PI_2;
    if charging {
        ring(top, top + std::f32::consts::TAU, Color32::from_rgb(0x2E, 0xC4, 0x6B), 3.2);
        let bolt = vec![
            center + vec2(r * 0.12, -r * 0.55), center + vec2(-r * 0.32, r * 0.12),
            center + vec2(-r * 0.02, r * 0.12), center + vec2(-r * 0.12, r * 0.55),
            center + vec2(r * 0.34, -r * 0.12), center + vec2(r * 0.02, -r * 0.12),
        ];
        p.add(egui::Shape::convex_polygon(bolt, Color32::WHITE, Stroke::NONE));
    } else {
        ring(top, top + std::f32::consts::TAU,
             Color32::from_rgba_unmultiplied(255, 255, 255, 50), 3.2);
        let col = if pct <= 20 { Color32::from_rgb(0xF8, 0x71, 0x71) }
            else if pct <= 50 { Color32::from_rgb(0xFB, 0x92, 0x3C) }
            else { Color32::from_rgb(0x2E, 0xC4, 0x6B) };
        let _ = accent;
        ring(top, top + std::f32::consts::TAU * pct as f32 / 100.0, col, 3.2);
        p.text(center, Align2::CENTER_CENTER, format!("{pct}"), bold(size * 0.36), Color32::WHITE);
    }
}


fn valid_hm(s: &str) -> bool {
    let mut it = s.split(':');
    let (Some(h), Some(m), None) = (it.next(), it.next(), it.next()) else { return false };
    h.len() == 2 && m.len() == 2
        && h.parse::<u32>().map(|v| v < 24).unwrap_or(false)
        && m.parse::<u32>().map(|v| v < 60).unwrap_or(false)
}

/// 日历图标（矢量，圆角同岛）：外框+顶栏+挂环+日期点
fn draw_calendar_icon(p: &egui::Painter, c: Pos2, size: f32, col: Color32, accent: Color32) {
    let r = Rect::from_center_size(c + vec2(0.0, 1.0), vec2(size, size * 0.92));
    p.rect_stroke(r, Rounding::same(4), Stroke::new(1.7, col), egui::StrokeKind::Inside);
    p.line_segment([pos2(r.min.x + 1.0, r.min.y + size * 0.30),
                    pos2(r.max.x - 1.0, r.min.y + size * 0.30)], Stroke::new(1.7, col));
    for dx in [-0.26, 0.26] {
        let x = c.x + size * dx;
        p.line_segment([pos2(x, r.min.y - 2.5), pos2(x, r.min.y + 3.0)],
                       Stroke::new(1.9, col));
    }
    for (dx, dy) in [(-0.24, 0.10), (0.0, 0.10), (0.24, 0.10), (-0.24, 0.30), (0.0, 0.30)] {
        p.circle_filled(c + vec2(size * dx, size * dy), 1.35, accent);
    }
}

fn draw_gear(p: &egui::Painter, center: Pos2, r: f32, col: Color32) {
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([center + d * r * 0.72, center + d * r], Stroke::new(2.6, col));
    }
    p.circle_stroke(center, r * 0.72, Stroke::new(2.6, col));
    p.circle_filled(center, r * 0.28, col);
}

impl App {
    fn page_weather(&mut self, ui: &mut egui::Ui, content: Rect, time: f64) {
        self.top_bar(ui, content, time, true);
        let accent = self.accent();
        let area = Rect::from_min_max(pos2(content.min.x + 4.0, content.min.y + 60.0), content.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        style_child(&mut child, accent);
        // 预载 Meteocons 真实图标纹理（与 C# 同一批）
        let mut icon_ids: std::collections::HashMap<String, egui::TextureId> = Default::default();
        if let Some(w) = &self.weather {
            let night0 = { let d = calendar::now_local(); d.hour >= 19 || d.hour < 6 };
            let mut kinds = vec![weather_kind(w.code, night0)];
            // 逐小时按各自昼夜取图，预载必须昼夜两套都备（旧版只备当前昼夜，
            // 白天看夜里逐小时图标全缺、夜里反之）
            kinds.extend(w.hourly.iter().map(|h| weather_kind(h.code, h.hour >= 19 || h.hour < 6)));
            kinds.extend(w.daily.iter().map(|d| weather_kind(d.code, false)));
            for k in kinds {
                if let Some(b64) = assets::weather_icon(k) {
                    if let Some(id) = self.texture(&ui.ctx().clone(), k, b64) { icon_ids.insert(k.into(), id); }
                }
            }
        }
        let mut phosphor_ids: std::collections::HashMap<String, egui::TextureId> = Default::default();
        for name in ["sun","drop","thermometer","wind","sun-horizon","gauge","eye","cloud-rain","leaf","cloud"] {
            if let Some(b64) = assets::phosphor_icon(name) {
                if let Some(id) = self.texture(&ui.ctx().clone(), &format!("phosphor-{name}"), b64) {
                    phosphor_ids.insert(name.into(), id);
                }
            }
        }
        let scroll_out = { let mut sa = egui::ScrollArea::vertical().id_salt("weather-scroll"); if let Some(off) = take_scroll_override(ui.ctx(), "weather-scroll") { sa = sa.vertical_scroll_offset(off); } sa }.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child, |ui| {
            let Some(w) = self.weather.clone() else {
                ui.label(egui::RichText::new("天气加载中…").color(Color32::WHITE));
                return;
            };
            let d = calendar::now_local();
            let night = d.hour >= 19 || d.hour < 6;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                let bob = ((time * 1.6).sin() as f32) * 2.0;
                if let Some(id) = icon_ids.get(weather_kind(w.code, night)) {
                    ui.painter().image(*id, Rect::from_center_size(r.center() + vec2(0.0, bob), vec2(56.0, 56.0)),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(format!("{}°C {}", w.temp.round() as i32, w.text))
                        .font(bold(30.0)).color(Color32::WHITE));
                    let (lo, hi) = w.daily.first().map(|x| (x.lo, x.hi)).unwrap_or((0.0, 0.0));
                    ui.label(egui::RichText::new(format!(
                        "{} · {}°~{}° · 体感 {}°", w.city, lo.round() as i32, hi.round() as i32,
                        w.feels.round() as i32)).color(Color32::from_rgb(0xAA, 0xB4, 0xC4)));
                });
            });
            if let Some(warn) = &w.warning {
                egui::Frame::new().fill(Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 77))
                    .corner_radius(12).inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(warn)
                            .color(Color32::from_rgb(0xFD, 0xE6, 0x8A)).size(12.0));
                    });
            }
            ui.add_space(16.0);
            ui.label(egui::RichText::new("逐小时（可左右拖动）").size(11.0)
                .color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
            ui.add_space(8.0);
            // 逐小时卡片 + 温度曲线同区同步横滚（对照 C# HourlyScroll：
            // 曲线在卡片上方，卡片 52 宽 pitch 58，曲线点 i*58+26 与卡中心对齐）
            egui::ScrollArea::horizontal().id_salt("hourly").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                // 94: manual layout. Frame/vertical_centered inside horizontal
                // ScrollArea compressed cards into overlapping pill stripes.
                let total_w = w.hourly.len() as f32 * 58.0;
                let (area, _) = ui.allocate_exact_size(vec2(total_w, 150.0), Sense::hover());
                let p = ui.painter().clone();
                if w.hourly.len() > 1 {
                    let lo = w.hourly.iter().map(|h| h.temp).fold(f32::MAX, f32::min);
                    let hi = w.hourly.iter().map(|h| h.temp).fold(f32::MIN, f32::max);
                    let span = (hi - lo).max(1.0);
                    let pts: Vec<Pos2> = w.hourly.iter().enumerate().map(|(i, h)| {
                        pos2(area.min.x + i as f32 * 58.0 + 26.0,
                             area.min.y + 30.0 - (h.temp - lo) / span * 24.0)
                    }).collect();
                    for seg in pts.windows(2) {
                        p.line_segment([seg[0], seg[1]], Stroke::new(2.0, Color32::from_rgb(0xFD,0xE6,0x8A)));
                    }
                    for pt in &pts { p.circle_filled(*pt, 2.5, Color32::from_rgb(0xFD,0xE6,0x8A)); }
                }
                for (i,h) in w.hourly.iter().enumerate() {
                    let card = Rect::from_min_size(pos2(area.min.x + i as f32*58.0, area.min.y+42.0), vec2(52.0,104.0));
                    p.rect_filled(card, Rounding::same(12), Color32::from_rgba_unmultiplied(255,255,255,26));
                    let cx = card.center().x;
                    let muted = Color32::from_rgba_unmultiplied(255,255,255,153);
                    p.text(pos2(cx,card.min.y+14.0), Align2::CENTER_CENTER, &h.time, font(11.0), muted);
                    if let Some(id) = icon_ids.get(weather_kind(h.code, h.hour >= 19 || h.hour < 6)) {
                        p.image(*id, Rect::from_center_size(pos2(cx,card.min.y+42.0), vec2(26.0,26.0)),
                            Rect::from_min_max(pos2(0.0,0.0),pos2(1.0,1.0)), Color32::WHITE);
                    }
                    p.text(pos2(cx,card.min.y+66.0), Align2::CENTER_CENTER, format!("{}°",h.temp.round() as i32), font(13.0), Color32::WHITE);
                    if h.precip_prob > 0.0 {
                        p.text(pos2(cx,card.min.y+82.0), Align2::CENTER_CENTER, format!("{}%",h.precip_prob as i32), font(10.0), Color32::from_rgb(0x7D,0xD3,0xFC));
                    }
                    p.text(pos2(cx,card.min.y+96.0), Align2::CENTER_CENTER, format!("{}级",((h.wind/6.0).round() as i32).clamp(0,12)), font(10.0), muted);
                }
            });
            ui.add_space(16.0);
            ui.label(egui::RichText::new("未来七天").size(13.0)
                .color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
            ui.add_space(6.0);
            let week_lo = w.daily.iter().map(|x| x.lo).fold(f32::MAX, f32::min);
            let week_hi = w.daily.iter().map(|x| x.hi).fold(f32::MIN, f32::max);
            for day in &w.daily {
                // 对照 C# DailyPanel：星期44/图标30/描述/区间150(低温34+轨道+高温34)，
                // 行距放大、渐变条蓝→黄按全周极值定位
                ui.horizontal(|ui| {
                    ui.set_min_height(38.0);
                    ui.allocate_ui_with_layout(vec2(52.0, 38.0),
                        egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(weekday_label(&day.date))
                            .size(14.0).color(Color32::WHITE));
                    });
                    let (r, _) = ui.allocate_exact_size(vec2(34.0, 38.0), Sense::hover());
                    if let Some(id) = icon_ids.get(weather_kind(day.code, false)) {
                        ui.painter().image(*id, Rect::from_center_size(r.center(), vec2(30.0, 30.0)),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.allocate_ui_with_layout(vec2(64.0, 38.0),
                        egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(weather::code_text(day.code))
                            .size(13.0).color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
                    });
                    ui.allocate_ui_with_layout(vec2(40.0, 38.0),
                        egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{}°", day.lo.round() as i32))
                            .size(14.0).color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
                    });
                    let (bar, _) = ui.allocate_exact_size(vec2(150.0, 38.0), Sense::hover());
                    let track = Rect::from_center_size(bar.center(), vec2(142.0, 8.0));
                    let p = ui.painter();
                    p.rect_filled(track, Rounding::same(4),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 38));
                    let span = (week_hi - week_lo).max(1.0);
                    let x0 = track.min.x + (day.lo - week_lo) / span * track.width();
                    let x1 = track.min.x + (day.hi - week_lo) / span * track.width();
                    // 96: mesh columns follow semicircular caps exactly.
                    let bw = (x1 - x0).max(8.0);
                    let cols = 48;
                    let mut mesh = egui::Mesh::default();
                    for i in 0..=cols {
                        let t = i as f32 / cols as f32;
                        let x = x0 + bw * t;
                        let d = (x - x0).min(x0 + bw - x).max(0.0);
                        let ins = if d < 4.0 { 4.0 - (16.0 - (4.0-d).powi(2)).max(0.0).sqrt() } else { 0.0 };
                        let col = Color32::from_rgb(
                            (0x38 as f32 + (0xFB-0x38) as f32*t) as u8,
                            (0xBD as f32 + (0xBF-0xBD) as f32*t) as u8,
                            (0xF8 as f32 + (0x24-0xF8) as f32*t) as u8);
                        mesh.colored_vertex(pos2(x, track.min.y + ins), col);
                        mesh.colored_vertex(pos2(x, track.max.y - ins), col);
                        if i > 0 { let b=(i*2) as u32; mesh.add_triangle(b-2,b-1,b); mesh.add_triangle(b-1,b+1,b); }
                    }
                    p.add(egui::Shape::mesh(mesh));
                    ui.allocate_ui_with_layout(vec2(40.0, 38.0),
                        egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{}°", day.hi.round() as i32))
                            .size(14.0).color(Color32::WHITE));
                    });
                });
                ui.add_space(4.0);
            }
            ui.add_space(16.0);
            ui.label(egui::RichText::new("详情").size(11.0)
                .color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
            ui.add_space(8.0);
            let metrics: [(&str, &str, Color32, String); 10] = [
                ("leaf", "空气质量", Color32::from_rgb(0x4A, 0xDE, 0x80),
                 w.aqi.map(|a| format!("AQI {}", a as i32)).unwrap_or_else(|| "—".into())),
                ("sun", "紫外线", Color32::from_rgb(0xFF, 0xC5, 0x3D),
                 w.uv.map(|a| format!("{a:.0}")).unwrap_or_else(|| "—".into())),
                ("drop", "湿度", Color32::from_rgb(0x4D, 0xB8, 0xFF), format!("{}%", w.humidity as i32)),
                ("thermometer", "体感", Color32::from_rgb(0xFB, 0x92, 0x3C),
                 format!("{}°", w.feels.round() as i32)),
                ("wind", "风", Color32::from_rgb(0x7D, 0xD3, 0xFC),
                 format!("{} {}", w.wind_dir, w.wind_scale)),
                ("sun-horizon", "日出日落", Color32::from_rgb(0xF5, 0x9E, 0x0B),
                 format!("{} / {}", w.sunrise, w.sunset)),
                ("gauge", "气压", Color32::from_rgb(0xA7, 0x8B, 0xFA),
                 format!("{} hPa", w.pressure as i32)),
                ("eye", "能见度", Color32::from_rgb(0x94, 0xA3, 0xB8),
                 w.visibility_km.map(|v| format!("{v:.0} km")).unwrap_or_else(|| "—".into())),
                ("cloud-rain", "降水", Color32::from_rgb(0x38, 0xBD, 0xF8),
                 w.precip_mm.map(|v| format!("{v:.1} mm")).unwrap_or_else(|| "—".into())),
                ("cloud", "云量", Color32::from_rgb(0xC7, 0xD2, 0xE0),
                 w.cloud_pct.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into())),
            ];
            egui::Grid::new("metrics").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                for (i, (icon, k, col, v)) in metrics.iter().enumerate() {
                    egui::Frame::new().fill(Color32::from_rgba_unmultiplied(255, 255, 255, 26))
                        .corner_radius(14).inner_margin(egui::Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(176.0);
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                if let Some(id) = phosphor_ids.get(*icon) {
                                    ui.painter().image(*id, r,
                                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), *col);
                                }
                                ui.label(egui::RichText::new(*k).size(11.0)
                                    .color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
                            });
                            ui.label(egui::RichText::new(v).font(bold(15.0)).color(Color32::WHITE));
                        });
                    if i % 2 == 1 { ui.end_row(); }
                }
            });
            ui.label(egui::RichText::new(format!("数据来源：{}", w.source)).size(10.0)
                .color(Color32::from_rgba_unmultiplied(255, 255, 255, 102)));
            if !w.advice.is_empty() {
                ui.add_space(8.0);
                egui::Frame::new().fill(Color32::from_rgba_unmultiplied(255, 255, 255, 26))
                    .corner_radius(14).inner_margin(egui::Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("生活建议").size(11.0)
                            .color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
                        ui.label(egui::RichText::new(&w.advice).color(Color32::WHITE).size(13.0));
                    });
            }
            // 城市选择在最底下（第 51/86 条）
            ui.separator();
            ui.label(egui::RichText::new(format!("当前城市：{}{}", w.city,
                if self.s.manual_city.is_empty() { "（自动）" } else { "（手动）" }))
                .color(Color32::WHITE).size(13.0));
            // 搜索防抖出结果列表（第 51 条）
            if self.city_input.trim().len() >= 2 && self.city_input != self.city_searched {
                self.city_searched = self.city_input.clone();
                let (tx, rx) = channel();
                let q = self.city_input.trim().to_string();
                std::thread::spawn(move || { let _ = tx.send(weather::search_cities(&q)); });
                self.city_rx = Some(rx);
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.city_input)
                    .hint_text("搜索城市").desired_width(180.0));
                if ui.button("设为此城市").clicked() && !self.city_input.trim().is_empty() {
                    self.s.manual_city = self.city_input.trim().to_string();
                    if !self.s.recent_cities.contains(&self.s.manual_city) {
                        self.s.recent_cities.insert(0, self.s.manual_city.clone());
                        self.s.recent_cities.truncate(6);
                    }
                    self.s.save();
                    self.weather_fetched = None;
                }
                if ui.button("自动定位").clicked() {
                    self.s.manual_city.clear();
                    self.s.save();
                    self.weather_fetched = None;
                }
            });
            for c in self.city_results.clone() {
                if ui.button(&c).clicked() {
                    self.s.manual_city = c.clone();
                    if !self.s.recent_cities.contains(&c) {
                        self.s.recent_cities.insert(0, c);
                        self.s.recent_cities.truncate(6);
                    }
                    self.s.save();
                    self.weather_fetched = None;
                    self.city_results.clear();
                }
            }
            ui.label(egui::RichText::new("常用城市").size(11.0)
                .color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
            ui.horizontal_wrapped(|ui| {
                for c in ["北京", "上海", "广州", "深圳", "武汉", "成都", "杭州", "西安"] {
                    if ui.button(c).clicked() {
                        self.s.manual_city = c.to_string();
                        self.s.save();
                        self.weather_fetched = None;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for c in self.s.recent_cities.clone() {
                    if ui.button(&c).clicked() {
                        self.s.manual_city = c;
                        self.s.save();
                        self.weather_fetched = None;
                    }
                }
            });
        });
        draw_edge_scrollbar(ui, content, content.min.y + 60.0,
            scroll_out.state.offset.y, scroll_out.content_size.y,
            scroll_out.inner_rect.height(), "weather");
    }

    fn page_resource(&mut self, ui: &mut egui::Ui, content: Rect) {
        self.top_bar(ui, content, 0.0, true);
        self.update_resources();
        let p = ui.painter().clone();
        let accent = self.accent();
        p.text(pos2(content.min.x + 4.0, content.min.y + 68.0), Align2::LEFT_CENTER,
               "资源占用", bold(17.0), Color32::WHITE);
        // 三卡 CPU/RAM/GPU（对照 C# UsageCard：名左值右、曲线+面积填充、色蓝/紫/绿）
        let cards = [
            ("CPU", format!("{:.0}%", self.cpu_pct), Color32::from_rgb(0x38, 0xBD, 0xF8), &self.hist_cpu),
            ("RAM", format!("{:.0}%", self.mem_pct), Color32::from_rgb(0xA7, 0x8B, 0xFA), &self.hist_mem),
            ("GPU", self.gpu_pct.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into()),
             Color32::from_rgb(0x4A, 0xDE, 0x80), &self.hist_gpu),
        ];
        let card_w = (content.width() - 8.0 - 12.0) / 3.0;
        for (i, (name, val, col, hist)) in cards.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(content.min.x + 4.0 + i as f32 * (card_w + 6.0), content.min.y + 92.0),
                vec2(card_w, 84.0));
            p.rect_filled(r, Rounding::same(12),
                Color32::from_rgba_unmultiplied(255, 255, 255, 26));
            p.text(r.min + vec2(10.0, 16.0), Align2::LEFT_CENTER, *name,
                   font(12.0), Color32::from_rgba_unmultiplied(255, 255, 255, 204));
            p.text(pos2(r.max.x - 10.0, r.min.y + 16.0), Align2::RIGHT_CENTER, val,
                   bold(13.0), Color32::WHITE);
            if hist.len() > 1 {
                let area = Rect::from_min_size(r.min + vec2(10.0, 34.0), vec2(card_w - 20.0, 40.0));
                let maxv = hist.iter().fold(1.0f32, |a, v| a.max(*v));
                let pts: Vec<Pos2> = hist.iter().enumerate().map(|(k, v)| {
                    pos2(area.min.x + area.width() * k as f32 / 39.0,
                         area.max.y - 2.0 - (area.height() - 6.0) * v / maxv)
                }).collect();
                // 93: convex_polygon wedged non-convex sparklines. Triangulate
                // each segment quad; Catmull-Rom smooth the line.
                let mut smooth: Vec<Pos2> = Vec::new();
                for i in 0..pts.len()-1 {
                    let p0 = pts[i.saturating_sub(1)]; let p1 = pts[i];
                    let p2 = pts[i+1]; let p3 = pts[(i+2).min(pts.len()-1)];
                    for j in 0..4 {
                        let t = j as f32/4.0; let t2=t*t; let t3=t2*t;
                        let cr = |a:f32,b:f32,c:f32,d:f32| 0.5*((2.0*b)+(-a+c)*t+(2.0*a-5.0*b+4.0*c-d)*t2+(-a+3.0*b-3.0*c+d)*t3);
                        smooth.push(pos2(cr(p0.x,p1.x,p2.x,p3.x),
                            cr(p0.y,p1.y,p2.y,p3.y).clamp(area.min.y, area.max.y-2.0)));
                    }
                }
                smooth.push(*pts.last().unwrap());
                let mut mesh = egui::Mesh::default();
                for pt in &smooth {
                    mesh.colored_vertex(*pt, with_alpha(*col,0.18));
                    mesh.colored_vertex(pos2(pt.x, area.max.y), with_alpha(*col,0.18));
                }
                for i in 1..smooth.len() { let b=(i*2) as u32; mesh.add_triangle(b-2,b-1,b); mesh.add_triangle(b-1,b+1,b); }
                p.add(egui::Shape::mesh(mesh));
                p.add(egui::Shape::line(smooth, Stroke::new(2.0, *col)));
            }
        }
        // 排序按钮 + 岛内弹层（第 47/59/68/81 条骨架；进程列表移植见 MIGRATION）
        p.text(pos2(content.min.x + 4.0, content.min.y + 208.0), Align2::LEFT_CENTER, "应用占用（CPU / 内存）", font(11.0), Color32::from_rgba_unmultiplied(255,255,255,153));
        let btn = Rect::from_min_size(pos2(content.max.x - 96.0, content.min.y + 192.0), vec2(92.0, 34.0));
        let resp = ui.interact(btn, egui::Id::new("sort-btn"), Sense::click());
        p.rect_filled(btn, Rounding::same((17.0) as u8),
            Color32::from_rgba_unmultiplied(255, 255, 255, 26));
        p.text(btn.center() - vec2(8.0, 0.0), Align2::CENTER_CENTER, "排序",
               font(13.0), Color32::WHITE);
        draw_chevron(&p, btn.center() + vec2(24.0, 0.0), 10.0, Color32::WHITE, true);
        self.sort_btn_rect = Some(btn);
        if resp.clicked() {
            self.sort_open = !self.sort_open;
            self.sort_anim_at = Some(Instant::now());
            ui.ctx().request_repaint();
        }
        // 进程排行列表（第 35/47/74 条）：可滚、分隔、等宽数字、本进程高亮
        let list_area = Rect::from_min_max(
            pos2(content.min.x, content.min.y + 236.0), content.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_area));
        style_child(&mut child, accent);
        let rows = self.proc_rows.clone();
        let scroll_out = { let mut sa = egui::ScrollArea::vertical().id_salt("proc-list"); if let Some(off) = take_scroll_override(ui.ctx(), "proc-list") { sa = sa.vertical_scroll_offset(off); } sa }.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child, |ui| {
            if rows.is_empty() {
                ui.label(egui::RichText::new("正在统计进程占用…")
                    .color(Color32::from_rgb(0x8A, 0x94, 0xA6)).size(12.0));
            }
            for row in &rows {
                egui::Frame::new()
                    .fill(if row.own { with_alpha(accent, 0.18) }
                          else { Color32::from_rgba_unmultiplied(255, 255, 255, 14) })
                    .corner_radius(10)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&row.name).size(12.0).color(Color32::WHITE));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(egui::RichText::new(format!("{:.0} MB", row.mem_mb))
                                    .font(digits(12.0)).color(Color32::WHITE));
                                ui.label(egui::RichText::new(format!("{:.1}%", row.cpu))
                                    .font(digits(12.0))
                                    .color(Color32::from_rgb(0xAA, 0xB4, 0xC4)));
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
        draw_edge_scrollbar(ui, content, content.min.y + 236.0,
            scroll_out.state.offset.y, scroll_out.content_size.y,
            scroll_out.inner_rect.height(), "proc");
        // 97: 真弹簧满帧（旧版 BackEase 按时间算但没 request_repaint，
        // 空闲 50ms 节流下只有 ~20fps）。弹簧积分+动画期每帧重绘，
        // 开/关都走同一弹簧，关到 p~0 才停画。
        {
            let target = if self.sort_open { 1.0 } else { 0.0 };
            // 97c 帧同步：stable_dt 是预测帧时，掉帧时弹簧慢动作再跳；
            // 用真实墙钟 dt（夹 1/30 防大跳）积分，曲线与显示帧对齐
            let now_i = Instant::now();
            let dt = self.sort_last.map(|t| now_i.duration_since(t).as_secs_f32())
                .unwrap_or(1.0 / 60.0).clamp(0.0005, 1.0 / 30.0);
            self.sort_last = Some(now_i);
            let steps = ((dt / (1.0 / 480.0)).ceil() as i32).max(1);
            let h = dt / steps as f32;
            for _ in 0..steps {
                let a = 460.0 * (target - self.sort_p) - 31.0 * self.sort_v; // 97b 更硬更快收尾，长尾=卡感
                self.sort_v += a * h;
                self.sort_p += self.sort_v * h;
            }
            if (self.sort_p - target).abs() < 0.002 && self.sort_v.abs() < 0.03 {
                self.sort_p = target; self.sort_v = 0.0;
            } else {
                ui.ctx().request_repaint();
            }
        }
        if self.sort_p > 0.01 {
            let back = self.sort_p.clamp(0.0, 1.18);
            let pop_full = Rect::from_min_size(pos2(content.max.x - 152.0, content.min.y + 232.0), vec2(152.0, 84.0));
            // 97c 锚点固定右上角（贴排序按钮长出来），旧版中心缩放四边乱飘；
            // 内层行高/字号/圆角同比例缩放，旧版字号不变在小框里挤压跳动
            let sc = 0.55 + 0.45 * back;
            let pop = Rect::from_min_size(
                pos2(pop_full.max.x - pop_full.width() * sc, pop_full.min.y),
                pop_full.size() * sc);
            let fade = (self.sort_p * 1.6).clamp(0.0, 1.0);
            self.sort_pop_rect = Some(pop_full); // 排除区用最终尺寸，弹出动画中也能点
            // 不透明覆盖（47/59/68）：岛色实底+阴影，进程列表不许透出来；
            // island_bg 带用户透明度，旧版半透明且画在列表之前被反盖
            p.rect_filled(pop.translate(vec2(0.0, 4.0)), Rounding::same(14),
                Color32::from_rgba_unmultiplied(0, 0, 0, (110.0 * fade) as u8));
            let bg = self.bg_current;
            p.rect_filled(pop, Rounding::same((14.0 * sc) as u8),
                Color32::from_rgba_unmultiplied((bg.r() as u16 + 18).min(255) as u8,
                                  (bg.g() as u16 + 18).min(255) as u8,
                                  (bg.b() as u16 + 22).min(255) as u8,
                                  (255.0 * fade) as u8));
            p.rect_stroke(pop, Rounding::same((14.0) as u8),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 70)), egui::StrokeKind::Inside);
            for (i, (label, by_cpu)) in [("按 CPU", true), ("按内存", false)].iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(pop.min.x + 6.0 * sc, pop.min.y + (6.0 + i as f32 * 36.0) * sc),
                    vec2(pop.width() - 12.0 * sc, 32.0 * sc));
                let resp = ui.interact(r, egui::Id::new(("sort-opt", i)), if self.sort_open { Sense::click() } else { Sense::hover() });
                if self.sort_by_cpu == *by_cpu {
                    p.rect_filled(r, Rounding::same((10.0) as u8), with_alpha(accent, 0.35));
                }
                p.text(r.min + vec2(12.0 * sc, 16.0 * sc), Align2::LEFT_CENTER, *label,
                       font(13.0 * sc), with_alpha(Color32::WHITE, fade));
                if resp.clicked() {
                    self.sort_by_cpu = *by_cpu;
                    self.sort_open = false;
                }
            }
        }
    }

    fn page_settings(&mut self, ui: &mut egui::Ui, content: Rect) {
        self.top_bar(ui, content, 0.0, true);
        let accent = self.accent();
        let area = Rect::from_min_max(pos2(content.min.x + 4.0, content.min.y + 60.0), content.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        style_child(&mut child, accent);
        let mut changed = false;
        let scroll_out = { let mut sa = egui::ScrollArea::vertical().id_salt("settings-scroll"); if let Some(off) = take_scroll_override(ui.ctx(), "settings-scroll") { sa = sa.vertical_scroll_offset(off); } sa }.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child, |ui| {
            ui.label(egui::RichText::new("设置").font(bold(17.0)).color(Color32::WHITE));
            let s = &mut self.s;
            section(ui, "外观");
            ui.label(egui::RichText::new("岛的颜色").color(Color32::WHITE).size(13.0));
            ui.add_space(8.0);
            let palette_locked = s.album_color && self.media.has_session && !self.media.cover.is_empty();
            ui.add_enabled_ui(!palette_locked, |ui| {
                ui.horizontal(|ui| {
                    for preset in ["#1A1A20", "#0F172A", "#1E3A5F", "#3B1F4E", "#4A1942", "#123332", "#3D2C1E", "#5C1A1A", "#264653", "#5A189A"] {
                        let (r, resp) = ui.allocate_exact_size(vec2(36.0, 30.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 14.0, hex_color(preset));
                        ui.painter().circle_stroke(r.center(), 14.0,
                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 80)));
                        if resp.clicked() {
                            s.island_color = preset.into();
                            self.hex_input = preset.into();
                            changed = true;
                        }
                    }
                });
                ui.add_space(12.0);
                // RGB 调色（C# 预览块 52 + R/G/B 滑杆）
                let cur = hex_color(&s.island_color);
                let mut rgb = [cur.r() as f32, cur.g() as f32, cur.b() as f32];
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(64.0, 52.0), Sense::hover());
                    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(52.0, 52.0)),
                        Rounding::same(12), cur);
                    ui.painter().rect_stroke(Rect::from_min_size(r.min, vec2(52.0, 52.0)),
                        Rounding::same(12), Stroke::new(1.0, Color32::from_rgba_unmultiplied(255,255,255,68)),
                        egui::StrokeKind::Inside);
                    ui.vertical(|ui| {
                        for (i, (label, col)) in [("R", Color32::from_rgb(0xF8,0x71,0x71)),
                                                  ("G", Color32::from_rgb(0x4A,0xDE,0x80)),
                                                  ("B", Color32::from_rgb(0x60,0xA5,0xFA))].iter().enumerate() {
                            let mut v = rgb[i];
                            let mut hit = false;
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(*label).color(*col).size(12.0));
                                let (r, _) = ui.allocate_exact_size(vec2(280.0, 18.0), Sense::hover());
                                hit = draw_slider(ui, r, &mut v, 0.0..=255.0, accent, label);
                            });
                            if hit {
                                rgb[i] = v;
                                s.island_color = format!("#{:02X}{:02X}{:02X}", rgb[0] as u8, rgb[1] as u8, rgb[2] as u8);
                                self.hex_input = s.island_color.clone();
                                changed = true;
                            }
                        }
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.hex_input).desired_width(260.0));
                    if ui.button("应用颜色").clicked() {
                        s.island_color = self.hex_input.clone();
                        changed = true;
                    }
                });
            });
            if palette_locked {
                ui.label(egui::RichText::new("专辑自动变色生效中，手动调色已锁定")
                    .size(11.0).color(Color32::from_rgba_unmultiplied(255,255,255,140)));
            }
            ui.add_space(14.0);
            changed |= toggle_row(ui, "根据专辑颜色自动变色", accent, &mut s.album_color);
            changed |= slider_row_accent(ui, "透明度", &mut s.island_opacity, 0.4..=1.0, accent);

            ui.add_space(8.0);
            ui.label(egui::RichText::new("个性签名（留空则按时间/天气自动推送问候）")
                .color(Color32::WHITE).size(13.0));
            ui.add_space(8.0);
            let resp = ui.add(egui::TextEdit::singleline(&mut s.greeting_text)
                .hint_text("输入你的个性签名…").desired_width(400.0));
            if resp.lost_focus() || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) { changed = true; }

            section(ui, "展开与位置");
            let mut hover = s.expand_mode == "hover";
            if toggle_row(ui, "悬停展开（关=点击展开）", accent, &mut hover) {
                s.expand_mode = if hover { "hover".into() } else { "click".into() };
                changed = true;
            }
            changed |= toggle_row(ui, "允许拖动岛改变横向位置", accent, &mut s.drag_position_enabled);
            changed |= toggle_row(ui, "大岛顶部显示日期/农历/节日", accent, &mut s.show_date_info);
            changed |= toggle_row(ui, "大岛顶部显示电量", accent, &mut s.show_battery);
            changed |= slider_row_accent(ui, "岛大小缩放", &mut s.island_scale, 0.85..=1.12, accent);
            changed |= slider_row_accent(ui, "弹簧弹性", &mut s.elasticity, 0.0..=1.0, accent);

            section(ui, "歌词与强调色");
            changed |= slider_row_accent(ui, "歌词字号", &mut s.lyric_font_size, 11.0..=20.0, accent);
            if slider_row_accent(ui, "专辑色强度", &mut s.album_color_intensity, 0.3..=1.6, accent) {
                changed = true;
                // 即时重算（第 38 条），不等换封面
                let raw = self.album_raw;
                if raw.is_some() {
                    // 借出 s 后再调用需要先结束借用：用临时强度重算在下方 changed 处理
                    self.pending_album_recalc = true;
                }
            }
            changed |= toggle_row(ui, "强调色跟随岛背景颜色", accent, &mut s.accent_follow);
            if !s.accent_follow {
                ui.label(egui::RichText::new("手动强调色").color(Color32::WHITE).size(13.0));
                ui.horizontal(|ui| {
                    for preset in ["#4ADE80", "#38BDF8", "#A78BFA", "#FB923C", "#F472B6", "#FFC53D"] {
                        let (r, resp) = ui.allocate_exact_size(vec2(36.0, 30.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 14.0, hex_color(preset));
                        if resp.clicked() { s.manual_accent = preset.into(); changed = true; }
                    }
                });
            }

            section(ui, "消息通知");
            changed |= toggle_row(ui, "消息通知总开关", accent, &mut s.notify_enabled);
            if s.notify_enabled {
                changed |= toggle_row(ui, "QQ 新消息", accent, &mut s.notify_qq);
                changed |= toggle_row(ui, "微信新消息", accent, &mut s.notify_wechat);
                changed |= toggle_row(ui, "企业微信新消息", accent, &mut s.notify_wxwork);
                changed |= toggle_row(ui, "钉钉新消息", accent, &mut s.notify_dingtalk);
                changed |= toggle_row(ui, "Outlook 新邮件", accent, &mut s.notify_outlook);
                changed |= toggle_row(ui, "显示发送者名字", accent, &mut s.notify_show_sender);
            }
            section(ui, "日历待办");
            changed |= toggle_row(ui, "待办到点提醒", accent, &mut s.todo_remind_enabled);
            if s.todo_remind_enabled {
                changed |= toggle_row(ui, "免打扰时待办照常提醒", accent, &mut s.todo_remind_in_dnd);
                ui.label(egui::RichText::new("提前提醒").color(Color32::WHITE).size(13.0));
                ui.horizontal(|ui| {
                    for lead in [0u32, 5, 10, 15, 30] {
                        let label = if lead == 0 { "准时".into() } else { format!("{lead}分钟") };
                        let sel = s.todo_remind_lead == lead;
                        let btn = egui::Button::new(egui::RichText::new(label)
                            .color(if sel { Color32::WHITE } else { Color32::from_rgba_unmultiplied(255,255,255,180) }))
                            .fill(if sel { with_alpha(accent, 0.85) }
                                  else { Color32::from_rgba_unmultiplied(255,255,255,26) })
                            .rounding(Rounding::same(12));
                        if ui.add(btn).clicked() { s.todo_remind_lead = lead; changed = true; }
                    }
                });
            }
            changed |= toggle_row(ui, "日历周一为一周开始", accent, &mut s.cal_week_monday);
            changed |= toggle_row(ui, "日历格显示农历/节日", accent, &mut s.cal_show_lunar);
            section(ui, "输入法");
            changed |= toggle_row(ui, "中英切换指示（Shift 时显示）", accent, &mut s.ime_indicator);
            section(ui, "逻辑规则（自定义）");
            changed |= toggle_row(ui, "快捷键呼出可覆盖全屏自动隐藏", accent, &mut s.hotkey_overrides_fullscreen);
            changed |= toggle_row(ui, "天气预警优先于歌词显示", accent, &mut s.warning_top_priority);
            changed |= toggle_row(ui, "手动选的音乐软件锁定不自动切换", accent, &mut s.music_selector_lock);
            let mut autostart = s.autostart;
            if toggle_row(ui, "开机自动启动", accent, &mut autostart) {
                s.autostart = autostart;
                system::autostart_set(autostart);
                changed = true;
            }
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("呼出快捷键：{}", s.hotkey_text))
                    .color(Color32::WHITE).size(13.0));
                let label = if self.recording_hotkey { "按下组合键…" } else { "录制" };
                if ui.button(label).clicked() { self.recording_hotkey = true; }
            });
            if self.recording_hotkey {
                let (mods, key) = ui.input(|i| (i.modifiers, i.events.iter().find_map(|e| {
                    if let egui::Event::Key { key, pressed: true, .. } = e { Some(*key) } else { None }
                })));
                if let Some(key) = key {
                    self.recording_hotkey = false;
                    let m = (if mods.alt { 1 } else { 0 }) | (if mods.ctrl { 2 } else { 0 })
                        | (if mods.shift { 4 } else { 0 }) | (if mods.mac_cmd { 8 } else { 0 });
                    if m == 0 {
                        self.hotkey_error = "快捷键至少需要一个修饰键（Ctrl/Shift/Alt）".into();
                    } else if let Some(vk) = egui_key_vk(key) {
                        // 先停旧的再注册新的，冲突明确提示并恢复（第 55 条）
                        if let Some(tid) = self.hotkey_tid.take() { system::hotkey_stop(tid); }
                        std::thread::sleep(Duration::from_millis(60));
                        let (tx, rx) = channel::<()>();
                        match system::hotkey_start(m, vk, tx) {
                            Ok(tid) => {
                                self.hotkey_tid = Some(tid);
                                self.hotkey_rx = rx;
                                s.hotkey_mods = m;
                                s.hotkey_vk = vk;
                                s.hotkey_text = format!("{}{:?}",
                                    [("Alt+", 1), ("Ctrl+", 2), ("Shift+", 4), ("Win+", 8)]
                                        .iter().filter(|(_, b)| m & b != 0)
                                        .map(|(t, _)| *t).collect::<String>(), key);
                                self.hotkey_error.clear();
                                changed = true;
                            }
                            Err(e) => {
                                self.hotkey_error = format!("快捷键冲突，注册失败：{e}（已保留原快捷键）");
                                let (tx, rx) = channel::<()>();
                                if let Ok(tid) = system::hotkey_start(s.hotkey_mods, s.hotkey_vk, tx) {
                                    self.hotkey_tid = Some(tid);
                                    self.hotkey_rx = rx;
                                }
                            }
                        }
                    }
                }
            }
            if !self.hotkey_error.is_empty() {
                ui.label(egui::RichText::new(&self.hotkey_error).size(11.0)
                    .color(Color32::from_rgb(0xF8, 0x71, 0x71)));
            }
            ui.label(egui::RichText::new("托盘图标可显示/隐藏/设置/退出").size(11.0)
                .color(Color32::from_rgba_unmultiplied(255,255,255,153)));

            section(ui, "关于");
            ui.label(egui::RichText::new("Windows Decorator · 为大陆用户优化的灵动岛 + Dock（开发中）")
                .size(11.0).color(Color32::from_rgba_unmultiplied(255,255,255,153)));
        });
        draw_edge_scrollbar(ui, content, content.min.y + 60.0,
            scroll_out.state.offset.y, scroll_out.content_size.y,
            scroll_out.inner_rect.height(), "settings");
        if self.pending_album_recalc {
            self.pending_album_recalc = false;
            self.apply_album_raw();
        }
        if changed { self.s.save(); }
    }

    fn draw_first_run(&mut self, ui: &mut egui::Ui, island: Rect) {
        // 首次引导三步（第 37 条）
        let p = ui.painter().clone();
        let card = Rect::from_center_size(island.center(), vec2(400.0, 190.0));
        p.rect_filled(card, Rounding::same((20.0) as u8), Color32::from_rgb(0x22, 0x26, 0x30));
        p.rect_stroke(card, Rounding::same((20.0) as u8),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 70)), egui::StrokeKind::Inside);
        let lines = ["欢迎使用 Windows Decorator", "1. 点击顶部小胶囊展开，再点或点岛外收起",
                     "2. 托盘图标可以显示/隐藏岛；鼠标停在顶部 2.5 秒呼回",
                     "3. 展开后右下角齿轮进设置，Ctrl+Shift+空格也能呼出"];
        for (i, line) in lines.iter().enumerate() {
            p.text(pos2(card.min.x + 24.0, card.min.y + 34.0 + i as f32 * 30.0),
                   Align2::LEFT_CENTER, *line,
                   if i == 0 { bold(16.0) } else { font(14.0) }, Color32::WHITE);
        }
        let btn = Rect::from_center_size(pos2(card.center().x, card.max.y - 28.0), vec2(120.0, 36.0));
        let resp = ui.interact(btn, egui::Id::new("first-run-ok"), Sense::click());
        p.rect_filled(btn, Rounding::same((18.0) as u8), self.accent());
        p.text(btn.center(), Align2::CENTER_CENTER, "知道了", bold(14.0),
               Color32::from_rgb(0x10, 0x14, 0x10));
        if resp.clicked() {
            self.s.first_run_done = true;
            self.s.save();
        }
    }
}


fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(20.0);
    ui.label(egui::RichText::new(title).size(11.0)
        .color(Color32::from_rgba_unmultiplied(255, 255, 255, 153)));
    ui.add_space(8.0);
}

/// 药丸开关：滑动 + 变色动画（第 6/54/57 条），轨道色=强调色
fn toggle_row(ui: &mut egui::Ui, label: &str, accent: Color32, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(Color32::WHITE).size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
            if resp.clicked() { *value = !*value; changed = true; }
            let t = ui.ctx().animate_value_with_time(
                egui::Id::new(("toggle", label)), if *value { 1.0 } else { 0.0 }, 0.22);
            let p = ui.painter();
            let off = Color32::from_rgba_unmultiplied(255, 255, 255, 46);
            let mixc = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
            let track = Color32::from_rgba_unmultiplied(
                mixc(off.r(), accent.r()), mixc(off.g(), accent.g()),
                mixc(off.b(), accent.b()), mixc(off.a(), 255));
            p.rect_filled(r, Rounding::same(12), track);
            p.rect_stroke(r, Rounding::same(12), Stroke::new(1.0, Color32::from_rgba_unmultiplied(255,255,255,68)), egui::StrokeKind::Inside);
            let knob_x = r.min.x + 11.0 + t * 22.0;
            p.circle_filled(pos2(knob_x, r.center().y), 9.0, Color32::WHITE);
        });
    });
    ui.add_space(6.0);
    changed
}

fn slider_row(ui: &mut egui::Ui, label: &str, value: &mut f32,
              range: std::ops::RangeInclusive<f32>) -> bool {
    slider_row_accent(ui, label, value, range, Color32::from_rgb(0x4A, 0xDE, 0x80))
}
fn slider_row_accent(ui: &mut egui::Ui, label: &str, value: &mut f32,
              range: std::ops::RangeInclusive<f32>, accent: Color32) -> bool {
    ui.label(egui::RichText::new(label).color(Color32::WHITE).size(13.0));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let changed = draw_slider(ui, r, value, range, accent, label);
    ui.add_space(6.0);
    changed
}

/// 子 UI 样式：圆角输入/按钮跟岛设计语言走（第 61 条无方框）
/// 贴岛边缘的自绘滚动条：egui 自带条只能贴内容区右缘（内容区内缩岛边 18px，
/// 条就悬在岛内 14px 处，Edward：太影响观感）。自绘细条距岛边 ~4px，
/// 上下端避开圆角弧，悬停变宽变亮（动画），内容放得下时不画。
fn take_scroll_override(ctx: &egui::Context, salt: &str) -> Option<f32> {
    ctx.data_mut(|d| d.remove_temp::<f32>(egui::Id::new(("scroll-override", salt))))
}
fn draw_edge_scrollbar(ui: &egui::Ui, content: Rect, top: f32,
                       offset_y: f32, content_h: f32, view_h: f32, id: &str) {
    let max_off = content_h - view_h;
    if max_off <= 1.0 { return; }
    let cx = content.max.x + 12.5; // 岛右缘 ≈ content.max.x+18
    let hover = ui.ctx().input(|i| i.pointer.hover_pos())
        .map(|pp| pp.x > content.max.x + 2.0 && pp.y > top && pp.y < content.max.y)
        .unwrap_or(false);
    let t = ui.ctx().animate_value_with_time(
        egui::Id::new(("edge-scroll", id)), if hover {1.0} else {0.0}, 0.18);
    let w = 3.5 + 2.0 * t;
    let alpha = (80.0 + 95.0 * t) as u8;
    let track_top = top + 4.0;
    let track_bot = content.max.y - 14.0; // 避开右下圆角弧，不压边不外露
    let track_h = (track_bot - track_top).max(40.0);
    let handle_h = (track_h * view_h / content_h).clamp(28.0, track_h);
    let frac = (offset_y / max_off).clamp(0.0, 1.0);
    let y = track_top + frac * (track_h - handle_h);
    let rect = Rect::from_min_size(pos2(cx - w/2.0, y), vec2(w, handle_h));
    // 拖拽：自绘条旧版只画不交互，光标拖不动。轨道区 16px 宽可拖，
    // 按指针位置算偏移存入 ctx，下一帧 ScrollArea vertical_offset 应用。
    let track_rect = Rect::from_min_max(pos2(cx - 8.0, track_top), pos2(cx + 8.0, track_bot));
    let resp = ui.interact(track_rect, egui::Id::new(("edge-scroll-drag", id)),
        egui::Sense::click_and_drag());
    if resp.dragged() || resp.clicked() {
        if let Some(pp) = resp.interact_pointer_pos() {
            let f = ((pp.y - track_top - handle_h / 2.0) / (track_h - handle_h).max(1.0))
                .clamp(0.0, 1.0);
            let salt = match id { "weather" => "weather-scroll",
                "proc" => "proc-list", _ => "settings-scroll" };
            ui.ctx().data_mut(|d| d.insert_temp(
                egui::Id::new(("scroll-override", salt)), f * max_off));
            ui.ctx().request_repaint();
        }
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    ui.painter().rect_filled(rect, Rounding::same((w/2.0).ceil() as u8),
        Color32::from_rgba_unmultiplied(255, 255, 255, alpha));
}

fn style_child(ui: &mut egui::Ui, accent: Color32) {
    // 滚动条岛风格细条：悬浮 3px、悬停 6px，不占布局不抢眼（C# 隐藏滚动条同理）
    let sc = &mut ui.style_mut().spacing.scroll;
    sc.floating = true;
    sc.bar_width = 6.0;
    sc.floating_width = 3.0;
    sc.handle_min_length = 28.0;
    sc.bar_inner_margin = 2.0;
    // 竖条内缩到岛右缘内 ~14px：旧版推到右缘内 5px 压住圆角边缘
    sc.bar_outer_margin = -4.0;
    let v = &mut ui.style_mut().visuals;
    v.override_text_color = Some(Color32::WHITE);
    v.extreme_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 24);
    v.selection.bg_fill = with_alpha(accent, 0.5);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = Rounding::same(14);
        w.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 28);
        w.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    }
    v.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 44);
}

fn egui_key_vk(key: egui::Key) -> Option<u32> {
    use egui::Key::*;
    Some(match key {
        Space => 0x20,
        A => 0x41, B => 0x42, C => 0x43, D => 0x44, E => 0x45, F => 0x46,
        G => 0x47, H => 0x48, I => 0x49, J => 0x4A, K => 0x4B, L => 0x4C,
        M => 0x4D, N => 0x4E, O => 0x4F, P => 0x50, Q => 0x51, R => 0x52,
        S => 0x53, T => 0x54, U => 0x55, V => 0x56, W => 0x57, X => 0x58,
        Y => 0x59, Z => 0x5A,
        Num0 => 0x30, Num1 => 0x31, Num2 => 0x32, Num3 => 0x33, Num4 => 0x34,
        Num5 => 0x35, Num6 => 0x36, Num7 => 0x37, Num8 => 0x38, Num9 => 0x39,
        F1 => 0x70, F2 => 0x71, F3 => 0x72, F4 => 0x73, F5 => 0x74, F6 => 0x75,
        F7 => 0x76, F8 => 0x77, F9 => 0x78, F10 => 0x79, F11 => 0x7A, F12 => 0x7B,
        _ => return None,
    })
}

fn main() -> eframe::Result {
    if !system::single_instance() { return Ok(()); } // 单实例（第 9 条）
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([WIN_W, WIN_H])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop),
        renderer: eframe::Renderer::Glow,
        vsync: true, // 满帧跟随显示器刷新（240Hz 屏跑 240），与 C# CompositionTarget 同理
        ..Default::default()
    };
    eframe::run_native(
        "WindowsDecorator",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
