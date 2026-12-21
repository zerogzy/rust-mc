//! os.date / os.time / os.day / os.epoch 用的现实时间（OSAPI + LuaDateTime）。

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// 本地时区比 UTC 快多少秒（含夏令时）。
#[cfg(windows)]
pub fn local_offset() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    unsafe {
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let r = GetTimeZoneInformation(&mut tz);
        let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
        -(bias as i64) * 60
    }
}

#[cfg(not(windows))]
pub fn local_offset() -> i64 {
    0
}

/// 1970-01-01 起第几天 → (年, 月, 日)。
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    // 月份可以越界（LocalDateTime.of 不行，但这里只在合法时用）
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

/// 拆开的时间。
pub struct Tm {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
    /// ISO：星期一 = 1 … 星期日 = 7
    pub dow: u32,
    pub yday: u32,
}

pub fn split(secs: i64) -> Tm {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (year, month, day) = civil(days);
    let dow = ((days + 3).rem_euclid(7) + 1) as u32;
    let yday = (days - days_from_civil(year, 1, 1) + 1) as u32;
    Tm { year, month, day, hour: (rem / 3600) as u32, min: (rem / 60 % 60) as u32, sec: (rem % 60) as u32, dow, yday }
}

/// OSAPI.getTimeForCalendar：小时 + 分/60 + 秒/3600（float）。
pub fn hours(secs: i64) -> f64 {
    let t = split(secs);
    let mut h = t.hour as f32;
    h += t.min as f32 / 60.0;
    h += t.sec as f32 / (60.0 * 60.0);
    h as f64
}

/// OSAPI.getDayForCalendar：1970 年起的天数 + 今年第几天。
pub fn day_number(secs: i64) -> i64 {
    let t = split(secs);
    (1970..t.year).map(|y| if leap(y) { 366 } else { 365 }).sum::<i64>() + t.yday as i64
}

/// WeekFields 的“第几周”（first = 一周从星期几开始，ISO 星期一 = 1；min = 第一周至少几天）。
fn week_of_year(t: &Tm, first: u32, min: u32) -> i64 {
    let dow0 = (t.dow as i64 - first as i64).rem_euclid(7);
    let jan1 = (dow0 - (t.yday as i64 - 1)).rem_euclid(7);
    (t.yday as i64 - 1 + jan1) / 7 + if 7 - jan1 >= min as i64 { 1 } else { 0 }
}

/// ISO 周年和第几周。
fn iso_week(t: &Tm) -> (i64, i64) {
    let w = (t.yday as i64 - t.dow as i64 + 10) / 7;
    let weeks = |y: i64| {
        let p = |y: i64| (y + y / 4 - y / 100 + y / 400) % 7;
        if p(y) == 4 || p(y - 1) == 3 { 53 } else { 52 }
    };
    if w < 1 {
        (t.year - 1, weeks(t.year - 1))
    } else if w > weeks(t.year) {
        (t.year + 1, 1)
    } else {
        (t.year, w)
    }
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// LuaDateTime.format。
pub fn format(fmt: &[u8], t: &Tm, offset: i64, out: &mut Vec<u8>) -> Result<(), String> {
    let mut i = 0;
    while i < fmt.len() {
        let c = fmt[i];
        i += 1;
        if c != b'%' {
            out.push(c);
            continue;
        }
        if i >= fmt.len() {
            break;
        }
        let c = fmt[i];
        i += 1;
        let mut put = |s: String| out.extend_from_slice(s.as_bytes());
        match c {
            b'%' => put("%".into()),
            b'a' => put(DAYS[t.dow as usize - 1][..3].into()),
            b'A' => put(DAYS[t.dow as usize - 1].into()),
            b'b' | b'h' => put(MONTHS[t.month as usize - 1][..3].into()),
            b'B' => put(MONTHS[t.month as usize - 1].into()),
            b'c' => format(b"%a %b %e %H:%M:%S %Y", t, offset, out)?,
            b'C' => put(format!("{:02}", (t.year / 100) % 100)),
            b'd' => put(format!("{:02}", t.day)),
            b'D' | b'x' => format(b"%m/%d/%y", t, offset, out)?,
            b'e' => put(format!("{:>2}", t.day)),
            b'F' => format(b"%Y-%m-%d", t, offset, out)?,
            b'g' => put(format!("{:02}", iso_week(t).0.rem_euclid(100))),
            b'G' => put(format!("{}", iso_week(t).0)),
            b'H' => put(format!("{:02}", t.hour)),
            b'I' => put(format!("{:02}", if t.hour % 12 == 0 { 12 } else { t.hour % 12 })),
            b'j' => put(format!("{:03}", t.yday)),
            b'm' => put(format!("{:02}", t.month)),
            b'M' => put(format!("{:02}", t.min)),
            b'n' => put("\n".into()),
            b'p' => put(if t.hour < 12 { "AM" } else { "PM" }.into()),
            b'r' => format(b"%I:%M:%S %p", t, offset, out)?,
            b'R' => format(b"%H:%M", t, offset, out)?,
            b'S' => put(format!("{:02}", t.sec)),
            b't' => put("\t".into()),
            b'T' | b'X' => format(b"%H:%M:%S", t, offset, out)?,
            b'u' => put(format!("{}", t.dow)),
            b'U' => put(format!("{:02}", (t.yday - 1) / 7 + 1)),
            b'V' => put(format!("{:02}", iso_week(t).1)),
            b'w' => put(format!("{}", t.dow % 7)),
            b'W' => put(format!("{:02}", week_of_year(t, 1, 4))),
            b'y' => put(format!("{:02}", t.year.rem_euclid(100))),
            b'Y' => put(format!("{}", t.year)),
            b'z' => {
                let (s, a) = (if offset < 0 { '-' } else { '+' }, offset.abs());
                put(format!("{s}{:02}{:02}", a / 3600, a / 60 % 60))
            }
            b'Z' => put("ISO".into()),
            c => return Err(format!("bad argument #1: invalid conversion specifier '%{}'", c as char)),
        }
    }
    Ok(())
}
