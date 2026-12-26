# account-web：账号服务器的网页

## Why

`account-server` 只有游戏用的接口和一条建账号的命令，玩家没法自己注册、换皮肤，管理员没法改设置。blessing-skin 的这些事都在网页上做，要照它做全。

## What Changes

- 网页登录：会话、记住我、图片验证码和 reCAPTCHA、注册、登出、补邮箱、深色模式、五种语言。
- 用户中心：用量、公告、签到、通知、角色、衣柜、个人资料、我的举报、快速配置启动器、接口日志。
- 皮肤库：列出、筛选、搜索、排序、分页、详情、上传、改名、改类型、公开或私有、删除、下载、举报。
- 管理后台：概况和曲线、用户、角色、衣柜、举报、发通知、积分、站点设置、外观、资源、改界面文字、运行状态、Yggdrasil 设置。
- 头像图、预览图；安装向导；首页；`/.well-known/change-password`。
- 路径、请求字段、`{code, message, data}` 的响应照 blessing-skin，别人给它写的脚本能直接用。
- 不在这里：OAuth2 和 `/api`（单独的变更 `account-oauth`），发信（`account-mail`）。

## Capabilities

### New Capabilities

- `account-web`：账号服务器的网页和网页接口。

### Modified Capabilities

无。

## Impact

- 只动 `crates/account_server`；新依赖 `pulldown-cmark`（公告、通知、上传须知用 Markdown），纯 Rust；工作区已有的 `ureq` 从测试依赖改成正式依赖（向 reCAPTCHA 核对答案）。
- 数据库加会话、通知、举报、改过的界面文字、接口日志几张表；`account-server` 建的数据目录直接能用。
