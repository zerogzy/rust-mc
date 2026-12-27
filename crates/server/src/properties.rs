//! `server.properties`。格式照 `java.util.Properties` 和 `Settings`，项照 `DedicatedServerProperties`。

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use net::IpRange;

use crate::lists::{Date, write_file};

const GAME_TYPES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];

/// 照 `DedicatedServerProperties`，只有用得到的项。`rmc_` 开头的是自己加的，文件里写成 `rmc-…`。
#[derive(Clone, Debug, PartialEq)]
pub struct DedicatedServerProperties {
    pub server_ip: String,
    pub server_port: u16,
    pub motd: String,
    pub max_players: i32,
    pub white_list: bool,
    pub enforce_whitelist: bool,
    pub online_mode: bool,
    /// 向账号服务器查登记时带上玩家的 IP。
    pub prevent_proxy_connections: bool,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub level_name: String,
    pub level_seed: String,
    /// 新世界用哪个世界预设，小写。
    pub level_type: String,
    /// 超平坦的设置，JSON。
    pub generator_settings: String,
    /// `GameType` 的编号，0～3。
    pub gamemode: u8,
    pub force_gamemode: bool,
    /// `Difficulty` 的编号，0～3。
    pub difficulty: u8,
    pub hardcore: bool,
    pub op_permission_level: u8,
    pub function_permission_level: u8,
    /// 分钟，0 不踢。
    pub player_idle_timeout: i32,
    pub enable_status: bool,
    pub hide_online_players: bool,
    /// 实体的跟踪范围打几折，百分比，10～1000。
    pub entity_broadcast_range_percentage: i32,
    pub pause_when_empty_seconds: i32,
    pub spawn_protection: i32,
    pub allow_flight: bool,
    pub accepts_transfers: bool,
    pub log_ips: bool,
    pub broadcast_console_to_ops: bool,
    pub broadcast_rcon_to_ops: bool,
    /// 远程控制台（TCP）。没写密码或端口不对就不开。
    pub enable_rcon: bool,
    pub rcon_port: i32,
    pub rcon_password: String,
    /// 查询协议（UDP）。
    pub enable_query: bool,
    /// 和原版不同，不写时是 25566：25565 的 UDP 已经给了 QUIC，原版的游戏端口是 TCP 才能共用。
    pub query_port: i32,
    pub enforce_secure_profile: bool,
    /// 要玩家装的资源包：网址，空的没有。
    pub resource_pack: String,
    /// 它的 UUID；空的由网址算。
    pub resource_pack_id: String,
    pub resource_pack_sha1: String,
    /// 旧的键 `resource-pack-hash`，写了才有。
    pub resource_pack_hash: Option<String>,
    /// 给玩家看的一句，文字组件的 JSON。
    pub resource_pack_prompt: String,
    /// 不装就不让进。
    pub require_resource_pack: bool,
    /// 一刻最多走多少毫秒，超过就当死机、结束程序；不大于 0 不管。
    pub max_tick_time: i64,
    pub network_compression_threshold: i32,
    /// 平均每秒最多收一个人几个包，0 不限。
    pub rate_limit: i32,
    /// 刷屏的踢出：每条算一秒，攒到这么多秒；0 不限。
    pub chat_spam_threshold_seconds: i32,
    pub command_spam_threshold_seconds: i32,
    /// WebSocket 听哪个端口；空的不听（文件里写 `-1`）。
    pub rmc_websocket_port: Option<u16>,
    pub rmc_websocket_path: String,
    /// 放在代理、CDN 后面时信任哪些地址：WebSocket 直接从它们来的，IP 从 `rmc_real_ip_header` 里取。
    pub rmc_trusted_proxies: Vec<IpRange>,
    /// Cloudflare 可以用 `CF-Connecting-IP`。
    pub rmc_real_ip_header: String,
    pub rmc_quic: bool,
    /// 一个地址最多几条连接，0 不限。
    pub rmc_max_connections_per_ip: i32,
    /// 账号服务器的地址；`embedded` 是自己带一个；空的没有，`online-mode=true` 也验证不了。
    pub rmc_account_server: String,
    /// 把世界的种子发给客户端，让他们自己生成地形（openspec 变更 gen-handshake）。
    pub rmc_share_seed: bool,
}

