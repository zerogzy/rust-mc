# account-mail：发信、找回密码、验证邮箱

## Why

忘了密码的用户现在只能找管理员改；开着 `require_verification` 时也只能由管理员手工标成已验证。blessing-skin 这两件事都靠发信自己办。

## What Changes

- `config.json` 里能填 SMTP 服务器，支持 TLS、STARTTLS、不加密三种。
- 找回密码：`/auth/forgot` 发信，一小时有效的链接，`/auth/reset/{uid}` 设新密码。登录页放回"忘记密码"。
- 验证邮箱：注册后自动发，用户中心能重发，`/auth/verify/{user}` 核对。
- 没填发信设置时，这几个入口不出现，接口说"不可用"。

## Capabilities

### New Capabilities

- `account-mail`：账号服务器发信、找回密码、验证邮箱。

### Modified Capabilities

无。

## Impact

- 只动 `crates/account_server`。新依赖 `lettre`（只开 SMTP、拼信、rustls 加 ring），纯 Rust；ring 和直接用到的 `hmac` 工作区已有。
- `config.json` 多一项 `mail`，没有也能启动。
- 数据库不变。
