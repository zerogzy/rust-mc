//! 命令行里的账号：由启动器给，照原版 26.3 的 `net.minecraft.client.main.Main`（launcher-account 的 design.md D2）。
//!
//! 出错的原因里只写参数的名字，不写值：令牌不能进日志。

use std::sync::Arc;

use account::{Api, Secret, User};
use protocol::{SessionVerifier, Uuid};

const USERNAME: &str = "--username";
const UUID: &str = "--uuid";
const ACCESS_TOKEN: &str = "--accessToken";
/// 账号服务器的接口根地址。原版没有这个参数，Java 那边是 `-javaagent:authlib-injector.jar=<地址>`。
const YGGDRASIL_ROOT: &str = "--yggdrasilRoot";
/// 启动器会给原版传、这里用不上的，连值一起收下不管。
const UNUSED: [&str; 3] = ["--userType", "--xuid", "--clientId"];
/// 协议里名字最长多少（`ByteBufCodecs.PLAYER_NAME`），按 UTF-16 算。
const NAME_MAX: usize = 16;

/// 启动器说这次玩的是谁。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchUser {
    pub name: String,
    pub id: Uuid,
    /// 接口根地址和令牌；离线的没有。
    pub account: Option<(String, Secret)>,
}

impl Default for LaunchUser {
    fn default() -> Self {
        let name = sim::hooks::command::PLAYER_NAME;
        LaunchUser { name: name.into(), id: Uuid::offline_player(name), account: None }
    }
}

impl LaunchUser {
    /// 有账号的从这时起在后台查皮肤。
    pub fn start(&self) -> User {
        match &self.account {
            Some((root, token)) => User::online(self.id, &self.name, root, token.clone()),
            None => User::offline(self.id, &self.name),
        }
    }
}

/// 对局域网开放时怎么验证来客：房主有账号，来客也要有同一个账号服务器的账号；离线的不验证。
pub fn verifier(user: &User) -> Option<Arc<dyn SessionVerifier>> {
    Some(user.account_server()?)
}

/// 把账号的参数从命令行（不含程序名）里挑出来，返回剩下的。`--名字 值` 和 `--名字=值` 都认。
pub fn split(args: &[String]) -> Result<(LaunchUser, Vec<String>), String> {
    let [mut name, mut id, mut token, mut root] = [const { None::<String> }; 4];
    let mut rest = Vec::new();
    let mut it = args.iter().peekable();
    while let Some(arg) = it.next() {
        let (key, inline) = match arg.split_once('=') {
            Some((k, v)) => (k, Some(v.to_owned())),
            None => (arg.as_str(), None),
        };
        let to = match key {
            USERNAME => Some(&mut name),
            UUID => Some(&mut id),
            ACCESS_TOKEN => Some(&mut token),
            YGGDRASIL_ROOT => Some(&mut root),
            _ if UNUSED.contains(&key) => None,
            _ => {
                rest.push(arg.clone());
                continue;
            }
        };
        // 后面跟的是别的参数，多半是漏写了值
        let value = inline.or_else(|| it.next_if(|v| !v.starts_with("--")).cloned());
        if let Some(to) = to {
            *to = Some(value.ok_or_else(|| format!("{key} 后面没有值"))?);
        }
    }
    let default = LaunchUser::default();
    let name = name.unwrap_or(default.name);
    if !(1..=NAME_MAX).contains(&name.encode_utf16().count()) {
        return Err(format!("{USERNAME} 的名字要有 1 到 {NAME_MAX} 个字"));
    }
    let id = id.and_then(|v| {
        let id = account::parse_uuid(&v);
        if id.is_none() {
            eprintln!("{UUID} 不是 UUID：{v}，改用由名字算的");
        }
        id
    });
    if root.as_deref().is_some_and(|r| Api::at_root(r).is_err()) {
        return Err(format!("{YGGDRASIL_ROOT} 不是网址"));
    }
    let user = LaunchUser {
        id: id.unwrap_or_else(|| Uuid::offline_player(&name)),
        name,
        account: root.zip(token.filter(|t| !t.is_empty()).map(Secret::new)),
    };
    Ok((user, rest))
}
