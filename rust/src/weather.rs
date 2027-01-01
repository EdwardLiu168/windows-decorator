//! 天气（第 20/21/26/66/76 条）：晴川观象优先（token 构建时注入，绝不进源码），
//! 失败自动 Open-Meteo 兜底；AQI/日出日落等补充每次都拉（第 66 条）。
use serde_json::Value;

#[derive(Clone, Default)]
pub struct HourItem { pub time: String, pub temp: f32, pub code: i32, pub precip_prob: f32, pub wind: f32, pub hour: u32 }
#[derive(Clone, Default)]
pub struct DayItem { pub date: String, pub code: i32, pub lo: f32, pub hi: f32 }
#[derive(Clone, Default)]
pub struct Weather {
    pub city: String,
    pub temp: f32,
    pub feels: f32,
    pub text: String,
    pub code: i32, // WMO code（晴川文本映射过来）
    pub humidity: f32,
    pub wind_dir: String,
    pub wind_scale: String,
    pub pressure: f32,
    pub aqi: Option<f32>,
    pub uv: Option<f32>,
    pub sunrise: String,
    pub sunset: String,
    pub warning: Option<String>, // 官方预警（晴川 warnings）
    pub advice: String,          // 生活建议结论式（第 76 条）
    pub visibility_km: Option<f32>,
    pub precip_mm: Option<f32>,
    pub cloud_pct: Option<f32>,
    pub gust_kmh: Option<f32>,
    pub pm25: Option<f32>,
    pub hourly: Vec<HourItem>,
    pub daily: Vec<DayItem>,
    pub source: String,
}

pub fn code_text(code: i32) -> &'static str {
    match code {
        0 => "晴", 1 => "晴", 2 => "多云", 3 => "阴",
        45 | 48 => "雾", 51 | 53 | 55 => "毛毛雨",
        61 | 63 | 65 | 80 | 81 | 82 => "雨",
        66 | 67 => "冻雨", 71 | 73 | 75 | 77 | 85 | 86 => "雪",
        95 | 96 | 99 => "雷阵雨", _ => "多云",
    }
}

fn text_code(t: &str) -> i32 {
    if t.contains('雷') { 95 } else if t.contains('雪') { 71 }
    else if t.contains('雾') || t.contains('霾') { 45 }
    else if t.contains('雨') { 61 } else if t.contains('阴') { 3 }
    else if t.contains("多云") { 2 } else if t.contains('晴') { 0 } else { 2 }
}

/// 全局 HTTP Agent：系统 SChannel TLS（native-tls 注入；不注入快捷调用永不选用，
/// 曾导致所有 https 必失败）+ 系统代理（对齐 C# HttpClient 默认走系统代理；
/// ureq 只读环境变量，故手动读 WinINET 注册表 ProxyEnable/ProxyServer）。
pub fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        // native-tls 必须手动注入 Agent（ureq 快捷调用永不选用它，
        // 旧版没注入导致所有 https 必失败：天气/歌词全取不到）
        let mut b = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(8))
            .try_proxy_from_env(true);
        if let Ok(connector) = native_tls::TlsConnector::new() {
            b = b.tls_connector(std::sync::Arc::new(connector));
        }
        if let Some(proxy) = system_proxy() {
            if let Ok(px) = ureq::Proxy::new(proxy) { b = b.proxy(px); }
        }
        b.build()
    })
}

