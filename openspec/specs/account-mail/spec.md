# account-mail Specification

## Purpose

账号服务器发的信：发信服务器怎么设置，忘了密码怎么用信里的链接重设，邮箱怎么验证，多久能发一封。照 blessing-skin 来。

## Requirements

### Requirement: 发信设置
账号服务器 SHALL 从 `config.json` 的 `mail` 读 SMTP 服务器、加密方式、账号和发件人，没有这一项也 SHALL 能启动。设成 `starttls` 而对方不支持时 MUST 失败，不用明文发。没配发信时登录页 MUST NOT 有"忘记密码"，找回密码和验证邮箱的接口 MUST 说不可用。

#### Scenario: 没配发信
- **WHEN** 没有 `mail` 时用正确的验证码 `POST /auth/forgot`
- **THEN** `code` 是 1，说明重设密码不可用，登录页里没有到 `/auth/forgot` 的链接

#### Scenario: 对方不支持 STARTTLS
- **WHEN** `encryption` 是 `starttls`，服务器没有说它支持
- **THEN** 发信失败，服务器没有收到账号、口令和信

### Requirement: 找回密码
`POST /auth/forgot` SHALL 核对验证码后给注册过的邮箱发一个链接，一小时内能用来设新密码。同一个来访地址、同一个收信邮箱 MUST 每 180 秒最多一封。链接用过、过期、被改过时 MUST 回 403。设了新密码以后，原来的网页会话和游戏令牌 MUST 失效。链接的网址 MUST 用站点设置里的地址，不用请求里的主机名；没设时 MUST 不发。

#### Scenario: 找回密码
- **WHEN** 用户填了自己的邮箱，打开信里的链接设了新密码
- **THEN** 能用新密码登录，旧密码不行，原来登录着的会话失效

#### Scenario: 链接只能用一次
- **WHEN** 设过新密码以后，再用同一个链接设一次
- **THEN** 回 403，密码不变

#### Scenario: 链接过期
- **WHEN** 发信一小时以后打开链接
- **THEN** 回 403

#### Scenario: 发得太勤
- **WHEN** 同一个地址 180 秒内第二次要求发信
- **THEN** `code` 是 2，没有发第二封

#### Scenario: 伪造主机名
- **WHEN** 请求的 `Host` 头写成别的网站
- **THEN** 信里的链接仍然是站点设置里的地址

### Requirement: 验证邮箱
开着 `require_verification` 时，注册后 SHALL 自动发验证信，没验证的用户 SHALL 能在用户中心重发，每 60 秒最多一封。打开信里的链接、填对账号的邮箱以后，账号 SHALL 变成已验证。发不出信时 MUST 照样注册成功。改了邮箱以后旧链接 MUST 失效。

#### Scenario: 注册后验证
- **WHEN** 开着 `require_verification` 注册，打开收到的链接，填自己的邮箱
- **THEN** 转到用户中心，之后能添加角色

#### Scenario: 邮箱填错
- **WHEN** 在验证页填了别的邮箱
- **THEN** 账号还是没验证，页面说邮箱不对

#### Scenario: 邮件服务器连不上
- **WHEN** 邮件服务器连不上时注册
- **THEN** 注册成功并且已经登录
