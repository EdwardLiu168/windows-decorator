//! 天气（第 20/21/26/66/76 条）：晴川观象优先（token 构建时注入，绝不进源码），
//! 失败自动 Open-Meteo 兜底；AQI/日出日落等补充每次都拉（第 66 条）。
use serde_json::Value;

#[derive(Clone, Default)]
pub struct HourItem { pub time: String, pub temp: f32, pub code: i32, pub precip_prob: f32, pub wind: f32 }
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

fn get_json(url: &str, token: Option<&str>) -> Option<Value> {
    let mut req = ureq::get(url).timeout(std::time::Duration::from_secs(8));
    if let Some(t) = token { req = req.set("Authorization", &format!("Bearer {t}")); }
    req.call().ok()?.into_json().ok()
}

fn f(v: &Value) -> f32 {
    v.as_f64().map(|x| x as f32)
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.0)
}
fn s(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }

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
    let now = data.get("now")?;
    let mut w = Weather {
        city: city.to_string(),
        temp: f(&now["temp"]),
        feels: f(&now["feels_like"]),
        text: s(&now["text"]),
        humidity: f(&now["humidity"]),
        wind_dir: s(&now["wind_dir"]),
        wind_scale: s(&now["wind_scale"]),
        pressure: f(&now["pressure"]),
        source: "晴川观象".into(),
        ..Default::default()
    };
    if w.text.is_empty() { return None; }
    w.code = text_code(&w.text);
    if let Some(ws) = data.get("warnings").and_then(|x| x.as_array()) {
        if let Some(first) = ws.first() {
            let t = s(&first["title"]);
            w.warning = Some(if t.is_empty() { s(&first["text"]) } else { t });
        }
    }
    if let Some(hs) = data.get("hourly").and_then(|x| x.as_array()) {
        w.hourly = hs.iter().take(24).map(|h| HourItem {
            time: s(&h["time"]), temp: f(&h["temp"]),
            code: text_code(&s(&h["text"])), precip_prob: f(&h["precip_prob"]),
            wind: f(&h["wind_speed"]),
        }).collect();
    }
    if let Some(ds) = data.get("daily").and_then(|x| x.as_array()) {
        w.daily = ds.iter().take(7).map(|d| DayItem {
            date: s(&d["date"]), code: text_code(&s(&d["text_day"])),
            lo: f(&d["temp_min"]), hi: f(&d["temp_max"]),
        }).collect();
    }
    // 生活建议结论式：「穿衣较冷 · 不用带伞 · 防晒强」（第 76 条）
    if let Some(idx) = data.get("life_indices").and_then(|x| x.as_array()) {
        let parts: Vec<String> = idx.iter().take(5).filter_map(|i| {
            let name = s(&i["name"]); let level = s(&i["level"]);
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
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,surface_pressure,wind_speed_10m,wind_direction_10m\
         &hourly=temperature_2m,weather_code,precipitation_probability,wind_speed_10m\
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
        wind_scale: format!("{}km/h", f(&cur["wind_speed_10m"]) as i32),
        source: "Open-Meteo".into(),
        ..Default::default()
    };
    if let Some(d) = v.get("daily") {
        let dates = d["time"].as_array().cloned().unwrap_or_default();
        for i in 0..dates.len().min(7) {
            w.daily.push(DayItem {
                date: s(&dates[i]),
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
        // 从当前小时起 24 条（骨架版取前 24，逐时对齐细化见 MIGRATION.md）
        for i in 0..times.len().min(24) {
            w.hourly.push(HourItem {
                time: s(&times[i]).chars().skip(11).take(5).collect(),
                temp: f(&h["temperature_2m"][i]),
                code: h["weather_code"][i].as_i64().unwrap_or(2) as i32,
                precip_prob: f(&h["precipitation_probability"][i]),
                wind: f(&h["wind_speed_10m"][i]),
            });
        }
    }
    // AQI 补充（第 66 条：每次都拉，不许空卡）
    let aq_url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat}&longitude={lon}&current=us_aqi&timezone=Asia%2FShanghai"
    );
    if let Some(aq) = get_json(&aq_url, None) {
        w.aqi = aq["current"]["us_aqi"].as_f64().map(|x| x as f32);
    }
    if w.advice.is_empty() {
        let umbrella = if matches!(code, 51..=67 | 80..=82 | 95..=99) { "记得带伞" } else { "不用带伞" };
        let dress = if w.temp < 5.0 { "穿衣寒冷" } else if w.temp < 15.0 { "穿衣较冷" }
            else if w.temp < 25.0 { "穿衣舒适" } else { "穿衣炎热" };
        w.advice = format!("{dress} · {umbrella}");
    }
    Some(w)
}

/// manual_city 空 = 自动（骨架版默认武汉兜底，系统定位见 MIGRATION.md）；填了完全覆盖（第 44 条）
pub fn fetch(manual_city: &str) -> Option<Weather> {
    let city = if manual_city.trim().is_empty() { "武汉" } else { manual_city.trim() };
    let (lat, lon, name) = geocode(city).unwrap_or((30.5928, 114.3055, "武汉".into()));
    if let Some(mut w) = fetch_qingchuan(city) {
        // 晴川缺 AQI/日出日落/UV：Open-Meteo 补充（第 66 条）
        if let Some(sup) = fetch_open_meteo(lat, lon, &name) {
            w.aqi = sup.aqi; w.uv = sup.uv;
            w.sunrise = sup.sunrise; w.sunset = sup.sunset;
            if w.hourly.is_empty() { w.hourly = sup.hourly; }
            if w.daily.is_empty() { w.daily = sup.daily; }
        }
        return Some(w);
    }
    fetch_open_meteo(lat, lon, &name)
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