impl DedicatedServerProperties {
    /// 读文件，没有就全用默认值；缺的项补上默认值写回去，不认识的键留着。
    /// 返回的文字是要记进日志的（哪一项的值不对、用了什么）。
    pub fn load(path: &Path) -> io::Result<(DedicatedServerProperties, Vec<String>)> {
        let mut settings = Settings::read(path)?;
        let properties = Self::from_settings(&mut settings);
        // 原版启动时总是写一遍（`DedicatedServerSettings.forceSave`），写不了只记日志、照样启动
        if let Err(e) = settings.store(path) {
            settings.warnings.push(format!("{} 写不了：{e}", path.display()));
        }
        Ok((properties, settings.warnings))
    }

    /// 改一项并存盘，照 `Settings.MutableValue.update`：别的键不动。
    pub fn store_value(path: &Path, key: &str, value: &str) -> io::Result<()> {
        let mut settings = Settings::read(path)?;
        settings.values.insert(key.to_owned(), value.to_owned());
        settings.store(path)
    }

    /// 名字和默认值照 `DedicatedServerProperties` 的各个字段。
    fn from_settings(s: &mut Settings) -> DedicatedServerProperties {
        DedicatedServerProperties {
            server_ip: s.string("server-ip", ""),
            server_port: s.get("server-port", parse_port, u16::to_string, 25565),
            motd: s.string("motd", "A Minecraft Server"),
            max_players: s.int("max-players", 20),
            white_list: s.boolean("white-list", true),
            enforce_whitelist: s.boolean("enforce-whitelist", false),
            online_mode: s.boolean("online-mode", true),
            prevent_proxy_connections: s.boolean("prevent-proxy-connections", false),
            view_distance: s.int("view-distance", 10),
            simulation_distance: s.int("simulation-distance", 10),
            level_name: s.string("level-name", "world"),
            level_seed: s.string("level-seed", ""),
            level_type: s.get("level-type", |v| Some(v.to_lowercase()), String::clone, "minecraft:normal".to_owned()),
            generator_settings: s.string("generator-settings", "{}"),
            // 超出范围的编号：`GameType.byId` 归到 0，`Difficulty.byId` 绕回来
            gamemode: s.named("gamemode", &GAME_TYPES, |n| if (0..4).contains(&n) { n as u8 } else { 0 }, 0),
            force_gamemode: s.boolean("force-gamemode", false),
            difficulty: s.named("difficulty", &DIFFICULTIES, |n| n.rem_euclid(4) as u8, 1),
            hardcore: s.boolean("hardcore", false),
            op_permission_level: s.permission("op-permission-level", 4),
            function_permission_level: s.permission("function-permission-level", 2),
            player_idle_timeout: s.int("player-idle-timeout", 0),
            enable_status: s.boolean("enable-status", true),
            hide_online_players: s.boolean("hide-online-players", false),
            entity_broadcast_range_percentage: s.get(
                "entity-broadcast-range-percentage",
                |v| v.parse::<i32>().ok().map(|n| n.clamp(10, 1000)),
                i32::to_string,
                100,
            ),
            pause_when_empty_seconds: s.int("pause-when-empty-seconds", 60),
            spawn_protection: s.int("spawn-protection", 16),
            allow_flight: s.boolean("allow-flight", false),
            accepts_transfers: s.boolean("accepts-transfers", false),
            log_ips: s.boolean("log-ips", true),
            broadcast_console_to_ops: s.boolean("broadcast-console-to-ops", true),
            broadcast_rcon_to_ops: s.boolean("broadcast-rcon-to-ops", true),
            enable_rcon: s.boolean("enable-rcon", false),
            rcon_port: s.int("rcon.port", 25575),
            rcon_password: s.string("rcon.password", ""),
            enable_query: s.boolean("enable-query", false),
            query_port: s.int("query.port", 25566),
            enforce_secure_profile: s.boolean("enforce-secure-profile", true),
            resource_pack: s.string("resource-pack", ""),
            resource_pack_id: s.string("resource-pack-id", ""),
            resource_pack_sha1: s.string("resource-pack-sha1", ""),
            resource_pack_hash: s.values.get("resource-pack-hash").cloned(),
            resource_pack_prompt: s.string("resource-pack-prompt", ""),
            require_resource_pack: s.boolean("require-resource-pack", false),
            max_tick_time: s.get("max-tick-time", |v| v.parse::<i64>().ok(), i64::to_string, 60_000),
            network_compression_threshold: s.int("network-compression-threshold", 256),
            rate_limit: s.int("rate-limit", 0),
            chat_spam_threshold_seconds: s.int("chat-spam-threshold-seconds", 10),
            command_spam_threshold_seconds: s.int("command-spam-threshold-seconds", 10),
            rmc_websocket_port: s.get(
                "rmc-websocket-port",
                |v| if v == "-1" { Some(None) } else { parse_port(v).map(Some) },
                |port: &Option<u16>| port.map_or_else(|| "-1".to_owned(), |p| p.to_string()),
                Some(25566),
            ),
            rmc_websocket_path: s.get(
                "rmc-websocket-path",
                |v| Some(if v.starts_with('/') { v.to_owned() } else { format!("/{v}") }),
                String::clone,
                "/".to_owned(),
            ),
            // 写错一段就整项不要：少信一个只是看不到真 IP，信错了会让人伪造
            rmc_trusted_proxies: s
                .get("rmc-trusted-proxies", |v| Some((v.to_owned(), proxies(v)?)), |v| v.0.clone(), Default::default())
                .1,
            rmc_real_ip_header: s.get(
                "rmc-real-ip-header",
                |v| Some(v.trim().to_owned()).filter(|v| !v.is_empty()),
                String::clone,
                "X-Forwarded-For".to_owned(),
            ),
            rmc_quic: s.boolean("rmc-quic", true),
            rmc_max_connections_per_ip: s.int("rmc-max-connections-per-ip", 0),
            rmc_account_server: s.string("rmc-account-server", "").trim().to_owned(),
            rmc_share_seed: s.boolean("rmc-share-seed", false),
        }
    }
}

