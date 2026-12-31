//! 媒体（SMTC）+ 歌词。歌词源顺序 QQ → 网易云 → LRCLIB（第 83 条），原文显示不转简繁。
#[derive(Clone, Default)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub lyric: String, // 当前行
    pub has_session: bool,
    pub cover: Vec<u8>, // SMTC 专辑封面 PNG/JPEG 字节（切歌刷新，第 73 条）
    pub album: String,
    pub sessions: Vec<(String, bool)>, // (app_id, playing) 多音乐选择器（第 4 条）
    pub lyric_start: f64,
    pub lyric_next: f64,
}

#[cfg(windows)]
pub fn poll_selected(selected: &str) -> MediaInfo {
    use windows::Media::Control::*;
    let mut info = MediaInfo::default();
    let Ok(manager) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .and_then(|op| op.get()) else { return info };
    // 优先音乐 App 会话（C# MediaService.GetSessionAsync），避免被浏览器等抢走；
    // 手动锁定选择器时只认锁定目标（第 4/44 条）
    let all: Vec<_> = manager.GetSessions().map(|ss| ss.into_iter().collect()).unwrap_or_default();
    for x in &all {
        let id = x.SourceAppUserModelId().map(|v| v.to_string()).unwrap_or_default();
        if is_music_app(&id) {
            let playing = x.GetPlaybackInfo().and_then(|pb| pb.PlaybackStatus())
                .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);
            info.sessions.push((id, playing));
        }
    }
    let session = all.iter()
        .find(|x| !selected.is_empty()
            && x.SourceAppUserModelId().map(|v| v.to_string()).unwrap_or_default() == selected)
        .or_else(|| all.iter().find(|x| is_music_app(
            &x.SourceAppUserModelId().map(|v| v.to_string()).unwrap_or_default())))
        .cloned()
        .or_else(|| manager.GetCurrentSession().ok());
    let Some(session) = session else { return info };
    info.has_session = true;
    if let Ok(id) = session.SourceAppUserModelId() {
        info.app = id.to_string();
    }
    if let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        info.title = props.Title().map(|s| s.to_string()).unwrap_or_default();
        info.artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
        info.album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();
        if let Ok(thumb) = props.Thumbnail() {
            if let Ok(stream) = thumb.OpenReadAsync().and_then(|op| op.get()) {
                use windows::Storage::Streams::{DataReader, InputStreamOptions};
                let size = stream.Size().unwrap_or(0) as u32;
                if size > 0 && size < 4_000_000 {
                    if let Ok(reader) = DataReader::CreateDataReader(&stream) {
                        if reader.LoadAsync(size).and_then(|op| op.get()).is_ok() {
                            let mut buf = vec![0u8; size as usize];
                            if reader.ReadBytes(&mut buf).is_ok() { info.cover = buf; }
                        }
                    }
                }
                let _ = InputStreamOptions::None;
            }
        }
    }
    if let Ok(pb) = session.GetPlaybackInfo() {
        if let Ok(st) = pb.PlaybackStatus() {
            info.playing = st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        }
    }
    if let Ok(tl) = session.GetTimelineProperties() {
        if let Ok(p) = tl.Position() { info.position_secs = p.Duration as f64 / 10_000_000.0; }
        if let Ok(d) = tl.EndTime() { info.duration_secs = d.Duration as f64 / 10_000_000.0; }
    }
    info
}

#[cfg(not(windows))]
pub fn poll_selected(selected: &str) -> MediaInfo { MediaInfo::default() }

pub fn is_music_app(app_id: &str) -> bool {
    let id = app_id.to_lowercase();
    id.contains("qqmusic") || id.contains("cloudmusic") || id.contains("netease")
        || id.contains("kugou") || id.contains("spotify")
}
pub fn friendly_app(app_id: &str) -> &'static str {
    let id = app_id.to_lowercase();
    if id.contains("qqmusic") { "QQ音乐" }
    else if id.contains("cloudmusic") || id.contains("netease") { "网易云音乐" }
    else if id.contains("kugou") { "酷狗音乐" }
    else if id.contains("spotify") { "Spotify" } else { "" }
}

