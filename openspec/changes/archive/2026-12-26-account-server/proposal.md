## Why

用户 2026-12-26 定了账号系统开工：账号服务器自己写、接口兼容 blessing-skin 加 `yggdrasil-api` 插件，第一版做全。游戏那一半（入服验证、登录界面、皮肤）联机丙在做，两半之间只有 Yggdrasil 接口。这个变更先把接口和存储立起来，游戏那一半就能接真的账号服务器；网页、邮件、命令行管理在后面三个变更做（分法见 design.md）。

## What Changes

- 新 crate `crates/account_server`：账号服务器的库和程序。`account_server serve <目录>` 单独跑；库的 `start(配置)` 返回句柄，以后嵌进专用服务器用。
- 存储：用户、角色、材质、衣柜、令牌、站点设置、签名私钥，都在数据目录里；断电不留半条写入。
- Yggdrasil 接口全套，挂在 `/api/yggdrasil`：接口根元数据、登录、刷新、验证、吊销、登出、入服（join）、验证入服（hasJoined）、按 UUID 查档案、按名字查一个和批量查、材质上传和清除、签名公钥、聊天签名用的玩家证书；全站响应带 API 地址指示（ALI）头。
- 材质文件 `/textures/<哈希>`，CustomSkinAPI 的 `/<角色名>.json`、`/csl/<角色名>.json`，`/raw/<编号>`。
- 上传的 PNG 先看尺寸再解码，重新编码去掉无关数据。
- 建账号先用命令行 `account_server register`（网页注册在下一个变更）。

## Capabilities

### New Capabilities

- `account-server`：账号服务器的存储、Yggdrasil 接口、签名、材质文件、启动和关闭。

### Modified Capabilities

无。

## Impact

- 新 crate `crates/account_server`；根 `Cargo.lock` 多几个纯 Rust 依赖（清单在 design.md）。
- 不改 `client`、`game`、`sim`、`server`、`protocol`、`net`。
- `README.md` 的模块表加一行。