/// 逗号隔开的 IP 段，空的是没有。
fn proxies(v: &str) -> Option<Vec<IpRange>> {
    v.split(',').map(str::trim).filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect()
}

/// 照 `Settings`：文件里的全部键值，加上读的时候积下的日志。
struct Settings {
    values: BTreeMap<String, String>,
    warnings: Vec<String>,
}

impl Settings {
    /// 照 `Settings.loadFromFile`：先当 UTF-8，不是就当 ISO-8859-1。文件不存在时是空的。
    /// 和原版不同：读不了（没有权限等）是错误，不当成空的，免得接着把文件盖掉。
    fn read(path: &Path) -> io::Result<Settings> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(match String::from_utf8(bytes) {
            Ok(text) => Settings::parse(&text),
            Err(e) => {
                let text: String = e.as_bytes().iter().map(|&b| char::from(b)).collect();
                let mut settings = Settings::parse(&text);
                settings.warnings.insert(0, format!("{} 不是 UTF-8，当成 ISO-8859-1 读", path.display()));
                settings
            }
        })
    }

    /// 照 `java.util.Properties.load`。同一个键写了几次的，后面的算数。
    fn parse(text: &str) -> Settings {
        let mut settings = Settings { values: BTreeMap::new(), warnings: Vec::new() };
        for line in logical_lines(text) {
            let (key, value) = split_entry(&line);
            let mut bad = false;
            let key = unescape(key, &mut bad);
            let value = unescape(value, &mut bad);
            if bad {
                // 原版在这里抛异常、起不来
                settings.warnings.push(format!("server.properties 里 {key} 这一行的 \\u 转义写坏了，原样留着"));
            }
            settings.values.insert(key, value);
        }
        settings
    }

    /// 照 `Properties.store(Writer)`：非 ASCII 的字直接写，不写成 `\uXXXX`。键的次序是 JDK 18 起排好的。
    fn render(&self) -> String {
        let mut out = format!("#Minecraft server properties\n#{}\n", Date::now().format());
        for (key, value) in &self.values {
            save_convert(key, true, &mut out);
            out.push('=');
            save_convert(value, false, &mut out);
            out.push('\n');
        }
        out
    }

    fn store(&self, path: &Path) -> io::Result<()> {
        write_file(path, &self.render())
    }

    /// 照 `Settings.get`：没有或解析不了用默认值，再把结果重新写成文字放回去（所以坏值会被默认值盖掉）。
    fn get<V>(
        &mut self,
        key: &str,
        deserializer: impl Fn(&str) -> Option<V>,
        serializer: impl Fn(&V) -> String,
        default: V,
    ) -> V {
        let result = match self.values.get(key) {
            None => default,
            Some(raw) => match deserializer(raw) {
                Some(v) => v,
                None => {
                    let used = serializer(&default);
                    self.warnings.push(format!("server.properties 里 {key} 的值不对：{raw}，改用 {used}"));
                    default
                }
            },
        };
        self.values.insert(key.to_owned(), serializer(&result));
        result
    }

    fn string(&mut self, key: &str, default: &str) -> String {
        self.get(key, |v| Some(v.to_owned()), String::clone, default.to_owned())
    }

    fn int(&mut self, key: &str, default: i32) -> i32 {
        self.get(key, |v| v.parse::<i32>().ok(), i32::to_string, default)
    }

    /// 照 `Boolean.valueOf`：不是 `true`（不分大小写）就是假，不算写错。
    fn boolean(&mut self, key: &str, default: bool) -> bool {
        self.get(key, |v| Some(v.eq_ignore_ascii_case("true")), bool::to_string, default)
    }

    /// 照 `dispatchNumberOrString`：认编号也认名字，写回名字。
    fn named(&mut self, key: &str, names: &[&str; 4], by_id: impl Fn(i32) -> u8, default: u8) -> u8 {
        let deserializer = |v: &str| match v.parse::<i32>() {
            Ok(n) => Some(by_id(n)),
            Err(_) => names.iter().position(|name| *name == v).map(|i| i as u8),
        };
        self.get(key, deserializer, |id: &u8| names[usize::from(*id)].to_owned(), default)
    }

    /// 照 `deserializePermission`：`PermissionLevel.byId` 把编号钳在 0～4。
    fn permission(&mut self, key: &str, default: u8) -> u8 {
        self.get(key, |v| v.parse::<i32>().ok().map(|n| n.clamp(0, 4) as u8), u8::to_string, default)
    }
}