#[cfg(windows)]
fn system_proxy() -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::*;
    unsafe {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let mut key = HKEY::default();
        let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), 0, KEY_READ, &mut key).is_err() {
            return None;
        }
        let read = |name: &str| -> Option<Vec<u8>> {
            let n = wide(name);
            let mut len = 0u32;
            if RegQueryValueExW(key, PCWSTR(n.as_ptr()), None, None, None, Some(&mut len)).is_err() {
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            if RegQueryValueExW(key, PCWSTR(n.as_ptr()), None, None,
                                Some(buf.as_mut_ptr()), Some(&mut len)).is_err() {
                return None;
            }
            buf.truncate(len as usize);
            Some(buf)
        };
        let enabled = read("ProxyEnable")
            .map(|b| b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) != 0)
            .unwrap_or(false);
        let server = if enabled {
            read("ProxyServer").map(|b| {
                let u16s: Vec<u16> = b.chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&u16s).trim_end_matches('\0').to_string()
            })
        } else { None };
        let _ = RegCloseKey(key);
        // ProxyServer 可能是 "host:port" 或 "http=host:port;https=host:port"
        let server = server?;
        let pick = if server.contains('=') {
            server.split(';').find_map(|kv| {
                let (k, v) = kv.split_once('=')?;
                if k.trim() == "https" || k.trim() == "http" { Some(v.trim().to_string()) } else { None }
            })?
        } else { server };
        if pick.is_empty() { None }
        else if pick.contains("://") { Some(pick) }
        else { Some(format!("http://{pick}")) }
    }
}
#[cfg(not(windows))]
fn system_proxy() -> Option<String> { None }

fn get_json(url: &str, token: Option<&str>) -> Option<Value> {
    let mut req = agent().get(url)
        .set("User-Agent", "Mozilla/5.0 WindowsDecorator");
    if let Some(t) = token { req = req.set("Authorization", &format!("Bearer {t}")); }
    match req.call() {
        Ok(resp) => resp.into_json().ok(),
        Err(e) => { eprintln!("[weather] GET {url} failed: {e}"); None }
    }
}

fn f(v: &Value) -> f32 {
    v.as_f64().map(|x| x as f32)
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.0)
}
fn s(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }
fn pick<'a>(v: &'a Value, names: &[&str]) -> Option<&'a Value> {
    names.iter().find_map(|n| v.get(n)).filter(|x| !x.is_null())
}
fn pick_s(v: &Value, names: &[&str]) -> String {
    pick(v, names).map(|x| x.as_str().map(|t| t.to_string()).unwrap_or_else(|| x.to_string())).unwrap_or_default()
}
fn pick_f(v: &Value, names: &[&str]) -> f32 { pick(v, names).map(f).unwrap_or(0.0) }

