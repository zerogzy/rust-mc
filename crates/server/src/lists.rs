//! `ops.json`、`whitelist.json`、`banned-players.json`、`banned-ips.json`。
//! 照 `StoredUserList` 和 `ServerOpList`、`UserWhiteList`、`UserBanList`、`IpBanList`。

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use protocol::{Component, GameProfile};
use serde_json::{Map, Value};

const SECONDS_PER_DAY: i64 = 86_400;
/// 照 `BanListEntry.EXPIRES_NEVER`。
const EXPIRES_NEVER: &str = "forever";
const UNKNOWN_SOURCE: &str = "(Unknown)";
/// 各个 `serialize` 写字段的先后。`serde_json` 的 `Map` 按键排序，写文件时照这个排回来。
const FIELD_ORDER: [&str; 10] =
    ["uuid", "name", "ip", "level", "bypassesPlayerLimit", "created", "source", "expires", "reason", "expiresOn"];

/// 一个时刻：从 1970-01-01 00:00:00 UTC 起的秒数。照 `BanListEntry.DATE_FORMAT`（`yyyy-MM-dd HH:mm:ss Z`）读写。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(pub i64);

impl Date {
    pub fn now() -> Date {
        let seconds = |d: std::time::Duration| i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
        Date(match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => seconds(d),
            Err(e) => -seconds(e.duration()),
        })
    }

    /// 时区写 `+0000`。
    pub fn format(self) -> String {
        let (date, time) = self.date_and_time();
        format!("{date} {time} +0000")
    }

    /// 断开原因里给玩家看的写法，照 `PlayerList.BAN_DATE_FORMAT`（`yyyy-MM-dd 'at' HH:mm:ss z`），时区写 `UTC`。
    pub fn format_for_player(self) -> String {
        let (date, time) = self.date_and_time();
        format!("{date} at {time} UTC")
    }

    /// 认任何时区偏移；写得不对返回空。
    pub fn parse(s: &str) -> Option<Date> {
        let mut parts = s.split(' ');
        let (date, time, zone) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        // 年份最多 9 位，后面的乘法就不会溢出
        let [year, month, day] = three_numbers(date, '-', 9)?;
        let [hour, minute, second] = three_numbers(time, ':', 2)?;
        if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
            return None;
        }
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        let (sign, digits) = match zone.strip_prefix('+') {
            Some(digits) => (1, digits),
            None => (-1, zone.strip_prefix('-')?),
        };
        let offset = number(digits, 4).filter(|_| digits.len() == 4)?;
        let (offset_hours, offset_minutes) = (offset / 100, offset % 100);
        if offset_hours > 23 || offset_minutes > 59 {
            return None;
        }
        let local = days_from_civil(year, month, day) * SECONDS_PER_DAY + hour * 3600 + minute * 60 + second;
        Some(Date(local - sign * (offset_hours * 3600 + offset_minutes * 60)))
    }

    /// 下个月的同一天，那个月没有这一天就是月底（`Calendar.add(MONTH, 1)`）。
    pub fn plus_a_month(self) -> Date {
        let (year, month, day) = civil_from_days(self.0.div_euclid(SECONDS_PER_DAY));
        let (year, month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
        let day = day.min(days_in_month(year, month));
        Date(days_from_civil(year, month, day) * SECONDS_PER_DAY + self.0.rem_euclid(SECONDS_PER_DAY))
    }

    /// `yyyy-MM-dd` 和 `HH:mm:ss`，UTC。
    fn date_and_time(self) -> (String, String) {
        let (year, month, day) = civil_from_days(self.0.div_euclid(SECONDS_PER_DAY));
        let s = self.0.rem_euclid(SECONDS_PER_DAY);
        (format!("{year:04}-{month:02}-{day:02}"), format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60))
    }
}

