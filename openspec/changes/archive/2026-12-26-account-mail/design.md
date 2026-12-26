# 设计

## Context

照 blessing-skin 的 `AuthController`（`handleForgot`、`reset`、`handleReset`、`verify`、`handleVerify`）、`UserController@sendVerificationEmail` 和 `Listeners\SendEmailVerification`。它的发信设置在 `.env` 里，不在后台页面上。

## Goals / Non-Goals

**Goals:** 接上任何一个普通的 SMTP 服务器就能用。
**Non-Goals:** Mailgun、SES 这类专用接口（它们都有 SMTP）；发信队列；退信处理。

## Decisions

### D1 设置

`config.json` 的 `mail`：

| 项 | 说明 |
|---|---|
| `host`、`port` | 服务器；`port` 不写时 `tls` 是 465，`starttls` 是 587，`none` 是 25 |
| `encryption` | `tls`（默认）、`starttls`、`none` |
| `username`、`password` | 都不写就不登录；只写一个拒绝启动 |
| `from_address`、`from_name` | 发件人；名字不写用站名 |

代码里是 `Config::mail: Option<Mail>`，`Mail` 的字段同名，`encryption` 是 `Encryption::{Tls, StartTls, None}`。放文件里不放站点设置：口令不该让后台页面显示出来。`Mail` 的 `Debug` 不打出口令。

`starttls` 时对方不支持就失败，不退回明文。证书按公开的根证书核对。连接、每一步最多 10 秒。

### D2 信里的链接

用站点设置 `site_url` 拼。没填时**不发信**，接口说明要管理员先填站点地址，启动时也打印一行提醒。原版没填时用请求里的主机名，别人伪造一个 `Host` 头就能让受害者收到指向他网站的重设链接。

### D3 签名

链接带 `signature`，是 HMAC-SHA256，密钥从签名私钥算出来，重启不变。

- 重设密码：`/auth/reset/{uid}?expires=…&signature=…`，签的是用户、过期时间、现在的密码哈希。一小时过期；密码改过以后链接就失效，所以只能用一次。原版一小时内能反复用。
- 验证邮箱：`/auth/verify/{uid}?signature=…`，签的是用户和邮箱，不过期，照原版；改了邮箱以后旧链接失效。

用 `hmac` 算和核对（工作区里已经有它），比较花的时间和猜对几个字无关。不对的回 403。

### D4 找回密码

- `GET /auth/forgot`：填邮箱和验证码的页面。没配发信时说不可用。登录着的转到用户中心，照原版的 `guest`。
- `POST /auth/forgot {email, captcha}`：依次查字段、验证码、有没有配发信、次数、有没有这个邮箱。同一个来访地址 180 秒一封（`code` 2），照原版；另外同一个收信邮箱也是 180 秒一封，免得换着地址给一个人狂发。没注册的邮箱 `code` 1，照原版说没有注册。没发出去不占次数，`code` 2。
- `GET`、`POST /auth/reset/{uid}`：先查签名。新密码 8～32 个字符；成功后这个用户的网页会话和游戏令牌全部作废，和自己改密码一样。

### D5 验证邮箱

- 开着 `require_verification` 时，注册成功后自动发一封；发不出去不影响注册，原因打到标准错误。
- `POST /user/email-verification`：重发，同一个用户 60 秒一封。没开、没配、已经验证过的都不发。
- `GET /auth/verify/{uid}`：填邮箱的页面，不用登录；`POST` 的邮箱和账号的一致就标成已验证，转到用户中心，不一致的说不对。
- 用户中心首页在没验证时显示一条提醒和重发按钮。

### D6 信的样子

标题、正文用五种语言的现成文字，按收信人的语言：账号存的语言优先，没有就用请求的。HTML 和纯文本各一份。站名、网址放进 HTML 前转义。带 `Auto-Submitted: auto-generated`。

### D7 出错怎么说

连不上、对方拒收时，界面只说没发出去，不带细节；细节打到标准错误，不带口令。原版把细节给用户看，会露出服务器的内部地址。

### D8 测试怎么进来

测试自己起一个假 SMTP 服务器（回环地址、系统分配端口、`Encryption::None`），记下收到的信。`Config::mail` 指过去，`site_url` 用 `Site::set_option` 设成服务器自己的地址，从信里取出链接再打开。

## Risks / Trade-offs

- 没填 `site_url` 就不发信，比原版多一步 → 启动和接口都说清楚要填什么。
- TLS 发信只能靠真的邮件服务器验，测试里只测明文和"对方不支持 STARTTLS 就失败" → TLS 由 lettre 和 rustls 做，记进 `debt.md`。