#[cfg(windows)]
pub fn control_selected(action: &str, selected: &str) {
    use windows::Media::Control::*;
    let Ok(manager) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .and_then(|op| op.get()) else { return };
    let all: Vec<_> = manager.GetSessions().map(|ss| ss.into_iter().collect()).unwrap_or_default();
    let session = all.iter()
        .find(|x| !selected.is_empty()
            && x.SourceAppUserModelId().map(|v| v.to_string()).unwrap_or_default() == selected)
        .or_else(|| all.iter().find(|x| is_music_app(
            &x.SourceAppUserModelId().map(|v| v.to_string()).unwrap_or_default())))
        .cloned()
        .or_else(|| manager.GetCurrentSession().ok());
    let Some(session) = session else { return };
    let _ = match action {
        "play" => session.TryPlayAsync().map(|_| ()),
        "pause" => session.TryPauseAsync().map(|_| ()),
        "next" => session.TrySkipNextAsync().map(|_| ()),
        "prev" => session.TrySkipPreviousAsync().map(|_| ()),
        _ => Ok(()),
    };
}

#[cfg(not(windows))]
pub fn control_selected(_action: &str, _selected: &str) {}

// ---------- 歌词 ----------
pub struct LyricLine { pub t: f64, pub text: String }

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in lrc.lines() {
        let mut rest = line;
        let mut times = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            if let Some((m, s)) = tag.split_once(':') {
                if let (Ok(m), Ok(s)) = (m.parse::<f64>(), s.parse::<f64>()) {
                    times.push(m * 60.0 + s);
                }
            }
            rest = &rest[end + 1..];
        }
        let text = rest.trim().to_string();
        if !text.is_empty() {
            for t in times { out.push(LyricLine { t, text: text.clone() }); }
        }
    }
    out.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    out
}

pub fn current_line(lines: &[LyricLine], pos: f64) -> String {
    current_line_timed(lines, pos).0
}
/// 当前行 + 起止时间（第 45 条滚动速度按本行时长适配）
pub fn current_line_timed(lines: &[LyricLine], pos: f64) -> (String, f64, f64) {
    let mut cur = (String::new(), 0.0, 0.0);
    for (i, l) in lines.iter().enumerate() {
        if l.t <= pos + 0.2 {
            cur = (l.text.clone(), l.t, lines.get(i + 1).map(|n| n.t).unwrap_or(l.t + 5.0));
        } else { break; }
    }
    cur
}

fn get_text(url: &str) -> Option<String> {
    ureq::get(url)
        .set("User-Agent", "Mozilla/5.0")
        .set("Referer", "https://y.qq.com/")
        .timeout(std::time::Duration::from_secs(6))
        .call().ok()?.into_string().ok()
}

/// QQ 音乐优先（第 83 条）：smartbox 搜 mid → 歌词接口
fn fetch_qq(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
    let q = crate::weather::urlencode(&format!("{title} {artist}"));
    let search = get_text(&format!(
        "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?key={q}&format=json"))?;
    let v: serde_json::Value = serde_json::from_str(&search).ok()?;
    let mid = v["data"]["song"]["itemlist"][0]["mid"].as_str()?.to_string();
    let lyric = get_text(&format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={mid}&format=json&nobase64=1"))?;
    let v: serde_json::Value = serde_json::from_str(&lyric).ok()?;
    let lrc = v["lyric"].as_str()?;
    let lines = parse_lrc(lrc);
    if lines.is_empty() { None } else { Some(lines) }
}

fn fetch_netease(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
    let q = crate::weather::urlencode(&format!("{title} {artist}"));
    let search = get_text(&format!(
        "https://music.163.com/api/cloudsearch/pc?s={q}&type=1&limit=1"))?;
    let v: serde_json::Value = serde_json::from_str(&search).ok()?;
    let id = v["result"]["songs"][0]["id"].as_i64()?;
    let lyric = get_text(&format!("https://music.163.com/api/song/lyric?id={id}&lv=1"))?;
    let v: serde_json::Value = serde_json::from_str(&lyric).ok()?;
    let lines = parse_lrc(v["lrc"]["lyric"].as_str()?);
    if lines.is_empty() { None } else { Some(lines) }
}

fn fetch_lrclib(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
    let url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        crate::weather::urlencode(title), crate::weather::urlencode(artist));
    let text = get_text(&url)?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let lrc = v[0]["syncedLyrics"].as_str()?;
    let lines = parse_lrc(lrc);
    if lines.is_empty() { None } else { Some(lines) }
}

pub fn fetch_lyrics(title: &str, artist: &str) -> Vec<LyricLine> {
    fetch_qq(title, artist)
        .or_else(|| fetch_netease(title, artist))
        .or_else(|| fetch_lrclib(title, artist))
        .unwrap_or_default()
}