/// 晴川观象：token 由构建环境 QC_METEO_TOKEN 注入（option_env），源码无 token。
fn fetch_qingchuan(city: &str) -> Option<Weather> {
    let token = option_env!("QC_METEO_TOKEN")?;
    if token.is_empty() { return None; }
    let url = format!(
        "https://meteo.weishenai.cn/api/v1/meteo/weather?city={}&days=7&hours=24",
        urlencode(city)
    );
    let v = get_json(&url, Some(token))?;
    let data = v.get("data").unwrap_or(&v);
    let now = pick(data, &["now", "current", "realtime"]).unwrap_or(data);
    let mut w = Weather {
        city: city.to_string(),
        temp: pick_f(now, &["temp", "temperature", "temp_c"]),
        feels: pick_f(now, &["feels_like", "feelsLike", "apparent_temperature", "feel_temp"]),
        text: pick_s(now, &["text", "weather", "condition", "desc"]),
        humidity: pick_f(now, &["humidity", "relative_humidity"]),
        wind_dir: pick_s(now, &["wind_dir", "wind_direction", "windDir"]),
        wind_scale: pick_s(now, &["wind_scale", "wind_level"]),
        pressure: pick_f(now, &["pressure", "pressure_hpa"]),
        source: "晴川观象".into(),
        ..Default::default()
    };
    if w.text.is_empty() { return None; }
    w.code = text_code(&w.text);
    if let Some(ws) = pick(data, &["warnings", "warning", "alerts", "alert"]) {
        if let Some(first) = ws.as_array().and_then(|a| a.first()) {
            let mut t = if first.is_string() { s(first) }
                else { pick_s(first, &["title", "headline", "name", "text", "type"]) };
            if !t.is_empty() && !t.contains("预警") { t += "预警"; }
            if !t.is_empty() { w.warning = Some(t); }
        } else if ws.is_string() && !s(ws).is_empty() {
            w.warning = Some(s(ws));
        }
    }
    if let Some(loc) = data.get("location") {
        let n = pick_s(loc, &["display_name", "name", "city"]);
        if !n.is_empty() { w.city = n; }
    }
    if let Some(hs) = pick(data, &["hourly", "hours", "hourly_forecast"]).and_then(|x| x.as_array()) {
        w.hourly = hs.iter().take(24).enumerate().map(|(i, h)| HourItem {
            time: if i == 0 { "现在".into() } else {
                let t = pick_s(h, &["time", "hour", "fx_time", "datetime"]);
                t.get(11..13).and_then(|hh| hh.parse::<u32>().ok()).map(|hh| format!("{hh}:00")).unwrap_or(t)
            },
            temp: pick_f(h, &["temp", "temperature"]),
            code: text_code(&pick_s(h, &["text", "weather", "condition"])),
            precip_prob: pick_f(h, &["precip_prob", "pop", "precipitation_probability"]),
            wind: pick_f(h, &["wind_speed_kmh", "wind_speed"]),
            hour: pick_s(h, &["time", "hour", "fx_time", "datetime"]).get(11..13)
                .and_then(|x| x.parse().ok()).unwrap_or(12),
        }).collect();
    }
    if let Some(ds) = pick(data, &["daily", "days", "daily_forecast", "forecast"]).and_then(|x| x.as_array()) {
        w.daily = ds.iter().take(7).enumerate().map(|(i, d)| DayItem {
            date: if i == 0 { "今天".into() } else { pick_s(d, &["date", "fx_date", "day"]) },
            code: text_code(&pick_s(d, &["text_day", "text", "weather", "condition"])),
            lo: pick_f(d, &["temp_min", "min", "low", "temp_low"]),
            hi: pick_f(d, &["temp_max", "max", "high", "temp_high"]),
        }).collect();
    }
    // 生活建议结论式：「穿衣较冷 · 不用带伞 · 防晒强」（第 76 条）
    if let Some(idx) = pick(data, &["life_indices", "indices", "life_index"]).and_then(|x| x.as_array()) {
        let parts: Vec<String> = idx.iter().take(5).filter_map(|i| {
            let name = pick_s(i, &["name", "title"]); let level = pick_s(i, &["level", "category", "text", "desc"]);
            if name.is_empty() || level.is_empty() { None }
            else if name.contains('伞') && (level.contains("不带") || level.contains("无需")) {
                Some("不用带伞".into())
            } else { Some(format!("{name}{level}")) }
        }).collect();
        w.advice = parts.join(" · ");
    }
    Some(w)
}

fn geocode(city: &str) -> Option<(f64, f64, String)> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=zh",
        urlencode(city)
    );
    let v = get_json(&url, None)?;
    let r = v.get("results")?.as_array()?.first()?;
    Some((r["latitude"].as_f64()?, r["longitude"].as_f64()?,
          r["name"].as_str().unwrap_or(city).to_string()))
}