fn parse_port(v: &str) -> Option<u16> {
    v.parse::<i32>().ok().and_then(|n| u16::try_from(n).ok())
}

/// Java 的 `Properties` 认的空白，比 `char::is_whitespace` 少。
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

/// 去掉注释和空行、接好续行，照 `Properties.LineReader`。
fn logical_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    // 不空就是上一行还没完
    let mut current = String::new();
    for line in text.replace("\r\n", "\n").split(['\n', '\r']) {
        let line = line.trim_start_matches(is_blank);
        if current.is_empty() && (line.is_empty() || line.starts_with(['#', '!'])) {
            continue;
        }
        let backslashes = line.bytes().rev().take_while(|b| *b == b'\\').count();
        if backslashes % 2 == 1 {
            current.push_str(&line[..line.len() - 1]);
        } else {
            current.push_str(line);
            lines.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// 键到第一个没转义的 `=`、`:` 或空白为止。两边都还没去转义。
fn split_entry(line: &str) -> (&str, &str) {
    let mut end = line.len();
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        if !escaped && (matches!(c, '=' | ':') || is_blank(c)) {
            end = i;
            break;
        }
        escaped = c == '\\' && !escaped;
    }
    let rest = line[end..].trim_start_matches(is_blank);
    let value = rest.strip_prefix(['=', ':']).unwrap_or(rest);
    (&line[..end], value.trim_start_matches(is_blank))
}

/// 照 `Properties.loadConvert`。`\u` 写坏了的原样留着，并把 `bad` 记成真。
fn unescape(s: &str, bad: &mut bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(c) = rest.chars().next() else { break };
        if c == 'u' {
            if let Some((c, len)) = unicode_escape(rest) {
                out.push(c);
                rest = &rest[len..];
            } else {
                *bad = true;
                out.push_str("\\u");
                rest = &rest[1..];
            }
            continue;
        }
        out.push(match c {
            't' => '\t',
            'n' => '\n',
            'r' => '\r',
            'f' => '\x0c',
            other => other,
        });
        rest = &rest[c.len_utf8()..];
    }
    out.push_str(rest);
    out
}

