# account-login 设计

## Context

原版的入服验证（`ServerLoginPacketListenerImpl`、`ClientHandshakePacketListenerImpl`）：

1. 客户端发 `hello`（名字、UUID）。
2. 服务器发 `hello`（服务器 id，恒为空串；RSA 公钥；4 字节挑战；要不要验证）。
3. 客户端生成 AES 密钥，算 `摘要 = SHA1(服务器 id + AES 密钥 + 公钥)`，向账号服务器 `join(令牌, 角色, 摘要)`。
4. 客户端发 `key`：用公钥加密的 AES 密钥和挑战；之后两边都用 AES 加密。
5. 服务器解出 AES 密钥，算同一个摘要，问账号服务器 `hasJoined(名字, 摘要[, ip])`，得到带签名属性的档案。
6. 之后照常：查封禁和白名单、踢同名、`login_finished`。

防转发靠的是：摘要里有服务器的公钥，恶意服务器 M 转发正主 S 的公钥时解不出 AES 密钥，后面的流量全加密，M 只能原样搬运，做不了事；M 换成自己的公钥时，摘要对不上，S 那边 `hasJoined` 失败。

## Goals / Non-Goals

目标：同样的安全性质，用传输层已有的加密实现；接口和 authlib-injector 的服务端技术规范一致，blessing-skin、LittleSkin 能直接当账号服务器。

不做：客户端界面和皮肤显示（`account-client`）；账号服务器（账号站另做）；微软正版登录（用户定了不做）；聊天签名（`enforce-secure-profile`，记 `debt.md`）。

## Decisions

### D1 会话密钥代替 AES 和 RSA

传输层给每条网络连接一个 32 字节的会话密钥 `ConnInfo::session`，只有两端知道，两段不同的加密连接给出的不同。登录的摘要用它代替 AES 密钥和公钥：`SHA1(服务器 id + 会话密钥 + 挑战)`，写法照原版（`new BigInteger(..).toString(16)`，有负号）。`key` 包只表示"我 join 完了"，回显挑战。

- 两种传输都在 `net` 的握手里各带一个临时 X25519 公钥，`会话密钥 = HKDF-SHA256(盐 = SHA256(hello ‖ welcome ‖ 导出密钥), 共享密钥)`，三段各自前面写上 8 字节的长度。
- QUIC：导出密钥是 TLS 1.3 的（RFC 5705，`export_keying_material`）。中间人必须各建一条 TLS，两条导出的不同。
- WebSocket：`ws://` 没有加密，`wss://` 过 CDN 时 TLS 只到 CDN，都不能当两端的密钥。所以导出密钥那一段是空的；握手之后每一帧用从它派生的 AES-256-GCM 加密，两个方向各一把，计数器当随机数。中间人换了公钥，两边的会话密钥就不同；不换，就看不到也改不了内容。CDN 看不到令牌、聊天和 IP 以外的东西。
- 不多一个来回：公钥放在原来就有的 `hello`、`welcome` 里。直连的 `wss://` 会加密两遍，不为它分情况。
- 内存通道没有会话密钥，照原版不验证。

不照搬 AES/CFB8 加 RSA：QUIC 已经有认证加密，再套一层 CFB8 没有认证、更慢；另外 `ring` 不能做 RSA 解密，要多一个有已知时序问题的依赖。

### D2 协议层只管流程，验证由调用方给

`protocol` 不发 HTTP。两个会堵的接口，框架放到单独的线程上跑，`tick` 里取结果：

```rust
/// 服务端：问账号服务器。照 `MinecraftSessionService.hasJoinedServer`。
pub trait SessionVerifier: Send + Sync {
    fn has_joined(&self, name: &str, server_hash: &str, ip: Option<IpAddr>) -> Result<Option<GameProfile>, Unavailable>;
}
/// 客户端：照 `joinServer`。错误是已经写好的断开原因。
pub trait SessionJoiner: Send + Sync {
    fn join(&self, server_hash: &str) -> Result<(), Component>;
}
```