/// 只有数字、不超过 `max_len` 位的数。
fn number(s: &str, max_len: usize) -> Option<i64> {
    if s.is_empty() || s.len() > max_len || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// 三段数字；第一段最多 `first_len` 位，后两段最多两位。
fn three_numbers(s: &str, separator: char, first_len: usize) -> Option<[i64; 3]> {
    let mut parts = s.split(separator);
    let numbers = [number(parts.next()?, first_len)?, number(parts.next()?, 2)?, number(parts.next()?, 2)?];
    parts.next().is_none().then_some(numbers)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// 公历日期是 1970-01-01 起的第几天。把 3 月当一年的开头，闰日落在年末，400 年一轮（146097 天）。
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let year_of_era = year.rem_euclid(400);
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    year.div_euclid(400) * 146_097 + day_of_era - 719_468
}

/// [`days_from_civil`] 反过来。
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
    let year = days.div_euclid(146_097) * 400 + year_of_era + i64::from(month <= 2);
    (year, month, day)
}

/// 名单里的一条，照 `StoredUserEntry`。
pub trait StoredUserEntry: Clone + PartialEq {
    type User;

    fn user(&self) -> &Self::User;

    /// 名单里按什么找，照 `getKeyForUser`。
    fn key(user: &Self::User) -> String;

    fn has_expired(&self) -> bool {
        false
    }

    fn serialize(&self) -> Map<String, Value>;

    /// 没有人的那种条目返回空（照原版，跳过）。
    fn deserialize(object: &Map<String, Value>) -> Option<Self>;
}

/// 照 `ServerOpListEntry`。
#[derive(Clone, Debug, PartialEq)]
pub struct ServerOpListEntry {
    pub user: GameProfile,
    /// 0～4。
    pub level: u8,
    pub bypasses_player_limit: bool,
}

/// 照 `UserWhiteListEntry`。
#[derive(Clone, Debug, PartialEq)]
pub struct UserWhiteListEntry {
    pub user: GameProfile,
}

/// 照 `BanListEntry`。两条相不相等不看 `created`（原版也是）。
#[derive(Clone, Debug)]
pub struct BanDetails {
    pub created: Date,
    pub source: String,
    /// 空的是永久。
    pub expires: Option<Date>,
    pub reason: Option<String>,
}

impl BanDetails {
    /// 没给来源时是 `(Unknown)`，没给开始时间时是现在。
    pub fn new(source: Option<&str>, expires: Option<Date>, reason: Option<&str>) -> BanDetails {
        BanDetails {
            created: Date::now(),
            source: source.unwrap_or(UNKNOWN_SOURCE).to_owned(),
            expires,
            reason: reason.map(str::to_owned),
        }
    }

    /// 照 `BanListEntry.getReasonMessage`。
    pub fn reason_message(&self) -> Component {
        match &self.reason {
            Some(reason) => Component::literal(reason.clone()),
            None => Component::translatable("multiplayer.disconnect.banned.reason.default"),
        }
    }

    /// 照 `BanListEntry.hasExpired`。原版的现在带毫秒，过了那一秒的开头就算过期，所以这里相等也算。
    pub fn has_expired(&self) -> bool {
        self.expires.is_some_and(|expires| expires <= Date::now())
    }

    /// 照 `BanListEntry.serialize`。没有原因时不写 `reason`：Gson 默认跳过空的字段。
    fn serialize(&self, object: &mut Map<String, Value>) {
        object.insert("created".into(), self.created.format().into());
        object.insert("source".into(), self.source.clone().into());
        let expires = self.expires.map_or_else(|| EXPIRES_NEVER.to_owned(), Date::format);
        object.insert("expires".into(), expires.into());
        if let Some(reason) = &self.reason {
            object.insert("reason".into(), reason.clone().into());
        }
    }

    /// 照 `BanListEntry(T, JsonObject)`：开始时间读不懂算现在，到期时间读不懂（含 `forever`）算永久。
    fn deserialize(object: &Map<String, Value>) -> BanDetails {
        let date = |key| text(object, key).and_then(|s| Date::parse(&s));
        BanDetails {
            created: date("created").unwrap_or_else(Date::now),
            source: text(object, "source").unwrap_or_else(|| UNKNOWN_SOURCE.to_owned()),
            expires: date("expires"),
            reason: text(object, "reason"),
        }
    }
}

/// 照 `UserBanListEntry`。
#[derive(Clone, Debug, PartialEq)]
pub struct UserBanListEntry {
    pub user: GameProfile,
    pub ban: BanDetails,
}

