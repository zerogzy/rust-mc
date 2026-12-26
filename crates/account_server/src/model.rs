//! 库里的行。字段照 blessing-skin 的表，名字也照它的（`uid`、`tid` 这些编号统一叫 `id`）。

use serde::{Deserialize, Serialize};
use int_enums::int_enum;

use crate::db::Row;

/// 把整数枚举按整数存（blessing-skin 的接口也是整数）。
mod int_enums {
    macro_rules! int_enum {
        ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $var:ident = $n:literal),* $(,)? }) => {
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
            pub enum $name { $($(#[$vdoc])* $var = $n),* }

            impl $name {
                pub fn from_i64(n: i64) -> Option<$name> {
                    match n { $($n => Some($name::$var),)* _ => None }
                }
            }

            impl serde::Serialize for $name {
                fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                    s.serialize_i64(*self as i64)
                }
            }

            impl<'de> serde::Deserialize<'de> for $name {
                fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<$name, D::Error> {
                    let n = <i64 as serde::Deserialize>::deserialize(d)?;
                    $name::from_i64(n).ok_or_else(|| serde::de::Error::custom(format!("不认识的值 {n}")))
                }
            }
        };
    }
    pub(super) use int_enum;
}

int_enum! {
    /// 权限，数值照 blessing-skin 的 `User::BANNED` 等，能比大小。
    Permission {
        Banned = -1,
        Normal = 0,
        Admin = 1,
        SuperAdmin = 2,
    }
}

/// 材质的种类，名字照 blessing-skin：`steve` 是普通手臂，`alex` 是细手臂。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextureKind {
    Steve,
    Alex,
    Cape,
}

impl TextureKind {
    pub fn is_cape(self) -> bool {
        self == TextureKind::Cape
    }

    /// 规范里的材质模型。
    pub fn model(self) -> &'static str {
        if self == TextureKind::Alex { "slim" } else { "default" }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct User {
    pub id: u64,
    /// 规范里的用户 ID，无符号 UUID。改邮箱不变。
    pub uuid: String,
    pub email: String,
    pub nickname: String,
    /// argon2id 的 PHC 字符串。
    pub password: String,
    pub score: i64,
    /// 头像用的材质，0 是没有。
    pub avatar: u64,
    pub permission: Permission,
    pub ip: String,
    pub verified: bool,
    pub locale: Option<String>,
    pub is_dark_mode: bool,
    pub register_at: i64,
    pub last_sign_at: i64,
}

impl Default for User {
    fn default() -> Self {
        User {
            id: 0,
            uuid: String::new(),
            email: String::new(),
            nickname: String::new(),
            password: String::new(),
            score: 0,
            avatar: 0,
            permission: Permission::Normal,
            ip: String::new(),
            verified: false,
            locale: None,
            is_dark_mode: false,
            register_at: 0,
            last_sign_at: 0,
        }
    }
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.permission >= Permission::Admin
    }

    pub fn is_banned(&self) -> bool {
        self.permission == Permission::Banned
    }
}