- `ServerOptions::verifier: Option<Arc<dyn SessionVerifier>>`，`None` 是离线模式。`ClientOptions::joiner: Option<Arc<dyn SessionJoiner>>`，`None` 是没登录。
- 服务端阶段：`Hello` →（有 `verifier` 且不是内存通道）`Key` → `Authenticating` → 原来的 `WaitingForDupeDisconnect`。`Authenticating` 期间再收到登录包就断开；登录时限照旧从连上算起，验证卡住也会到时。
- 失败的原因照原版：查无此会话 `multiplayer.disconnect.unverified_username`，账号服务器连不上 `multiplayer.disconnect.authservers_down`。
- 名字以账号服务器给的为准；档案先验证名字合法，防止账号服务器给出进不来的名字。
- 客户端没登录却被要求验证时，原因是 `disconnect.loginFailedInfo`，参数 `disconnect.loginFailedInfo.invalidSession`，和原版拿着无效令牌一样。
- 单人（`singleplayer_profile`）的内存连接照旧。开放局域网以后（`multiplayer-screens`）原版在验证失败时照样放人，那时再加。

### D3 档案的属性

`GameProfile` 加 `properties: Vec<Property { name, value, signature }>`，上限照 `GAME_PROFILE_PROPERTIES`：最多 16 条，名字 64、值 32767、签名 1024 字符。`login_finished` 和 `player_info_update` 的 `ADD_PLAYER` 都带。状态查询的样本不带属性。

### D4 `account` crate

- `Api::discover(地址)`：没写协议的补 `https://`；GET 它，有 `X-Authlib-Injector-API-Location` 就跟过去一次（指向自己的忽略）；再 GET 接口根取元数据：服务器名、`skinDomains`、签名公钥、功能选项。连不上和不是账号服务器分开报。
- 调用：`authenticate/refresh/validate/invalidate/signout/join/has_joined/profile/profiles_by_name`。请求和响应的字段、错误照规范；错误分成 `Unavailable`（连不上、5xx、不是 JSON）、`Rejected { error, message }`（账号服务器说不行）。
- 响应最多读 1 MB，连接 5 秒、整个请求 15 秒。不跟跨协议降级的跳转。
- `http://` 只在地址是回环时不警告，其余由调用方警告一行（规范要求 HTTPS）。
- 密码和令牌的类型没有 `Debug` 内容，错误里不带请求体。
- 材质：`Textures::unpack(property, &keys)`，照 `YggdrasilMinecraftSessionService.unpackTextures`：先看签名（`SIGNED`、`UNSIGNED`、`INVALID`，签名是 SHA1withRSA），再解 Base64 和 JSON；网址的域名不在白名单的不要（规则照规范的 `skinDomains`，默认有 `.minecraft.net`、`.mojang.com`）。

### D5 专用服务器

- `online-mode`：名字和默认值（`true`）照原版。`rmc-account-server` 默认空。
- 两个都有才验证。启动时取一次元数据，取不到不算启动失败：警告一行，验证时照样去问，问不到就是 `authservers_down`，**不会退回离线模式**。
- `online-mode=true` 而 `rmc-account-server` 空着：照现在的，警告后按离线模式跑。原版这时用微软的账号，用户 2026-12-26 定了不做微软正版，所以没有默认的账号服务器可用。
- `prevent-proxy-connections=true` 时 `hasJoined` 带上客户端的 IP。
- `login` 包的 `online_mode` 照实填。
- 名单已经按 UUID 认人；改名以后名单里的名字下次写盘时更新，照原版。

### D6 测试用的账号服务器

`account` 里 `fake` 模块（特性 `fake-server`，只有测试开）：标准库的 `TcpListener`，回环地址随机端口，`authserver`、`sessionserver` 全部接口、签名、材质，丢掉时关。RSA 密钥在进程里现生成一次。`rsa` crate 只由这个特性带进来，不进产品。

## Risks / Trade-offs

- [账号服务器被攻破就能冒充任何人] → 和原版一样，地址由服主自己填。
- [加密占 CPU] → AES-NI 下每核约几个 GB/s，`bench.md` 量 WebSocket 吞吐前后的数字。
- [改了传输版本] → 联机还没接进游戏，没有旧的客户端在用。
- [验证各开一个线程] → 照原版；同时存在的数目受连接数上限限制。
- [`ws://` 上第一帧 `hello`、`welcome` 是明文] → 里面只有版本和检查数据，不放秘密；它们进了 HKDF 的盐，改一个字节两边就对不上。
