# account-auth Specification

## Purpose

向账号服务器登录、登记和核对身份（Yggdrasil 接口的客户端这一侧），读出并核对材质属性的签名。

## Requirements

### Requirement: 找到账号服务器

系统 SHALL 从用户写的地址找到接口根地址并读它的元数据，照 authlib-injector 的服务端技术规范。

#### Scenario: 直接写接口地址

- **WHEN** 地址就是接口根
- **THEN** 得到服务器名、材质域名白名单和签名公钥

#### Scenario: 从首页找

- **WHEN** 地址是账号站首页，响应头 `X-Authlib-Injector-API-Location` 是 `/api/yggdrasil/`
- **THEN** 接口根是首页地址加这个相对路径，元数据从那里读

#### Scenario: 不是账号服务器

- **WHEN** 地址回的不是 JSON，或者没有人在听
- **THEN** 前一种报不是账号服务器，后一种报连不上

### Requirement: 登录和令牌

系统 SHALL 能用邮箱和密码换令牌，刷新、验证、吊销令牌，选角色，登出全部。账号服务器给的错误 SHALL 原样带回说明文字，和连不上区分开。密码和令牌 MUST NOT 出现在错误和调试输出里。

#### Scenario: 一个角色

- **WHEN** 账号只有一个角色，用对的密码登录
- **THEN** 得到令牌，选中的就是这个角色；验证令牌通过

#### Scenario: 几个角色

- **WHEN** 账号有两个角色，登录后没有选中的，用刷新选第二个
- **THEN** 新令牌选中第二个角色，旧令牌不能用了

#### Scenario: 密码不对

- **WHEN** 用错的密码登录
- **THEN** 错误是 `ForbiddenOperationException`，带账号服务器的说明文字

#### Scenario: 吊销

- **WHEN** 吊销一个令牌；另一个账号用密码登出全部
- **THEN** 这些令牌验证都不通过

#### Scenario: 不泄密

- **WHEN** 用一个特别的密码登录失败、用一个特别的令牌刷新失败，把错误和各个公开类型按调试格式打印出来
- **THEN** 里面没有这个密码和这个令牌

#### Scenario: 坏的响应

- **WHEN** 账号服务器回 500、回一半就断、回不是 JSON 的内容、回超过 1 MB 的内容
- **THEN** 都报账号服务器不可用，不 panic，不会一直等

### Requirement: 登记和查询会话

系统 SHALL 照规范 `join` 和 `hasJoined`。

#### Scenario: 登记后查得到

- **WHEN** 用有效的令牌登记一个字符串，再用角色名和同一个字符串查询
- **THEN** 得到带签名属性的档案；换一个字符串或名字查不到

#### Scenario: 令牌无效

- **WHEN** 用吊销了的令牌登记
- **THEN** 被拒绝，不是"连不上"

#### Scenario: 按名字查

- **WHEN** 一次查三个名字，其中一个不存在
- **THEN** 得到另外两个的 UUID 和名字

### Requirement: 材质属性

系统 SHALL 读出档案里 `textures` 属性的皮肤、披风网址和手臂粗细，用账号服务器的公钥验签名（SHA1withRSA），只收白名单里的域名。

#### Scenario: 签名对

- **WHEN** 属性由账号服务器的私钥签过，有皮肤（细手臂）和披风
- **THEN** 状态是已签名，读出两个网址和细手臂

#### Scenario: 签名不对

- **WHEN** 签名被改过，或者值被改过，或者没有签名
- **THEN** 前两种状态是无效，后一种是没签名

#### Scenario: 域名白名单

- **WHEN** 白名单是 `example.com`、`.skin.test`，网址的域名分别是 `example.com`、`a.example.com`、`a.skin.test`、`skin.test`
- **THEN** 第一个和第三个收，另外两个不收

#### Scenario: 坏数据

- **WHEN** 值不是 Base64、不是 JSON，或者网址不是 `http`、`https`
- **THEN** 没有材质，不 panic