/// `s` 从 `u` 开始（反斜杠已经去掉）。返回字符和用掉的字节数；代理对要两个连着的转义。
fn unicode_escape(s: &str) -> Option<(char, usize)> {
    fn unit(s: &str) -> Option<u32> {
        let digits = s.strip_prefix('u')?.get(..4)?;
        // `from_str_radix` 会认开头的加号，先挡掉
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok()
    }
    let high = unit(s)?;
    if let Some(c) = char::from_u32(high) {
        return Some((c, 5));
    }
    let low = unit(s[5..].strip_prefix('\\')?)?;
    if !(0xd800..0xdc00).contains(&high) || !(0xdc00..0xe000).contains(&low) {
        return None;
    }
    char::from_u32(0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)).map(|c| (c, 11))
}

/// 照 `Properties.saveConvert`（`escapeUnicode` 为假）。值只有开头的空格要转义，键里的都要。
fn save_convert(s: &str, escape_space: bool, out: &mut String) {
    for (i, c) in s.char_indices() {
        match c {
            ' ' if i == 0 || escape_space => out.push_str("\\ "),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\x0c' => out.push_str("\\f"),
            '\\' | '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists::TestDir;

    /// 把 `content` 写成文件再读，返回读到的、日志、写回去的文本。
    fn load(content: impl AsRef<[u8]>) -> (DedicatedServerProperties, Vec<String>, String) {
        let dir = TestDir::new();
        let path = dir.path("server.properties");
        std::fs::write(&path, content).unwrap();
        let (properties, warnings) = DedicatedServerProperties::load(&path).unwrap();
        (properties, warnings, std::fs::read_to_string(&path).unwrap())
    }

    fn value(text: &str, key: &str) -> Option<String> {
        Settings::parse(text).values.get(key).cloned()
    }

    fn has_line(text: &str, line: &str) -> bool {
        text.lines().any(|l| l == line)
    }

    #[test]
    fn first_start_writes_defaults_in_key_order() {
        let dir = TestDir::new();
        let path = dir.path("server.properties");
        let (p, warnings) = DedicatedServerProperties::load(&path).unwrap();
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!((p.server_port, p.max_players, p.gamemode, p.difficulty), (25565, 20, 0, 1));
        assert_eq!((p.op_permission_level, p.function_permission_level, p.max_tick_time), (4, 2, 60_000));
        assert_eq!((p.rmc_websocket_port, p.rmc_websocket_path.as_str(), p.rmc_quic), (Some(25566), "/", true));

        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("#Minecraft server properties"));
        let date = lines.next().and_then(|l| l.strip_prefix('#')).expect("第二行是日期注释");
        assert!(Date::parse(date).is_some(), "{date}");
        let keys: Vec<&str> = lines.map(|l| l.split_once('=').expect("键=值").0).collect();
        assert_eq!(keys.len(), 55);
        assert!(keys.is_sorted(), "{keys:?}");
        for line in [
            "motd=A Minecraft Server",
            "max-players=20",
            "server-port=25565",
            "white-list=true",
            "rmc-websocket-port=25566",
            "rmc-trusted-proxies=",
            "rmc-real-ip-header=X-Forwarded-For",
            "gamemode=survival",
            "difficulty=easy",
            "level-seed=",
            "entity-broadcast-range-percentage=100",
            "rmc-share-seed=false",
            "chat-spam-threshold-seconds=10",
            "command-spam-threshold-seconds=10",
            "rmc-max-connections-per-ip=0",
            // 值里的冒号写出来带反斜杠，同 `Properties.store`
            "level-type=minecraft\\:normal",
            "generator-settings={}",
        ] {
            assert!(has_line(&text, line), "没有 {line}：\n{text}");
        }
        assert!(!dir.path("server.properties.tmp").exists());
        // 写出的再读回来一样
        assert_eq!(DedicatedServerProperties::load(&path).unwrap(), (p, Vec::new()));
    }

    #[test]
    fn reads_existing_values() {
        let (p, warnings, text) = load("motd=\\u4f60\\u597d world\nmax-players=3\nwhite-list=true\n");
        assert_eq!((p.motd.as_str(), p.max_players, p.white_list), ("你好 world", 3, true));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(has_line(&text, "motd=你好 world"));
    }

    #[test]
    fn bad_values_use_defaults() {
        let (p, warnings, text) = load("max-players=很多\nwhite-list=maybe\n");
        assert_eq!((p.max_players, p.white_list), (20, false));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("max-players"));
        assert!(has_line(&text, "max-players=20") && has_line(&text, "white-list=false"));
    }

    #[test]
    fn unknown_keys_are_kept() {
        let (_, _, text) = load("some-mod-key=abc\n");
        assert!(has_line(&text, "some-mod-key=abc") && has_line(&text, "max-players=20"));
    }

    #[test]
    fn numbers_and_names() {
        let (p, warnings, text) = load("gamemode=1\ndifficulty=hard\nop-permission-level=9\nfunction-permission-level=-3");
        assert_eq!((p.gamemode, p.difficulty, p.op_permission_level, p.function_permission_level), (1, 3, 4, 0));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(has_line(&text, "gamemode=creative") && has_line(&text, "op-permission-level=4"));

        let (p, warnings, _) = load("gamemode=7\ndifficulty=-1");
        assert_eq!((p.gamemode, p.difficulty, warnings.len()), (0, 3, 0));

        let (p, warnings, text) = load("gamemode=Creative\ndifficulty=x\nop-permission-level=x");
        assert_eq!((p.gamemode, p.difficulty, p.op_permission_level, warnings.len()), (0, 1, 4, 3));
        assert!(has_line(&text, "gamemode=survival") && has_line(&text, "difficulty=easy"));
    }

    #[test]
    fn ports_and_websocket_path() {
        let (p, warnings, text) = load("server-port=0\nrmc-websocket-port=-1\nrmc-websocket-path=play\nrmc-quic=FALSE");
        assert_eq!((p.server_port, p.rmc_websocket_port, p.rmc_quic), (0, None, false));
        assert_eq!(p.rmc_websocket_path, "/play");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(has_line(&text, "rmc-websocket-port=-1") && has_line(&text, "rmc-websocket-path=/play"));

        let (p, warnings, _) = load("server-port=65536\nrmc-websocket-port=-2\nrmc-websocket-path=");
        assert_eq!((p.server_port, p.rmc_websocket_port, warnings.len()), (25565, Some(25566), 2));
        assert_eq!(p.rmc_websocket_path, "/");
    }

    #[test]
    fn separators_and_comments() {
        let text = "# a=1\n  ! b=1\n\n  c = 1 \r\nd:2\re 3\nf\t=\t=4\ng\nh\\=\\:\\ i=5\nc2==";
        let expected = [("c", "1 "), ("d", "2"), ("e", "3"), ("f", "=4"), ("g", ""), ("h=: i", "5"), ("c2", "=")];
        for (key, v) in expected {
            assert_eq!(value(text, key).as_deref(), Some(v), "{key}");
        }
        assert_eq!(Settings::parse(text).values.len(), expected.len());
    }

    #[test]
    fn continuation_lines() {
        assert_eq!(value("a=1,\\\n   2,\\\r\n\t3\nb=4", "a").as_deref(), Some("1,2,3"));
        // 偶数个反斜杠不续行
        let text = "a=1\\\\\nb=2";
        assert_eq!((value(text, "a").as_deref(), value(text, "b").as_deref()), (Some("1\\"), Some("2")));
        // 续行里的 # 不是注释；空行让续行结束；注释不续行
        assert_eq!(value("a=1\\\n#2", "a").as_deref(), Some("1#2"));
        let text = "a=1\\\n\nb=2\n#x\\\nc=3";
        assert_eq!(value(text, "a").as_deref(), Some("1"));
        assert_eq!((value(text, "b").as_deref(), value(text, "c").as_deref()), (Some("2"), Some("3")));
        // 文件在反斜杠后面就完了
        assert_eq!(value("a=1\\", "a").as_deref(), Some("1"));
    }

    #[test]
    fn escapes() {
        assert_eq!(value("a=\\t\\n\\r\\f\\x\\\\\\=\\你", "a").as_deref(), Some("\t\n\r\x0cx\\=你"));
        assert_eq!(value("a=\\uD83D\\uDE00!", "a").as_deref(), Some("😀!"));
    }

    #[test]
    fn bad_unicode_escapes_are_kept() {
        for raw in ["\\u12", "\\uzzzz", "\\u+123", "\\u你好", "\\uD83D", "\\uD83Dx", "\\uD83D\\u0041", "\\uDE00\\uD83D"] {
            let (p, warnings, text) = load(format!("motd={raw}"));
            let expected = if raw.ends_with("0041") { "\\uD83DA" } else { raw };
            assert_eq!(p.motd, expected);
            assert_eq!(warnings.len(), 1, "{raw}：{warnings:?}");
            assert!(warnings[0].contains("motd"));
            // 写回去的是转义过的反斜杠，下次读还是这个值，也不再警告
            let (again, warnings, _) = load(text);
            assert_eq!((again.motd.as_str(), warnings.len()), (expected, 0));
        }
    }

    #[test]
    fn written_like_java() {
        let mut settings = Settings::parse("");
        settings.values.insert("a b".into(), "  x y:=#!\\\t\n你😀".into());
        let text = settings.render();
        assert_eq!(text.lines().nth(2), Some("a\\ b=\\  x y\\:\\=\\#\\!\\\\\\t\\n你😀"));
        assert_eq!(Settings::parse(&text).values, settings.values);
    }

    #[test]
    fn falls_back_to_latin1() {
        let (p, warnings, text) = load(b"motd=caf\xe9");
        assert_eq!((p.motd.as_str(), warnings.len()), ("café", 1));
        assert!(has_line(&text, "motd=café"));
    }

    #[test]
    fn store_value_keeps_the_rest() {
        let dir = TestDir::new();
        let path = dir.path("server.properties");
        std::fs::write(&path, "some-mod-key=a b\nwhite-list=false\n").unwrap();
        DedicatedServerProperties::store_value(&path, "white-list", "true").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().skip(2).collect::<Vec<_>>(), ["some-mod-key=a b", "white-list=true"]);
    }

    #[test]
    fn unreadable_file_is_an_error() {
        let dir = TestDir::new();
        let path = dir.path("server.properties");
        std::fs::create_dir(&path).unwrap();
        assert!(DedicatedServerProperties::load(&path).is_err());
    }
}