fn fetch_open_meteo(lat: f64, lon: f64, city: &str) -> Option<Weather> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,surface_pressure,wind_speed_10m,wind_direction_10m,wind_gusts_10m,cloud_cover,precipitation\
         &hourly=temperature_2m,weather_code,precipitation_probability,wind_speed_10m,visibility\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max\
         &timezone=Asia%2FShanghai&forecast_days=7"
    );
    let v = get_json(&url, None)?;
    let cur = v.get("current")?;
    let code = cur["weather_code"].as_i64().unwrap_or(2) as i32;
    let mut w = Weather {
        city: city.to_string(),
        temp: f(&cur["temperature_2m"]),
        feels: f(&cur["apparent_temperature"]),
        text: code_text(code).into(),
        code,
        humidity: f(&cur["relative_humidity_2m"]),
        pressure: f(&cur["surface_pressure"]),
        wind_dir: ["北风","东北风","东风","东南风","南风","西南风","西风","西北风"]
            [(((f(&cur["wind_direction_10m"]) + 22.5) / 45.0) as usize) % 8].into(),
        wind_scale: format!("{}km/h", f(&cur["wind_speed_10m"]) as i32),
        gust_kmh: cur["wind_gusts_10m"].as_f64().map(|x| x as f32),
        cloud_pct: cur["cloud_cover"].as_f64().map(|x| x as f32),
        precip_mm: cur["precipitation"].as_f64().map(|x| x as f32),
        source: "Open-Meteo".into(),
        ..Default::default()
    };
    if let Some(d) = v.get("daily") {
        let dates = d["time"].as_array().cloned().unwrap_or_default();
        for i in 0..dates.len().min(7) {
            w.daily.push(DayItem {
                date: if i == 0 { "今天".into() } else { s(&dates[i]) },
                code: d["weather_code"][i].as_i64().unwrap_or(2) as i32,
                lo: f(&d["temperature_2m_min"][i]),
                hi: f(&d["temperature_2m_max"][i]),
            });
        }
        w.sunrise = s(&d["sunrise"][0]).chars().skip(11).take(5).collect();
        w.sunset = s(&d["sunset"][0]).chars().skip(11).take(5).collect();
        w.uv = d["uv_index_max"][0].as_f64().map(|x| x as f32);
    }
    if let Some(h) = v.get("hourly") {
        let times = h["time"].as_array().cloned().unwrap_or_default();
        let cur_h = s(&cur["time"]).get(11..13).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
        for (n, i) in (cur_h..times.len().min(cur_h + 24)).enumerate() {
            w.hourly.push(HourItem {
                time: if n == 0 { "现在".into() } else { format!("{}:00", s(&times[i]).get(11..13).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0)) },
                temp: f(&h["temperature_2m"][i]),
                code: h["weather_code"][i].as_i64().unwrap_or(2) as i32,
                precip_prob: f(&h["precipitation_probability"][i]),
                wind: f(&h["wind_speed_10m"][i]),
                hour: s(&times[i]).get(11..13).and_then(|x| x.parse().ok()).unwrap_or(12),
            });
        }
    }
    if let Some(h) = v.get("hourly") {
        let cur_h = s(&cur["time"]).get(11..13).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
        w.visibility_km = h["visibility"][cur_h].as_f64().map(|x| x as f32 / 1000.0);
    }
    // AQI 补充（第 66 条：每次都拉，不许空卡）
    let aq_url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat}&longitude={lon}&current=us_aqi,pm2_5&timezone=Asia%2FShanghai"
    );
    if let Some(aq) = get_json(&aq_url, None) {
        w.aqi = aq["current"]["us_aqi"].as_f64().map(|x| x as f32);
        w.pm25 = aq["current"]["pm2_5"].as_f64().map(|x| x as f32);
    }
    if w.advice.is_empty() {
        let umbrella = if matches!(code, 51..=67 | 80..=82 | 95..=99) { "记得带伞" } else { "不用带伞" };
        let dress = if w.temp < 5.0 { "穿衣寒冷" } else if w.temp < 15.0 { "穿衣较冷" }
            else if w.temp < 25.0 { "穿衣舒适" } else { "穿衣炎热" };
        w.advice = format!("{dress} · {umbrella}");
    }
    Some(w)
}

/// 系统定位优先（对照 C# WeatherService.LocateAsync）：Windows Geolocator
/// （WiFi 定位，需系统定位权限）→ BigDataCloud 反查城市名；失败才 IP 兜底。
#[cfg(windows)]
fn system_locate() -> Option<(f64, f64, String)> {
    use windows::Devices::Geolocation::Geolocator;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let geo = Geolocator::new().ok()?;
    // windows crate 只暴露无参版（C# 用 1h 缓存/8s 超时版）；天气在后台线程拉，
    // 系统定位慢只延迟天气首屏，不阻塞 UI，失败/无权限走 IP 兜底
    let pos = geo.GetGeopositionAsync().ok()?.get().ok()?;
    let point = pos.Coordinate().ok()?.Point().ok()?.Position().ok()?;
    let (lat, lon) = (point.Latitude, point.Longitude);
    if lat == 0.0 && lon == 0.0 { return None; }
    let city = get_json(&format!(
        "https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={lat}&longitude={lon}&localityLanguage=zh"),
        None)
        .and_then(|v| v["city"].as_str().map(|c| c.to_string()))
        .unwrap_or_default();
    eprintln!("[weather] system locate {lat:.3},{lon:.3} {city}");
    Some((lat, lon, city))
}
#[cfg(not(windows))]
fn system_locate() -> Option<(f64, f64, String)> { None }