/// 照 `IpBanListEntry`。
#[derive(Clone, Debug, PartialEq)]
pub struct IpBanListEntry {
    pub ip: String,
    pub ban: BanDetails,
}

/// 照 `StoredUserList`：改了当场存盘，存不了只记一行日志。
pub struct StoredUserList<E> {
    path: PathBuf,
    entries: Vec<E>,
    warnings: Vec<String>,
}

pub type ServerOpList = StoredUserList<ServerOpListEntry>;
pub type UserWhiteList = StoredUserList<UserWhiteListEntry>;
pub type UserBanList = StoredUserList<UserBanListEntry>;
pub type IpBanList = StoredUserList<IpBanListEntry>;

impl<E: StoredUserEntry> StoredUserList<E> {
    /// 读文件；没有就写一份空的。读不懂时名单是空的，原文件改名留一份备份。
    pub fn load(path: &Path) -> StoredUserList<E> {
        let mut list = StoredUserList { path: path.to_owned(), entries: Vec::new(), warnings: Vec::new() };
        if !list.read() {
            list.save();
        }
        list
    }

    /// 换成新的这一条并存盘；和原来的一样时什么都不做，返回假。
    pub fn add(&mut self, entry: E) -> bool {
        let same = self.position(entry.user()).is_some_and(|i| self.entries[i] == entry);
        if !same {
            self.put(entry);
            self.save();
        }
        !same
    }

    /// 本来就没有时返回假。
    pub fn remove(&mut self, user: &E::User) -> bool {
        let Some(i) = self.position(user) else { return false };
        self.entries.remove(i);
        self.save();
        true
    }

    /// 过期的先去掉再找。
    /// 照 `removeExpired`，去掉时不存盘。原版的 `contains` 不去，过期的封禁会先被认作封禁、
    /// 再取不到条目；这里 [`contains`](Self::contains) 走的也是它，一律先去。
    pub fn get(&mut self, user: &E::User) -> Option<&E> {
        self.entries.retain(|e| !e.has_expired());
        self.position(user).map(|i| &self.entries[i])
    }

    pub fn contains(&mut self, user: &E::User) -> bool {
        self.get(user).is_some()
    }

    /// 按加进来的先后。
    pub fn entries(&self) -> &[E] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.save();
    }

    /// 存不了时记一行日志，返回假。
    pub fn save(&mut self) -> bool {
        let objects: Vec<_> = self.entries.iter().map(E::serialize).collect();
        let result = write_file(&self.path, &to_pretty_json(&objects));
        if let Err(e) = &result {
            self.warnings.push(format!("{} 存不了：{e}", self.path.display()));
        }
        result.is_ok()
    }

    /// 重新读文件，照 `whitelist reload`。
    /// 文件不在或者打不开时名单不变，照 `StoredUserList.load`（打开以后才清空）。
    pub fn reload(&mut self) {
        self.read();
    }

    /// 取走积着的日志（存不了、读不懂）。
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    fn position(&self, user: &E::User) -> Option<usize> {
        let key = E::key(user);
        self.entries.iter().position(|e| E::key(e.user()) == key)
    }

    /// 键已有就换掉那一条，位置不变。
    fn put(&mut self, entry: E) {
        match self.position(entry.user()) {
            Some(i) => self.entries[i] = entry,
            None => self.entries.push(entry),
        }
    }

    /// 照 `StoredUserList.load`。文件不存在时返回假。
    fn read(&mut self) -> bool {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return false,
            Err(e) => {
                self.warnings.push(format!("{} 读不了：{e}", self.path.display()));
                return true;
            }
        };
        self.entries.clear();
        match parse_objects(&String::from_utf8_lossy(&bytes)) {
            Ok(objects) => objects.iter().filter_map(E::deserialize).for_each(|e| self.put(e)),
            Err(why) => self.set_broken_aside(&why),
        }
        true
    }

    /// 读不懂的文件改名留着，免得下次存盘把它盖掉。原版不留。
    fn set_broken_aside(&mut self, why: &str) {
        let broken = with_suffix(&self.path, ".broken");
        let path = self.path.display();
        match std::fs::rename(&self.path, &broken) {
            Ok(()) => {
                self.warnings.push(format!("{path} 读不懂，当成空的（{why}）；原文件改名成 {}", broken.display()));
                self.save();
            }
            Err(e) => self.warnings.push(format!("{path} 读不懂，当成空的（{why}）；原文件改名也不成：{e}")),
        }
    }
}

