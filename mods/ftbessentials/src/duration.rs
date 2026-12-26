//! 时长。照 util/DurationInfo.java 和 FTB Library 的 util/TimeUtils.java。

use modapi::{CommandError, Text};

/// 只能一次。
pub const ONCE: i64 = -1;

/// `CommandUtils.suggestCooldowns`
pub fn suggestions() -> Vec<String> {
    ["5m", "10m", "1h", "1d", "1w", "* (once only)", "<number>[smhdw]"].map(str::to_string).to_vec()
}

/// `DurationInfo.getSeconds`：空的是 0，`*` 开头是 [`ONCE`]。
pub fn seconds(s: &str) -> Result<i64, CommandError> {
    if s.is_empty() {
        return Ok(0);
    }
    if s.starts_with('*') {
        return Ok(ONCE);
    }
    parse(s).ok_or_else(|| CommandError::new(Text::translatable("ftbessentials.duration.expected_format", &[])))
}

fn parse(s: &str) -> Option<i64> {
    let unit = s.chars().last()?;
    let millis = match unit {
        's' => 1000,
        'm' => 60_000,
        'h' => 3_600_000,
        'd' => 86_400_000,
        'w' => 604_800_000,
        _ => return None,
    };
    let count = &s[..s.len() - 1];
    // NumberUtils.isParsable：可以有一个负号、一个小数点，小数点不能在末尾
    let digits = count.strip_prefix('-').unwrap_or(count);
    let ok = digits.chars().all(|c| c.is_ascii_digit() || c == '.') && digits.matches('.').count() <= 1 && !digits.is_empty() && !digits.ends_with('.');
    let n: f64 = if ok { count.parse().ok()? } else { return None };
    Some(((n * millis as f64) as i64).max(0) / 1000)
}

/// `TimeUtils.prettyTimeString`：最大的两个单位，写死的英文。
pub fn pretty(seconds: i64) -> String {
    if seconds <= 0 {
        return "0 seconds".into();
    }
    let part = |s: i64| {
        let (size, unit) = match s {
            ..60 => (1, "second"),
            60..3600 => (60, "minute"),
            3600..86400 => (3600, "hour"),
            _ => (86400, "day"),
        };
        let n = s / size;
        (format!("{n} {unit}{}", if n == 1 { "" } else { "s" }), s % size)
    };
    let (first, rest) = part(seconds);
    if rest > 0 { format!("{first} and {}", part(rest).0) } else { first }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_like_the_jar() {
        let ok = |s: &str| seconds(s).unwrap();
        assert_eq!([ok(""), ok("5m"), ok("1.5h"), ok("0.5s"), ok("-3d"), ok("1w"), ok("* (once only)")], [0, 300, 5400, 0, 0, 604_800, ONCE]);
        for bad in ["5", "s", "5x", "5.m", "1.2.3s", "+5s", "五m", "-s", "m5"] {
            assert_eq!(seconds(bad).unwrap_err().key(), Some("ftbessentials.duration.expected_format"), "{bad}");
        }
    }

    #[test]
    fn pretty_like_the_jar() {
        let want = [(0, "0 seconds"), (1, "1 second"), (60, "1 minute"), (61, "1 minute and 1 second"), (3660, "1 hour and 1 minute"), (90061, "1 day and 1 hour"), (172_800, "2 days")];
        for (s, t) in want {
            assert_eq!(pretty(s), t);
        }
    }
}