/// 自动定位：系统定位优先、IP 兜底（代理下 IP 可能偏到外地），
/// 手动城市完全覆盖（36/44 条）。全失败才武汉兜底。
fn auto_locate() -> Option<(f64, f64, String)> {
    system_locate().or_else(ip_locate)
}
fn ip_locate() -> Option<(f64, f64, String)> {
    let v = get_json("http://ip-api.com/json/?lang=zh-CN&fields=status,city,lat,lon", None)?;
    if v["status"].as_str() != Some("success") { return None; }
    Some((v["lat"].as_f64()?, v["lon"].as_f64()?,
          v["city"].as_str().unwrap_or("").to_string()))
}

/// 城市搜索结果列表（第 51 条）：Open-Meteo geocoding 8 条
pub fn search_cities(q: &str) -> Vec<String> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=zh",
        urlencode(q));
    let Some(v) = get_json(&url, None) else { return Vec::new() };
    v.get("results").and_then(|r| r.as_array()).map(|arr| {
        arr.iter().filter_map(|r| {
            let name = r["name"].as_str()?;
            let admin = r["admin1"].as_str().unwrap_or("");
            Some(if admin.is_empty() || admin == name { name.to_string() }
                 else { format!("{name}（{admin}）") })
        }).collect()
    }).unwrap_or_default()
}

pub fn fetch(manual_city: &str) -> Option<Weather> {
    let manual = manual_city.trim();
    // 搜索结果带（省份）后缀时取城市名本体
    let manual_name = manual.split('（').next().unwrap_or(manual);
    let (city_owned, lat, lon, name) = if !manual.is_empty() {
        let (lat, lon, name) = if manual_name == "武汉" || manual_name == "武汉市" {
            (30.5928, 114.3055, "武汉市".to_string())
        } else {
            geocode(manual_name).unwrap_or((30.5928, 114.3055, manual_name.to_string()))
        };
        (manual_name.to_string(), lat, lon, name)
    } else if let Some((lat, lon, city)) = auto_locate() {
        if city.is_empty() { ("武汉".into(), 30.5928, 114.3055, "武汉市".into()) }
        else { (city.clone(), lat, lon, city) }
    } else {
        ("武汉".into(), 30.5928, 114.3055, "武汉市".into())
    };
    let city = city_owned.as_str();
    // 晴川与 Open-Meteo 补充并行拉（C# 版串行但有缓存；并行避免首屏等两轮）
    let (qc, sup) = std::thread::scope(|sc| {
        let a = sc.spawn(|| fetch_qingchuan(city));
        let b = sc.spawn(|| fetch_open_meteo(lat, lon, &name));
        (a.join().unwrap_or(None), b.join().unwrap_or(None))
    });
    if let Some(mut w) = qc {
        if let Some(sup) = sup {
            w.aqi = sup.aqi; w.uv = sup.uv;
            w.visibility_km = sup.visibility_km; w.precip_mm = sup.precip_mm;
            w.cloud_pct = sup.cloud_pct; w.gust_kmh = sup.gust_kmh; w.pm25 = sup.pm25;
            w.sunrise = sup.sunrise; w.sunset = sup.sunset;
            if w.wind_dir.is_empty() { w.wind_dir = sup.wind_dir; }
            if w.wind_scale.is_empty() { w.wind_scale = sup.wind_scale; }
            if w.hourly.is_empty() { w.hourly = sup.hourly; }
            if w.daily.is_empty() { w.daily = sup.daily; }
            if w.advice.is_empty() { w.advice = sup.advice; }
        }
        return Some(w);
    }
    sup
}

pub fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