impl StoredUserEntry for ServerOpListEntry {
    type User = GameProfile;

    fn user(&self) -> &GameProfile {
        &self.user
    }

    fn key(user: &GameProfile) -> String {
        user.id.to_string()
    }

    fn serialize(&self) -> Map<String, Value> {
        let mut object = profile_to_json(&self.user);
        object.insert("level".into(), self.level.into());
        object.insert("bypassesPlayerLimit".into(), self.bypasses_player_limit.into());
        object
    }

    /// 没写 `level` 是 0（`PermissionLevel.ALL`），超出范围的钳到 0～4。
    fn deserialize(object: &Map<String, Value>) -> Option<Self> {
        let level = match object.get("level") {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::String(s)) => s.parse::<i32>().map_or(0.0, f64::from),
            _ => 0.0,
        };
        Some(ServerOpListEntry {
            user: profile_from_json(object)?,
            level: level.clamp(0.0, 4.0) as u8,
            bypasses_player_limit: text(object, "bypassesPlayerLimit").is_some_and(|s| s.eq_ignore_ascii_case("true")),
        })
    }
}

impl StoredUserEntry for UserWhiteListEntry {
    type User = GameProfile;

    fn user(&self) -> &GameProfile {
        &self.user
    }

    fn key(user: &GameProfile) -> String {
        user.id.to_string()
    }

    fn serialize(&self) -> Map<String, Value> {
        profile_to_json(&self.user)
    }

    fn deserialize(object: &Map<String, Value>) -> Option<Self> {
        Some(UserWhiteListEntry { user: profile_from_json(object)? })
    }
}

impl StoredUserEntry for UserBanListEntry {
    type User = GameProfile;

    fn user(&self) -> &GameProfile {
        &self.user
    }

    fn key(user: &GameProfile) -> String {
        user.id.to_string()
    }

    fn has_expired(&self) -> bool {
        self.ban.has_expired()
    }

    fn serialize(&self) -> Map<String, Value> {
        let mut object = profile_to_json(&self.user);
        self.ban.serialize(&mut object);
        object
    }

    fn deserialize(object: &Map<String, Value>) -> Option<Self> {
        Some(UserBanListEntry { user: profile_from_json(object)?, ban: BanDetails::deserialize(object) })
    }
}

impl StoredUserEntry for IpBanListEntry {
    type User = String;

    fn user(&self) -> &String {
        &self.ip
    }

    fn key(user: &String) -> String {
        user.clone()
    }

    fn has_expired(&self) -> bool {
        self.ban.has_expired()
    }

    fn serialize(&self) -> Map<String, Value> {
        let mut object = Map::new();
        object.insert("ip".into(), self.ip.clone().into());
        self.ban.serialize(&mut object);
        object
    }

    fn deserialize(object: &Map<String, Value>) -> Option<Self> {
        Some(IpBanListEntry { ip: text(object, "ip")?, ban: BanDetails::deserialize(object) })
    }
}

impl PartialEq for BanDetails {
    fn eq(&self, other: &BanDetails) -> bool {
        (&self.source, self.expires, &self.reason) == (&other.source, other.expires, &other.reason)
    }
}

/// 照 `NameAndId.appendTo`。
pub(crate) fn profile_to_json(user: &GameProfile) -> Map<String, Value> {
    let mut object = Map::new();
    object.insert("uuid".into(), user.id.to_string().into());
    object.insert("name".into(), user.name.clone().into());
    object
}

/// 照 `NameAndId.fromJson`：缺一个或者 UUID 写坏了就是没有人。
pub(crate) fn profile_from_json(object: &Map<String, Value>) -> Option<GameProfile> {
    Some(GameProfile { id: text(object, "uuid")?.parse().ok()?, name: text(object, "name")?, properties: Vec::new() })
}

/// 照 `JsonElement.getAsString`：数字和布尔也当文字。别的类型原版抛异常，这里当成没写。
pub(crate) fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    match object.get(key)? {
        Value::String(s) => Some(s.clone()),
        v @ (Value::Number(_) | Value::Bool(_)) => Some(v.to_string()),
        _ => None,
    }
}

