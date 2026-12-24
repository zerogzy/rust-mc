use std::fmt;
use std::str::FromStr;

/// 地址里的协议。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    Quic,
    Ws,
    Wss,
}

impl Scheme {
    fn name(self) -> &'static str {
        match self {
            Scheme::Quic => "quic",
            Scheme::Ws => "ws",
            Scheme::Wss => "wss",
        }
    }

    fn default_port(self) -> Option<u16> {
        match self {
            Scheme::Quic => None,
            Scheme::Ws => Some(80),
            Scheme::Wss => Some(443),
        }
    }
}

/// 服务器地址：`quic://主机:端口`、`ws://主机[:端口]/路径`、`wss://主机[:端口]/路径`。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Address {
    pub scheme: Scheme,
    /// 域名（小写）或 IP；IPv6 不带方括号。
    pub host: String,
    pub port: u16,
    /// WebSocket 的路径，以 `/` 开头；QUIC 是空的。
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressError(pub String);

impl Address {
    /// `主机:端口`，记指纹用它当键。
    pub fn host_port(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

impl FromStr for Address {
    type Err = AddressError;

    fn from_str(s: &str) -> Result<Address, AddressError> {
        let bad = |why: &str| AddressError(format!("地址 {s} 不对：{why}"));
        let (scheme, rest) = s.split_once("://").ok_or_else(|| bad("要以 quic://、wss:// 或 ws:// 开头"))?;
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "quic" => Scheme::Quic,
            "ws" => Scheme::Ws,
            "wss" => Scheme::Wss,
            _ => return Err(bad("只认 quic://、wss://、ws://")),
        };
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let path = match scheme {
            Scheme::Quic if path.is_empty() || path == "/" => String::new(),
            Scheme::Quic => return Err(bad("quic:// 没有路径")),
            _ if path.is_empty() => "/".to_owned(),
            _ if path.bytes().any(|b| b <= b' ' || b == 0x7f || b == b'#' || !b.is_ascii()) => {
                return Err(bad("路径里有不能用的字符"));
            }
            _ => path.to_owned(),
        };
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (host, after) = v6.split_once(']').ok_or_else(|| bad("方括号没有配对"))?;
            host.parse::<std::net::Ipv6Addr>().map_err(|_| bad("不是 IPv6 地址"))?;
            let port = match after {
                "" => None,
                a => Some(a.strip_prefix(':').ok_or_else(|| bad("方括号后面只能是端口"))?),
            };
            (host, port)
        } else {
            match authority.split_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            }
        };
        let ok = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b':');
        if host.is_empty() || !host.bytes().all(ok) {
            return Err(bad("主机名不对"));
        }
        let port = match port {
            Some(p) => p.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| bad("端口不对"))?,
            None => scheme.default_port().ok_or_else(|| bad("quic:// 要写端口"))?,
        };
        Ok(Address { scheme, host: host.to_ascii_lowercase(), port, path })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://{}{}", self.scheme.name(), self.host_port(), self.path)
    }
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AddressError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_addresses() {
        for s in [
            "", "quic://", "quic://:1", "quic://a:0", "quic://a:65536", "quic://[::1:7000", "quic://[::1]7000",
            "quic://[zz]:1", "ws://a b/", "ws://a/b c", "ws://a/中", "wss://a:x/", "play.example.com", "ws://u@h/",
        ] {
            assert!(s.parse::<Address>().is_err(), "{s}");
        }
    }

    #[test]
    fn normalizes() {
        let a: Address = "WSS://Play.Example.COM/Mc?x=1".parse().unwrap();
        assert_eq!(a.to_string(), "wss://play.example.com:443/Mc?x=1");
        assert_eq!("quic://a:1/".parse::<Address>().unwrap().to_string(), "quic://a:1");
    }
}