/// 邮箱、角色名比较时不分大小写。
pub fn fold(name: &str) -> String {
    name.to_lowercase()
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum UserKey {
    Email(String),
    Ip(String),
}

impl Row for User {
    const TABLE: &'static str = "users";
    type Key = UserKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<UserKey> {
        vec![UserKey::Email(fold(&self.email)), UserKey::Ip(self.ip.clone())]
    }
}

/// 角色。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    pub id: u64,
    pub uid: u64,
    pub name: String,
    /// 无符号 UUID。
    pub uuid: String,
    /// 皮肤、披风的材质编号，0 是没有。
    pub tid_skin: u64,
    pub tid_cape: u64,
    pub last_modified: i64,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlayerKey {
    Owner(u64),
    Name(String),
    Uuid(String),
    Texture(u64),
}

impl Row for Player {
    const TABLE: &'static str = "players";
    type Key = PlayerKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<PlayerKey> {
        let mut keys = vec![PlayerKey::Owner(self.uid), PlayerKey::Name(fold(&self.name)), PlayerKey::Uuid(self.uuid.clone())];
        keys.extend([self.tid_skin, self.tid_cape].into_iter().filter(|t| *t != 0).map(PlayerKey::Texture));
        keys
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Texture {
    #[serde(default)]
    pub id: u64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: TextureKind,
    /// 文件内容的 SHA-256，也是文件名。
    pub hash: String,
    /// 占多少 KB，向上取整。
    pub size: i64,
    pub uploader: u64,
    pub public: bool,
    pub upload_at: i64,
    pub likes: i64,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextureKey {
    Hash(String),
    Uploader(u64),
}

impl Row for Texture {
    const TABLE: &'static str = "textures";
    type Key = TextureKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<TextureKey> {
        vec![TextureKey::Hash(self.hash.clone()), TextureKey::Uploader(self.uploader)]
    }
}

/// 衣柜里的一件。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClosetItem {
    #[serde(default)]
    pub id: u64,
    pub uid: u64,
    pub tid: u64,
    pub name: String,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClosetKey {
    Owner(u64),
    Texture(u64),
    Item(u64, u64),
}

impl Row for ClosetItem {
    const TABLE: &'static str = "closet";
    type Key = ClosetKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<ClosetKey> {
        vec![ClosetKey::Owner(self.uid), ClosetKey::Texture(self.tid), ClosetKey::Item(self.uid, self.tid)]
    }
}

/// Yggdrasil 的令牌。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Token {
    #[serde(default)]
    pub id: u64,
    /// `accessToken` 的 SHA-256。原文只在颁发时出现一次。
    pub hash: String,
    pub client_token: String,
    pub uid: u64,
    /// 绑定的角色编号，0 是没绑。
    pub player: u64,
    pub issued_at: i64,
    /// 绑定的角色改了名，只能拿来刷新。
    pub stale: bool,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TokenKey {
    Hash(String),
    Owner(u64),
    Player(u64),
}

impl Row for Token {
    const TABLE: &'static str = "tokens";
    type Key = TokenKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<TokenKey> {
        vec![TokenKey::Hash(self.hash.clone()), TokenKey::Owner(self.uid), TokenKey::Player(self.player)]
    }
}

/// 网页的登录会话。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebSession {
    #[serde(default)]
    pub id: u64,
    /// 会话号的 SHA-256。
    pub hash: String,
    pub uid: u64,
    /// 勾了"记住我"。
    pub keep: bool,
    /// 上次用是什么时候，隔一阵才写一次。
    pub seen_at: i64,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SessionKey {
    Hash(String),
    Owner(u64),
}

impl Row for WebSession {
    const TABLE: &'static str = "sessions";
    type Key = SessionKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<SessionKey> {
        vec![SessionKey::Hash(self.hash.clone()), SessionKey::Owner(self.uid)]
    }
}

int_enum! {
    /// 举报处理到哪了，数值照 blessing-skin 的 `Report::PENDING` 等。
    ReportStatus {
        Pending = 0,
        Resolved = 1,
        Rejected = 2,
    }
}

/// 对一个材质的举报。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    #[serde(default)]
    pub id: u64,
    pub tid: u64,
    /// 举报时材质的上传者，材质删了也还在。
    pub uploader: u64,
    pub reporter: u64,
    pub reason: String,
    pub status: ReportStatus,
    pub report_at: i64,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReportKey {
    Reporter(u64),
    Texture(u64),
}

impl Row for Report {
    const TABLE: &'static str = "reports";
    type Key = ReportKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<ReportKey> {
        vec![ReportKey::Reporter(self.reporter), ReportKey::Texture(self.tid)]
    }
}

/// 给一个用户的站内通知，正文是 Markdown。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notice {
    #[serde(default)]
    pub id: u64,
    pub uid: u64,
    pub title: String,
    pub content: String,
    pub created_at: i64,
    pub read_at: Option<i64>,
}

impl Row for Notice {
    const TABLE: &'static str = "notifications";
    /// 收的人。
    type Key = u64;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<u64> {
        vec![self.uid]
    }
}

/// 管理员改过的一条界面文字。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LangLine {
    #[serde(default)]
    pub id: u64,
    pub group: String,
    pub key: String,
    /// 语言 → 文字。
    pub text: std::collections::BTreeMap<String, String>,
}

impl Row for LangLine {
    const TABLE: &'static str = "language_lines";
    /// `组.键`。
    type Key = String;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<String> {
        vec![format!("{}.{}", self.group, self.key)]
    }
}

/// 一次 Yggdrasil 接口的动作，照插件的 `ygg_log` 表。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct YggLog {
    #[serde(default)]
    pub id: u64,
    pub action: String,
    pub uid: u64,
    /// 角色编号，0 是没有。
    pub player: u64,
    pub ip: String,
    pub time: i64,
}

impl Row for YggLog {
    const TABLE: &'static str = "ygg_log";
    /// 用户编号。
    type Key = u64;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<u64> {
        vec![self.uid]
    }
}

/// 用户建的 OAuth2 应用。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OauthClient {
    #[serde(default)]
    pub id: u64,
    pub uid: u64,
    pub name: String,
    /// 回调地址，几个的用逗号隔开。
    pub redirect: String,
    /// 原文，管理页上要显示。公开应用没有。
    pub secret: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Row for OauthClient {
    const TABLE: &'static str = "oauth_clients";
    /// 建它的用户。
    type Key = u64;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<u64> {
        vec![self.uid]
    }
}

/// 发给应用的一对令牌，两个一起过期。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OauthToken {
    #[serde(default)]
    pub id: u64,
    pub client: u64,
    pub uid: u64,
    pub scopes: Vec<String>,
    /// 访问令牌的 SHA-256。
    pub hash: String,
    /// 刷新令牌的 SHA-256。
    pub refresh_hash: String,
    pub created_at: i64,
    pub expires_at: i64,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum OauthTokenKey {
    Access(String),
    Refresh(String),
    Owner(u64),
    Client(u64),
}

impl Row for OauthToken {
    const TABLE: &'static str = "oauth_tokens";
    type Key = OauthTokenKey;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<OauthTokenKey> {
        vec![
            OauthTokenKey::Access(self.hash.clone()),
            OauthTokenKey::Refresh(self.refresh_hash.clone()),
            OauthTokenKey::Owner(self.uid),
            OauthTokenKey::Client(self.client),
        ]
    }
}

/// 改过的站点设置。没改过的用 [`crate::options`] 里的默认值。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OptionRow {
    #[serde(default)]
    pub id: u64,
    pub name: String,
    pub value: String,
}

impl Row for OptionRow {
    const TABLE: &'static str = "options";
    type Key = String;

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn keys(&self) -> Vec<String> {
        vec![self.name.clone()]
    }
}