/// 一个 JSON 数组，每一项都是对象；空文件算空数组（Gson 读出来是 null，原版也当成空的）。
pub(crate) fn parse_objects(text: &str) -> Result<Vec<Map<String, Value>>, String> {
    // Gson 会跳过开头的 BOM，记事本存的文件可能带着
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let Value::Array(items) = serde_json::from_str::<Value>(text).map_err(|e| format!("不是 JSON：{e}"))? else {
        return Err("不是数组".into());
    };
    let objects = items.into_iter().map(|item| match item {
        Value::Object(object) => Ok(object),
        _ => Err("有一项不是对象".to_owned()),
    });
    objects.collect()
}

/// 照 Gson 的 `setPrettyPrinting`：两格缩进，末尾没有换行。
pub(crate) fn to_pretty_json(objects: &[Map<String, Value>]) -> String {
    let mut out = String::from("[");
    for (i, object) in objects.iter().enumerate() {
        out.push_str(if i == 0 { "\n  {" } else { ",\n  {" });
        let mut fields: Vec<(&String, &Value)> = object.iter().collect();
        fields.sort_by_key(|(key, _)| FIELD_ORDER.iter().position(|f| *f == key.as_str()).unwrap_or(usize::MAX));
        for (j, (key, value)) in fields.into_iter().enumerate() {
            out.push_str(if j == 0 { "\n    " } else { ",\n    " });
            push_json_string(key, &mut out);
            out.push_str(": ");
            match value {
                Value::String(s) => push_json_string(s, &mut out),
                other => out.push_str(&other.to_string()),
            }
        }
        out.push_str("\n  }");
    }
    out.push_str(if objects.is_empty() { "]" } else { "\n]" });
    out
}

/// 照 Gson 的 `JsonWriter.string`。默认的 Gson 是 `htmlSafe` 的，`<`、`>`、`&`、`=`、`'` 也写成 `\uXXXX`。
fn push_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\x0c' => out.push_str("\\f"),
            '\0'..='\x1f' | '<' | '>' | '&' | '=' | '\'' | '\u{2028}' | '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// 先写旁边的临时文件再改名盖过去，中途断电不会留下半个文件。
