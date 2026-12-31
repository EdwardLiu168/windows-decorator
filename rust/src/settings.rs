//! 设置：字段与默认值逐条对应 C# 版 Services/SettingsService.cs（第 30–55、77 条等）。
//! 自定义是岛的宗旨：逻辑规则进设置，默认值 = 已批准的优先规则（第 44 条）。
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lyric_on_island: bool,        // 词按钮（第 15 条：只留词按钮，无设置开关）
    pub island_color: String,         // #1A1A20
    pub island_opacity: f32,          // 0.95
    pub liquid_glass: bool,
    pub album_color: bool,            // 专辑自动变色，默认开
    pub greeting_text: String,        // 个性签名，空=自动问候（第 52 条）
    pub expand_mode: String,          // "click" | "hover"（第 30 条）
    pub island_offset_x: f32,         // 横向位置，只靠拖拽（第 60 条删滑杆）
    pub island_scale: f32,            // 0.85..=1.12 整体等比（第 49 条封顶）
    pub manual_city: String,          // 空=自动；填了完全覆盖（第 36/44/51 条）
    pub lyric_font_size: f32,         // 11..=20（第 38 条）
    pub album_color_intensity: f32,   // 0.3..=1.6（第 38 条）
    pub accent_follow: bool,          // 强调色跟随背景（第 41 条）
    pub manual_accent: String,
    pub elasticity: f32,              // 0..=1，默认 0.65（第 42 条）
    pub hotkey_overrides_fullscreen: bool, // 第 44 条
    pub warning_top_priority: bool,   // 预警>歌词（第 44 条）
    pub music_selector_lock: bool,    // 第 44 条
    pub first_run_done: bool,         // 第 37 条
    pub dismissed_warning: String,    // 第 39 条：同一条预警只上一次胶囊
    pub dismissed_warning_date: String,
    pub drag_position_enabled: bool,  // 第 54 条
    pub hotkey_text: String,          // 第 55 条
    pub recent_cities: Vec<String>,   // 第 51 条
    pub show_date_info: bool,         // 第 77 条
    pub show_battery: bool,           // 第 77 条
    pub volume: f32,
    pub brightness: f32,
    pub hotkey_mods: u32,             // MOD_ALT=1 CTRL=2 SHIFT=4 WIN=8（第 55 条）
    pub hotkey_vk: u32,               // 虚拟键码，默认空格 0x20
    pub autostart: bool,
    pub selected_music_app: String,   // 多音乐选择器锁定目标（第 4/44 条），空=自动
    pub glass_migrated: bool,         // 液态玻璃恢复迁移标记（旧设置默认关，一次性打开）
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lyric_on_island: true,
            island_color: "#1A1A20".into(),
            island_opacity: 0.95,
            liquid_glass: true,
            album_color: true,
            greeting_text: String::new(),
            expand_mode: "click".into(),
            island_offset_x: 0.0,
            island_scale: 1.0,
            manual_city: String::new(),
            lyric_font_size: 14.0,
            album_color_intensity: 1.0,
            accent_follow: true,
            manual_accent: "#4ADE80".into(),
            elasticity: 0.65,
            hotkey_overrides_fullscreen: true,
            warning_top_priority: true,
            music_selector_lock: true,
            first_run_done: false,
            dismissed_warning: String::new(),
            dismissed_warning_date: String::new(),
            drag_position_enabled: true,
            hotkey_text: "Ctrl+Shift+空格".into(),
            recent_cities: Vec::new(),
            show_date_info: true,
            show_battery: true,
            volume: 0.5,
            brightness: 0.7,
            hotkey_mods: 2 | 4,
            hotkey_vk: 0x20,
            autostart: false,
            selected_music_app: String::new(),
            glass_migrated: true,
        }
    }
}

fn file_path() -> PathBuf {
    // 与 C# 版 settings.json 分开存，骨架版不污染参照版设置
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("WindowsDecorator").join("settings-rust.json")
}

impl Settings {
    pub fn load() -> Self {
        let mut s: Self = std::fs::read_to_string(file_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // 旧版 Rust 设置 liquid_glass 默认关，Edward 反馈液态玻璃没了：
        // 无迁移标记的旧文件一次性打开，之后尊重用户开关
        if !s.glass_migrated {
            s.liquid_glass = true;
            s.glass_migrated = true;
            s.save();
        }
        s
    }
    pub fn save(&self) {
        let p = file_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &p); // 原子保存（C# 版同做法）
            }
        }
    }
}
