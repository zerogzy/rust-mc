# account-login：入服验证

## Why

用户 2026-12-26："关于账号系统，也开始动工吧，参考原版的机制设计账号系统，可以参考 blessing-skin-server"。现在专用服务器只有离线模式，谁都能用任何名字进来，包括管理员的名字，白名单和封禁也就认不了人。

账号系统分两个变更：这一个做入服验证（协议、账号服务器的接口、专用服务器）；`account-client` 做客户端的登录界面、存令牌、皮肤和披风的下载和显示。账号服务器由账号站会话另写，兼容 blessing-skin；两边只靠 Yggdrasil 接口相连。

## What Changes

- 新 crate `account`：照 authlib-injector 的 Yggdrasil 规范访问账号服务器。登录、刷新、验证、吊销、登出，`join`、`hasJoined`，查档案、按名字查，读 `textures` 属性并验签名，从首页地址找到接口地址（ALI）。
- `net`：每条网络连接有一个只有两端知道的会话密钥（`ConnInfo::session`），中间人转发时两边不一样；WebSocket 在 TLS 之外再加一层端到端加密。**传输协议版本加一**，新旧两端互连会报版本不同。
- `protocol`：登录阶段加 `hello`（下行）、`key`（上行）两个包和验证的流程；`GameProfile` 带属性（皮肤等），随 `login_finished` 和玩家列表发给客户端。
- `server`：`online-mode` 起作用；新配置 `rmc-account-server`（账号服务器的接口根地址）；`prevent-proxy-connections` 起作用。名单本来就按 UUID 认人，验证过以后 UUID 是账号的。

## Capabilities

### New Capabilities

- `account-auth`: 账号服务器的接口（客户端这一侧）和材质属性的签名

### Modified Capabilities

- `net-transport`: 会话密钥、WebSocket 的端到端加密
- `net-protocol`: 登录时验证账号，档案带属性
- `dedicated-server`: `online-mode`、`rmc-account-server`

## Impact

- `crates/account`（新）、`crates/net`、`crates/protocol`、`crates/server`。`client` 不依赖它们，单人游戏不受影响。
- 依赖：`ureq`（已在工作区，`mods/real_earth/earth` 用）、`base64`（已在 `Cargo.lock`）、`ring`（`net` 已用）；测试用的 `rsa`（纯 Rust，只进测试）。
