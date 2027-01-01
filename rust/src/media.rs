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
    pub cover_changed: bool, // false=封面未变，UI 沿用旧封面（省每400ms全量克隆）
    pub cover: Vec<u8>, // SMTC 专辑封面 PNG/JPEG 字节（切歌刷新，第 73 条）
    pub album: String,
    pub sessions: Vec<(String, bool)>, // (app_id, playing) 多音乐选择器（第 4 条）
    pub lyric_start: f64,
    pub lyric_next: f64,
    pub lyric_no_lyrics: bool, // 确认无歌词才 true；加载中 false（展开页才显示纯音乐文案）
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
    if info.sessions.is_empty() { return info; } // 无音乐软件=无播放器，不拿浏览器会话顶替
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
            info.cover = read_cover(&thumb);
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
        // SMTC Position 是 LastUpdatedTime 时刻的值，不修正歌词恒慢一截。
        // 播放中按距今时长外推（封顶防陈旧时间戳跳飞）。
        if info.playing {
            if let Ok(lu) = tl.LastUpdatedTime() {
                // DateTime.UniversalTime: 100ns since 1601-01-01
                let now_100ns = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| (d.as_secs() as i64 + 11_644_473_600) * 10_000_000
                        + (d.subsec_nanos() / 100) as i64)
                    .unwrap_or(0);
                let delta = (now_100ns - lu.UniversalTime) as f64 / 10_000_000.0;
                if (0.0..=30.0).contains(&delta) {
                    info.position_secs += delta;
                    if info.duration_secs > 0.0 {
                        info.position_secs = info.position_secs.min(info.duration_secs);
                    }
                }
            }
        }
    }
    info
}


/// 对齐 C# ReadCoverAsync：GetInputStreamAt(0) 从头读、循环读满、不用 4MB 上限卡高清封面
#[cfg(windows)]
fn read_cover(thumb: &windows::Storage::Streams::IRandomAccessStreamReference) -> Vec<u8> {
    use windows::Storage::Streams::DataReader;
    let Ok(stream) = thumb.OpenReadAsync().and_then(|op| op.get()) else { return Vec::new() };
    let size = stream.Size().unwrap_or(0);
    if size == 0 || size > 16_000_000 { return Vec::new(); }
    let Ok(input) = stream.GetInputStreamAt(0) else { return Vec::new() };
    let Ok(reader) = DataReader::CreateDataReader(&input) else { return Vec::new() };
    let mut buf = vec![0u8; size as usize];
    let mut off = 0usize;
    while off < buf.len() {
        let want = (buf.len() - off).min(65_536) as u32;
        let loaded = reader.LoadAsync(want).and_then(|op| op.get()).unwrap_or(0);
        if loaded == 0 { break; }
        let take = (loaded as usize).min(buf.len() - off);
        if reader.ReadBytes(&mut buf[off..off + take]).is_err() { break; }
        off += take;
    }
    if off == buf.len() { buf } else { Vec::new() }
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
        // 特殊字符清洗（偶发问号排查）：BOM/零宽/控制符/替换符/私用区
        // 字符无字形必变 ?，源头剔除；HTML 实体还原常见几个。
        let cleaned: String = rest.chars()
            .filter(|c| !matches!(c, '\u{feff}' | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{fffd}')
                && !c.is_control()
                && !('\u{e000}'..='\u{f8ff}').contains(c))
            .collect();
        let text = cleaned.replace("&amp;", "&").replace("&quot;", "\"")
            .replace("&#39;", "'").replace("&apos;", "'")
            .trim().to_string();
        let credit = ["词：", "曲：", "编曲：", "制作人：", "混音：", "母带：", "录音：",
                      "和声：", "吉他：", "贝斯：", "鼓：", "弦乐：", "OP：", "SP：",
                      "词:", "曲:", "编曲:", "制作人:"]
            .iter().any(|p| text.starts_with(p));
        if !text.is_empty() && !credit {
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

fn get_text(url: &str, referer: &str) -> Option<String> {
    match crate::weather::agent().get(url)
        .set("User-Agent", "Mozilla/5.0")
        .set("Referer", referer)
        .call()
    {
        Ok(resp) => resp.into_string().ok(),
        Err(e) => { eprintln!("[lyric] GET {url} failed: {e}"); None }
    }
}

fn first_artist(artist: &str) -> &str {
    artist.split(['/', '、', ',']).next().unwrap_or(artist).trim()
}

/// QQ 音乐优先（第 83 条）：smartbox 搜 mid → 歌词接口
fn fetch_qq(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
    let q = crate::weather::urlencode(&format!("{title} {}", first_artist(artist)));
    let search = get_text(&format!(
        "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?is_xml=0&format=json&key={q}"),
        "https://y.qq.com/")?;
    let v: serde_json::Value = serde_json::from_str(&search).ok()?;
    let items = v["data"]["song"]["itemlist"].as_array()?;
    if items.is_empty() { return None; }
    // 对齐 C#：优先歌名互含的匹配，别拿伴奏/翻唱第一条
    let mid = items.iter()
        .find(|it| {
            let name = it["name"].as_str().unwrap_or("");
            !name.is_empty() && (name.contains(title) || title.contains(name))
        })
        .or_else(|| items.first())
        .and_then(|it| it["mid"].as_str())?.to_string();
    if mid.is_empty() { return None; }
    let lyric = get_text(&format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={mid}&format=json&nobase64=1"),
        "https://y.qq.com/")?;
    let v: serde_json::Value = serde_json::from_str(&lyric).ok()?;
    let lrc = v["lyric"].as_str()?;
    if lrc.trim().is_empty() { return None; }
    let lines = parse_lrc(lrc);
    if lines.is_empty() { None } else { Some(lines) }
}

fn fetch_netease(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
    let q = crate::weather::urlencode(&format!("{title} {}", first_artist(artist)));
    let search = get_text(&format!(
        "https://music.163.com/api/cloudsearch/pc?s={q}&type=1&limit=5"),
        "https://music.163.com/")?;
    let v: serde_json::Value = serde_json::from_str(&search).ok()?;
    let songs = v["result"]["songs"].as_array()?;
    // 对齐 C#：逐首试到有歌词为止
    for song in songs {
        let Some(id) = song["id"].as_i64() else { continue };
        let Some(lyric) = get_text(&format!(
            "https://music.163.com/api/song/lyric?id={id}&lv=1&kv=1&tv=-1"),
            "https://music.163.com/") else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&lyric) else { continue };
        let Some(lrc) = v["lrc"]["lyric"].as_str() else { continue };
        if lrc.trim().is_empty() { continue; }
        let lines = parse_lrc(lrc);
        if !lines.is_empty() { return Some(lines); }
    }
    None
}

fn fetch_lrclib(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
    let url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        crate::weather::urlencode(title),
        crate::weather::urlencode(first_artist(artist)));
    let text = get_text(&url, "https://lrclib.net/")?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    // 对齐 C#：遍历找第一条有 syncedLyrics 的
    for item in v.as_array()? {
        let Some(lrc) = item["syncedLyrics"].as_str() else { continue };
        if lrc.trim().is_empty() { continue; }
        let lines = parse_lrc(lrc);
        if !lines.is_empty() { return Some(lines); }
    }
    None
}

pub fn fetch_lyrics(title: &str, artist: &str) -> Vec<LyricLine> {
    fetch_qq(title, artist)
        .or_else(|| fetch_netease(title, artist))
        .or_else(|| fetch_lrclib(title, artist))
        .unwrap_or_default()
}