pub(crate) fn write_file(path: &Path, content: &str) -> io::Result<()> {
    let temp = with_suffix(path, ".tmp");
    let write = || {
        let mut file = File::create(&temp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        // Windows 上开着的文件不好改名，先关
        drop(file);
        std::fs::rename(&temp, path)
    };
    let result = write();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// 测试用的临时目录，丢掉时删。`properties` 的测试也用。
#[cfg(test)]
pub(crate) struct TestDir(PathBuf);

#[cfg(test)]
impl TestDir {
    pub(crate) fn new() -> TestDir {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-server-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TestDir(dir)
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: &str = "00000000-0000-3000-8000-00000000000a";

    fn alice() -> GameProfile {
        GameProfile { id: ALICE.parse().unwrap(), name: "Alice".into(), properties: Vec::new() }
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// 写好文件再读成名单；目录要留着，丢了文件就没了。
    fn load<E: StoredUserEntry>(content: &str) -> (TestDir, PathBuf, StoredUserList<E>) {
        let dir = TestDir::new();
        let path = dir.path("list.json");
        std::fs::write(&path, content).unwrap();
        let list = StoredUserList::load(&path);
        (dir, path, list)
    }

    #[test]
    fn date_reference_values() {
        for (seconds, text) in [
            (0, "1970-01-01 00:00:00 +0000"),
            (-1, "1969-12-31 23:59:59 +0000"),
            (951_782_400, "2000-02-29 00:00:00 +0000"),
            (1_735_787_045, "2025-01-02 03:04:05 +0000"),
            (-2_203_891_200, "1900-03-01 00:00:00 +0000"),
        ] {
            assert_eq!(Date(seconds).format(), text);
            assert_eq!(Date::parse(text), Some(Date(seconds)), "{text}");
        }
        assert_eq!(Date(1_735_787_045).format_for_player(), "2025-01-02 at 03:04:05 UTC");
    }

    #[test]
    fn dates_round_trip_day_by_day() {
        // 1600 到 2400 年，跨两个 400 年的边
        let mut previous = String::new();
        for day in days_from_civil(1600, 1, 1)..=days_from_civil(2400, 12, 31) {
            let date = Date(day * SECONDS_PER_DAY + 3661);
            let text = date.format();
            assert_eq!(Date::parse(&text), Some(date), "{text}");
            assert!(text > previous, "{previous} 后面是 {text}");
            previous = text;
        }
    }

    #[test]
    fn date_offsets() {
        let utc = Date(1_735_787_045);
        assert_eq!(Date::parse("2025-01-02 11:04:05 +0800"), Some(utc));
        assert_eq!(Date::parse("2025-01-01 23:34:05 -0330"), Some(utc));
    }

    #[test]
    fn bad_dates() {
        for bad in [
            "",
            "forever",
            "2025-01-02",
            "2025-01-02 03:04:05",
            "2025-01-02 03:04:05 +0000 x",
            "2025-01-02 03:04:05 0000",
            "2025-01-02 03:04:05 +000",
            "2025-01-02 03:04:05 +2400",
            "2025-01-02 03:04:05 +0060",
            "2025-01-02 03:04:05 +你",
            "2025-00-02 03:04:05 +0000",
            "2025-13-02 03:04:05 +0000",
            "2025-01-00 03:04:05 +0000",
            "2025-04-31 03:04:05 +0000",
            "2025-02-29 03:04:05 +0000",
            "1900-02-29 03:04:05 +0000",
            "2025-01-02 24:04:05 +0000",
            "2025-01-02 03:60:05 +0000",
            "2025-01-02 03:04:60 +0000",
            "2025-01-02-03 03:04:05 +0000",
            "2025-+1-02 03:04:05 +0000",
            "99999999999999999999-01-02 03:04:05 +0000",
        ] {
            assert_eq!(Date::parse(bad), None, "{bad}");
        }
        // 再大的数也不溢出
        for extreme in [i64::MIN, i64::MAX] {
            Date(extreme).format();
        }
        assert!(Date::parse("999999999-12-31 23:59:59 -2359").is_some());
    }

    #[test]
    fn first_start_writes_empty_arrays() {
        let dir = TestDir::new();
        let path = dir.path("ops.json");
        let mut list = ServerOpList::load(&path);
        assert!(list.is_empty() && list.take_warnings().is_empty());
        assert_eq!(read(&path), "[]");
    }

    #[test]
    fn vanilla_ops() {
        let text = r#"[
  {
    "uuid": "00000000-0000-3000-8000-00000000000a",
    "name": "Alice",
    "level": 4,
    "bypassesPlayerLimit": true
  },
  {
    "uuid": "00000000-0000-3000-8000-00000000000b",
    "name": "Bob",
    "level": 2,
    "bypassesPlayerLimit": false
  }
]"#;
        let (_dir, path, mut list) = load::<ServerOpListEntry>(text);
        let expected = ServerOpListEntry { user: alice(), level: 4, bypasses_player_limit: true };
        assert_eq!(list.get(&alice()), Some(&expected));
        assert_eq!((list.entries()[1].level, list.entries()[1].bypasses_player_limit), (2, false));
        list.save();
        assert_eq!(read(&path), text);
    }

    #[test]
    fn vanilla_whitelist() {
        let text = r#"[
  {
    "uuid": "00000000-0000-3000-8000-00000000000a",
    "name": "Alice"
  }
]"#;
        let (_dir, path, mut list) = load::<UserWhiteListEntry>(text);
        assert_eq!(list.entries(), [UserWhiteListEntry { user: alice() }]);
        list.save();
        assert_eq!(read(&path), text);
    }

    #[test]
    fn vanilla_banned_players() {
        // Gson 把单引号写成 \u0027；没有原因的那条没有 reason
        let text = r#"[
  {
    "uuid": "00000000-0000-3000-8000-00000000000a",
    "name": "Alice",
    "created": "2025-01-02 03:04:05 +0000",
    "source": "Server",
    "expires": "forever",
    "reason": "it\u0027s 刷屏"
  },
  {
    "uuid": "00000000-0000-3000-8000-00000000000b",
    "name": "Bob",
    "created": "2025-01-02 03:04:05 +0000",
    "source": "(Unknown)",
    "expires": "2999-01-02 03:04:05 +0000"
  }
]"#;
        let (_dir, path, mut list) = load::<UserBanListEntry>(text);
        let ban = list.get(&alice()).unwrap().ban.clone();
        assert_eq!((ban.created, ban.source.as_str(), ban.expires), (Date(1_735_787_045), "Server", None));
        assert_eq!(ban.reason_message(), Component::literal("it's 刷屏"));
        let bob = &list.entries()[1].ban;
        assert_eq!(bob.expires, Date::parse("2999-01-02 03:04:05 +0000"));
        assert_eq!(bob.reason_message().key(), Some("multiplayer.disconnect.banned.reason.default"));
        list.save();
        assert_eq!(read(&path), text);
    }

    #[test]
    fn vanilla_banned_ips() {
        let text = r#"[
  {
    "ip": "127.0.0.1",
    "created": "2025-01-02 11:04:05 +0800",
    "source": "Server",
    "expires": "2999-01-02 03:04:05 +0800",
    "reason": "Banned by an operator."
  }
]"#;
        let (_dir, path, mut list) = load::<IpBanListEntry>(text);
        let entry = list.get(&"127.0.0.1".to_owned()).unwrap();
        assert_eq!(entry.ban.created, Date(1_735_787_045));
        assert_eq!(entry.ban.expires, Date::parse("2999-01-01 19:04:05 +0000"));
        assert_eq!(entry.ban.reason.as_deref(), Some("Banned by an operator."));
        list.save();
        // 时刻一样，时区一律写成 +0000
        let expected = text
            .replace("2025-01-02 11:04:05 +0800", "2025-01-02 03:04:05 +0000")
            .replace("2999-01-02 03:04:05 +0800", "2999-01-01 19:04:05 +0000");
        assert_eq!(read(&path), expected);
    }

    #[test]
    fn changes_are_saved_at_once() {
        let dir = TestDir::new();
        let path = dir.path("banned-players.json");
        let mut list = UserBanList::load(&path);
        let ban = BanDetails::new(None, None, Some("刷屏"));
        let entry = UserBanListEntry { user: alice(), ban };
        assert!(list.add(entry.clone()));
        let created = entry.ban.created.format();
        let text = read(&path);
        for part in [ALICE, "\"name\": \"Alice\"", &created, "\"source\": \"(Unknown)\"", "\"expires\": \"forever\""] {
            assert!(text.contains(part), "没有 {part}：{text}");
        }
        assert_eq!(UserBanList::load(&path).entries(), list.entries());

        // 只有开始时间不同的算同一条，不写
        let mut same = entry.clone();
        same.ban.created = Date(0);
        assert!(!list.add(same));
        assert_eq!(read(&path), text);

        assert!(list.remove(&alice()));
        assert_eq!(read(&path), "[]");
        assert!(!list.remove(&alice()));
        list.add(entry);
        list.clear();
        assert_eq!(read(&path), "[]");
        assert!(list.is_empty() && list.take_warnings().is_empty());
    }

    #[test]
    fn replacing_keeps_the_position() {
        let dir = TestDir::new();
        let mut list = ServerOpList::load(&dir.path("ops.json"));
        let op = |user, level| ServerOpListEntry { user, level, bypasses_player_limit: false };
        list.add(op(alice(), 1));
        list.add(op(GameProfile::offline("Bob"), 2));
        // 改了名字还是同一个人
        let renamed = GameProfile { name: "Alicia".into(), ..alice() };
        assert!(list.add(op(renamed.clone(), 3)));
        assert_eq!(list.entries().len(), 2);
        assert_eq!(list.entries()[0], op(renamed, 3));
    }

    #[test]
    fn expired_bans_do_not_count() {
        let text = r#"[{"uuid": "00000000-0000-3000-8000-00000000000a", "name": "Alice", "expires": "2001-01-01 00:00:00 +0000"}]"#;
        let (_dir, path, mut list) = load::<UserBanListEntry>(text);
        assert_eq!(list.entries().len(), 1);
        assert!(!list.contains(&alice()));
        assert!(list.get(&alice()).is_none() && list.is_empty());
        // 去掉过期的不存盘
        assert_eq!(read(&path), text);

        let (_dir, _, mut ips) = load::<IpBanListEntry>(r#"[{"ip": "::1", "expires": "2001-01-01 00:00:00 +0000"}]"#);
        assert!(!ips.contains(&"::1".to_owned()));
    }

    #[test]
    fn broken_files_are_set_aside() {
        for bad in ["不是 JSON", "[", "{}", "3", "[1]", "[{}, []]"] {
            let (dir, path, mut list) = load::<ServerOpListEntry>(bad);
            assert!(list.is_empty());
            let warnings = list.take_warnings();
            assert_eq!(warnings.len(), 1, "{bad}：{warnings:?}");
            assert!(warnings[0].contains("list.json"));
            assert_eq!(read(&dir.path("list.json.broken")), bad);
            assert_eq!(read(&path), "[]");

            // 早先留下的备份会被盖掉
            std::fs::write(&path, "又坏了").unwrap();
            list.reload();
            assert_eq!(read(&dir.path("list.json.broken")), "又坏了");
        }
    }

    #[test]
    fn missing_fields() {
        // 没有名字、UUID 写坏了的跳过；空文件和 BOM 不算坏
        let text = r#"[{"uuid": "00000000-0000-3000-8000-00000000000a"}, {"uuid": "x", "name": "X"}, {}]"#;
        let (_dir, _, mut list) = load::<ServerOpListEntry>(text);
        assert!(list.is_empty() && list.take_warnings().is_empty());
        let (_dir, _, mut list) = load::<ServerOpListEntry>("");
        assert!(list.is_empty() && list.take_warnings().is_empty());

        let text = "\u{feff}[{\"uuid\": \"00000000-0000-3000-8000-00000000000a\", \"name\": \"Alice\"}]";
        let (_dir, _, mut ops) = load::<ServerOpListEntry>(text);
        assert_eq!(ops.entries(), [ServerOpListEntry { user: alice(), level: 0, bypasses_player_limit: false }]);
        assert!(ops.take_warnings().is_empty());
        let (_dir, _, bans) = load::<UserBanListEntry>(text);
        assert_eq!(bans.entries()[0].ban, BanDetails::new(None, None, None));

        for (level, expected) in [("9", 4), ("-1", 0), ("\"3\"", 3), ("null", 0)] {
            let text = format!(r#"[{{"uuid": "{ALICE}", "name": "Alice", "level": {level}}}]"#);
            let (_dir, _, ops) = load::<ServerOpListEntry>(&text);
            assert_eq!(ops.entries()[0].level, expected, "{level}");
        }
    }

    #[test]
    fn reload_reads_the_file_again() {
        let (_dir, path, mut list) = load::<UserWhiteListEntry>("[]");
        std::fs::write(&path, format!(r#"[{{"uuid": "{ALICE}", "name": "Alice"}}]"#)).unwrap();
        list.reload();
        assert!(list.contains(&alice()));
        // 文件没了：名单不变，也不写一份新的
        std::fs::remove_file(&path).unwrap();
        list.reload();
        assert!(list.contains(&alice()) && !path.exists());
    }

    #[test]
    fn failing_to_save_is_only_a_warning() {
        let dir = TestDir::new();
        let mut list = UserWhiteList::load(&dir.path("没有这个目录/whitelist.json"));
        assert_eq!(list.take_warnings().len(), 1);
        assert!(list.add(UserWhiteListEntry { user: alice() }));
        assert!(list.contains(&alice()));
        assert_eq!(list.take_warnings().len(), 1);
    }

    #[test]
    fn strings_are_escaped_like_gson() {
        let mut out = String::new();
        push_json_string("\"\\\t\n\x08\x01<a='&'>\u{2028}你😀", &mut out);
        let expected = concat!(r#""\"\\\t\n\b\u0001\u003ca\u003d\u0027\u0026\u0027\u003e\u2028"#, "你😀\"");
        assert_eq!(out, expected);
        assert_eq!(serde_json::from_str::<String>(&out).unwrap(), "\"\\\t\n\x08\x01<a='&'>\u{2028}你😀");
    }
}
