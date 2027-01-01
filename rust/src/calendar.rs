//! 本地日历（第 77 条）：阳历/星期/农历/节日，全部本地算不联网。
//! 农历用 1900–2100 压缩表（与 C# ChineseLunisolarCalendar 同源算法）。

pub struct DateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub weekday: usize, // 0=星期日
}

/// 从 Unix 时间戳 + 本地时区偏移（骨架版固定 UTC+8，大陆用户；多时区见 MIGRATION.md）
pub fn now_local() -> DateTime {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
        + 8 * 3600;
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    // 1970-01-01 星期四
    let weekday = ((days + 4).rem_euclid(7)) as usize;
    let (year, month, day) = civil_from_days(days);
    DateTime {
        year,
        month,
        day,
        hour: (tod / 3600) as u32,
        minute: ((tod % 3600) / 60) as u32,
        second: (tod % 60) as u32,
        weekday,
    }
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((y + if m <= 2 { 1 } else { 0 }) as i32, m as u32, d as u32)
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub const WEEK: [&str; 7] = ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"];

// 农历压缩表 1900..=2100：低 4 位闰月，中间 12 位各月大小，最高位闰月大小
const LUNAR_INFO: [u32; 201] = [
    0x04bd8,0x04ae0,0x0a570,0x054d5,0x0d260,0x0d950,0x16554,0x056a0,0x09ad0,0x055d2,
    0x04ae0,0x0a5b6,0x0a4d0,0x0d250,0x1d255,0x0b540,0x0d6a0,0x0ada2,0x095b0,0x14977,
    0x04970,0x0a4b0,0x0b4b5,0x06a50,0x06d40,0x1ab54,0x02b60,0x09570,0x052f2,0x04970,
    0x06566,0x0d4a0,0x0ea50,0x06e95,0x05ad0,0x02b60,0x186e3,0x092e0,0x1c8d7,0x0c950,
    0x0d4a0,0x1d8a6,0x0b550,0x056a0,0x1a5b4,0x025d0,0x092d0,0x0d2b2,0x0a950,0x0b557,
    0x06ca0,0x0b550,0x15355,0x04da0,0x0a5b0,0x14573,0x052b0,0x0a9a8,0x0e950,0x06aa0,
    0x0aea6,0x0ab50,0x04b60,0x0aae4,0x0a570,0x05260,0x0f263,0x0d950,0x05b57,0x056a0,
    0x096d0,0x04dd5,0x04ad0,0x0a4d0,0x0d4d4,0x0d250,0x0d558,0x0b540,0x0b6a0,0x195a6,
    0x095b0,0x049b0,0x0a974,0x0a4b0,0x0b27a,0x06a50,0x06d40,0x0af46,0x0ab60,0x09570,
    0x04af5,0x04970,0x064b0,0x074a3,0x0ea50,0x06b58,0x055c0,0x0ab60,0x096d5,0x092e0,
    0x0c960,0x0d954,0x0d4a0,0x0da50,0x07552,0x056a0,0x0abb7,0x025d0,0x092d0,0x0cab5,
    0x0a950,0x0b4a0,0x0baa4,0x0ad50,0x055d9,0x04ba0,0x0a5b0,0x15176,0x052b0,0x0a930,
    0x07954,0x06aa0,0x0ad50,0x05b52,0x04b60,0x0a6e6,0x0a4e0,0x0d260,0x0ea65,0x0d530,
    0x05aa0,0x076a3,0x096d0,0x04afb,0x04ad0,0x0a4d0,0x1d0b6,0x0d250,0x0d520,0x0dd45,
    0x0b5a0,0x056d0,0x055b2,0x049b0,0x0a577,0x0a4b0,0x0aa50,0x1b255,0x06d20,0x0ada0,
    0x14b63,0x09370,0x049f8,0x04970,0x064b0,0x168a6,0x0ea50,0x06b20,0x1a6c4,0x0aae0,
    0x0a2e0,0x0d2e3,0x0c960,0x0d557,0x0d4a0,0x0da50,0x05d55,0x056a0,0x0a6d0,0x055d4,
    0x052d0,0x0a9b8,0x0a950,0x0b4a0,0x0b6a6,0x0ad50,0x055a0,0x0aba4,0x0a5b0,0x052b0,
    0x0b273,0x06930,0x07337,0x06aa0,0x0ad50,0x14b55,0x04b60,0x0a570,0x054e4,0x0d160,
    0x0e968,0x0d520,0x0daa0,0x16aa6,0x056d0,0x04ae0,0x0a9d4,0x0a2d0,0x0d150,0x0f252,
    0x0d520,
];

fn leap_month(y: i32) -> u32 { LUNAR_INFO[(y - 1900) as usize] & 0xf }
fn leap_days(y: i32) -> i64 {
    if leap_month(y) == 0 { 0 } else if LUNAR_INFO[(y - 1900) as usize] & 0x10000 != 0 { 30 } else { 29 }
}
fn month_days(y: i32, m: u32) -> i64 {
    if LUNAR_INFO[(y - 1900) as usize] & (0x10000 >> m) != 0 { 30 } else { 29 }
}
fn year_days(y: i32) -> i64 {
    let mut sum = 348i64;
    let mut bit = 0x8000u32;
    while bit > 0x8 {
        if LUNAR_INFO[(y - 1900) as usize] & bit != 0 { sum += 1; }
        bit >>= 1;
    }
    sum + leap_days(y)
}

/// 返回 (农历月, 农历日, 是否闰月)
pub fn lunar(dt: &DateTime) -> Option<(u32, u32, bool)> {
    if !(1900..=2100).contains(&dt.year) { return None; }
    // 1900-01-31 = 农历正月初一
    let mut offset = days_from_civil(dt.year, dt.month, dt.day) - days_from_civil(1900, 1, 31);
    let mut year = 1900;
    while offset >= year_days(year) {
        offset -= year_days(year);
        year += 1;
        if year > 2100 { return None; }
    }
    let leap = leap_month(year);
    let mut month = 1u32;
    let mut is_leap = false;
    loop {
        let md = if is_leap { leap_days(year) } else { month_days(year, month) };
        if offset < md { break; }
        offset -= md;
        if leap > 0 && month == leap && !is_leap {
            is_leap = true;
        } else {
            if is_leap { is_leap = false; }
            month += 1;
        }
    }
    Some((month, (offset + 1) as u32, is_leap))
}

const LUNAR_MONTHS: [&str; 12] = ["正月","二月","三月","四月","五月","六月","七月","八月","九月","十月","冬月","腊月"];

pub fn lunar_text(dt: &DateTime) -> String {
    match lunar(dt) {
        Some((m, d, leap)) => {
            let ones = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];
            let day = match d {
                1..=10 => format!("初{}", ones[d as usize]),
                11..=19 => format!("十{}", ones[(d - 10) as usize]),
                20 => "二十".into(),
                21..=29 => format!("廿{}", ones[(d - 20) as usize]),
                _ => "三十".into(),
            };
            format!("{}{}{}", if leap { "闰" } else { "" }, LUNAR_MONTHS[(m - 1) as usize], day)
        }
        None => String::new(),
    }
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}
/// 0=星期日
pub fn weekday_of(y: i32, m: u32, d: u32) -> usize {
    ((days_from_civil(y, m, d) + 4).rem_euclid(7)) as usize
}
pub fn lunar_ymd(y: i32, m: u32, d: u32) -> String {
    lunar_text(&DateTime { year: y, month: m, day: d, hour: 0, minute: 0, second: 0, weekday: 0 })
}
/// 日历格小字：节日优先，其次农历初一显月份、其余显农历日
pub fn cell_sub(y: i32, m: u32, d: u32) -> String {
    let dt = DateTime { year: y, month: m, day: d, hour: 0, minute: 0, second: 0, weekday: 0 };
    let fest = festival_text(&dt);
    if !fest.is_empty() { return fest.split(" · ").next().unwrap_or("").into(); }
    match lunar(&dt) {
        Some((lm, 1, leap)) => format!("{}{}", if leap { "闰" } else { "" }, LUNAR_MONTHS[(lm - 1) as usize]),
        Some((_, ld, _)) => {
            let ones = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];
            match ld {
                1..=10 => format!("初{}", ones[ld as usize]),
                11..=19 => format!("十{}", ones[(ld - 10) as usize]),
                20 => "二十".into(),
                21..=29 => format!("廿{}", ones[(ld - 20) as usize]),
                _ => "三十".into(),
            }
        }
        None => String::new(),
    }
}

pub fn festival_text(dt: &DateTime) -> String {
    let mut out: Vec<&str> = Vec::new();
    match (dt.month, dt.day) {
        (1, 1) => out.push("元旦"),
        (2, 14) => out.push("情人节"),
        (3, 8) => out.push("妇女节"),
        (5, 1) => out.push("劳动节"),
        (6, 1) => out.push("儿童节"),
        (10, 1) => out.push("国庆节"),
        (12, 25) => out.push("圣诞节"),
        _ => {}
    }
    if let Some((m, d, leap)) = lunar(dt) {
        if !leap {
            match (m, d) {
                (1, 1) => out.push("春节"),
                (1, 15) => out.push("元宵节"),
                (5, 5) => out.push("端午节"),
                (7, 7) => out.push("七夕"),
                (8, 15) => out.push("中秋节"),
                (9, 9) => out.push("重阳节"),
                (12, 8) => out.push("腊八节"),
                (12, 23) => out.push("小年"),
                _ => {}
            }
            // 除夕：腊月最后一天
            if m == 12 && d as i64 == month_days(dt.year, 12) && d >= 29 {
                // 简化判断：腊月廿九/三十且次日正月
                out.push("除夕");
            }
        }
    }
    out.join(" · ")
}
