# 设计

## Context

blessing-skin 用 Laravel Passport 11.8.4 和 league/oauth2-server 8.4.3，自己只写了应用管理页、授权页、权限范围和 `routes/api.php`。Passport 的行为查的是它 11.x 分支的源码，league 的查的是 8.5.4（8.4.3 之后的小版本）。

## Goals / Non-Goals

**Goals:** 给 blessing-skin 写的第三方应用，改一个站点地址就能用。
**Non-Goals:**
- 密码模式、隐式模式、客户端凭据模式：前两个 Passport 默认关或要在数据库里建专门的客户端，后一个拿到的令牌没有用户，`/api` 用不了。
- 个人访问令牌：blessing-skin 安装时没建它要的客户端，原版也用不了。
- 插件往 `scopes` 表里加的权限范围。

## Decisions

### D1 应用

`/oauth/clients`：`GET` 列出自己的，`POST` 建，`PUT /{id}` 改名和回调地址，`DELETE /{id}` 删（204）。不是自己的、没有的回 404。

- `name` 必填，最多 191 字；`redirect` 必填，逗号隔开可以有几个；`confidential` 默认真，假的是公开应用，没有密钥。
- 回调地址要有协议头、不带 `#`、没有空白和控制字符；`http`、`https` 要有主机名；`javascript`、`data`、`vbscript`、`file`、`blob` 不收。别的协议头收，桌面程序会用。
- 返回 `id, user_id, name, secret, provider, redirect, personal_access_client, password_client, revoked, created_at, updated_at`。密钥每次都给，管理页要显示，所以库里存原文，和私钥一样靠数据目录的权限保护。
- 删应用，它发的令牌一起删；删用户，他的应用和令牌一起删。

### D2 授权页

`GET /oauth/authorize`，参数 `response_type=code`、`client_id`、`redirect_uri`、`scope`（空格隔开）、`state`、`code_challenge`、`code_challenge_method`、`prompt`。没登录的先去登录，回来时参数还在。照原版，要登录、开着邮箱验证时要验证过。

- 应用不存在、回调地址对不上：显示出错页（401），**不**转到那个地址。对回调地址是整串比较；登记的是 `http://127.0.0.1` 或 `http://[::1]` 时端口不比。没给回调地址时，应用必须只登记了一个。
- 别的错带着 `error`、`error_description`、`state` 转回去：`invalid_scope`、`invalid_request`、`unsupported_response_type`。
- 公开应用必须带 `code_challenge`。
- 没写 `scope` 的当 `User.Read`。
- 已经有同样权限范围的令牌、又是有密钥的应用时不再问，直接同意；`prompt=consent` 总是问；`prompt=none` 而要问的，回 `access_denied`。公开应用总是问：谁都能冒充它，原版不分。

同意是 `POST /oauth/authorize`，拒绝是带 `decision=deny` 的 `POST` 或者 `DELETE`。表单里把全部参数带回来，服务器从头再查一遍，不在会话里存。防跨站令牌保证是用户自己点的。成功转到回调地址加 `code`、`state`；拒绝加 `error=access_denied`。

### D3 授权码

32 字节随机数，只在内存里存 SHA-256，10 分钟过期，用一次就没（不管成没成功）。最多一万个，满了丢最旧的。重启后没换掉的作废，应用重新走一遍授权就行。里面记着应用、用户、权限范围、请求时给的回调地址、`code_challenge`。

### D4 令牌

`POST /oauth/token`，表单或 JSON，不用会话和防跨站令牌。应用的编号和密钥放请求体或 `Authorization: Basic`。

- `authorization_code`：查应用、密钥、授权码、回调地址（授权时给过的必须一样）、`code_verifier`。
- `refresh_token`：旧的两个令牌作废，发新的一对；`scope` 可以变少，不能变多。
- 回 `token_type`、`expires_in`、`access_token`、`refresh_token`，带 `Cache-Control: no-store`。
- 访问令牌和刷新令牌都是 32 字节随机数，不是 JWT：OAuth2 规定应用不能去看令牌里面。库里只存 SHA-256。都是一年过期，照 Passport 的默认值。同一个用户对同一个应用最多 20 对，再发就删最旧的。
- 错误照 league：`{"error", "error_description", "hint", "message"}`，`message` 和 `error_description` 一样。应用不对 401 `invalid_client`；授权码、回调地址不对 400 `invalid_request`；`code_verifier` 对不上 400 `invalid_grant`；刷新令牌不对 401 `invalid_request`；权限范围不对 400 `invalid_scope`；模式不支持 400 `unsupported_grant_type`。

`GET /oauth/tokens` 列出自己授权过的，`DELETE /oauth/tokens/{id}` 撤销（204）；`GET /oauth/scopes` 列出权限范围和说明。这三个用网页会话。

改密码不撤销，照原版；封禁的用户令牌还在，但每次用都会被拒。

### D5 权限范围

名字照 `AuthServiceProvider`。原版把 `Closet.ReadWrite` 写成了 `Closet.ReadWrtie`，而接口要的是正确的拼法，所以原版里衣柜的写接口谁都用不了。这里认正确的，错的拼法当成它，照原版写的应用也能用。

### D6 `/api` 接口

路由照 `routes/api.php`，处理函数直接用网页接口那一份，只换进来的方式：`Authorization: Bearer`，不要会话和防跨站令牌，响应总是 JSON。查的顺序：次数、令牌（401）、封禁（403）、管理员（403）、权限范围。权限范围不够回 200 和 `{"code": 403, "message"}`，照原版的 `json()`。

每条路由要哪个权限范围写在一张表里，表里没有的一律拒绝。读写的范围能读，`Notification.ReadWrite` 除外：原版里它只能发通知。

`GET /api` 回 `blessing_skin`（对应的 blessing-skin 版本 6.0.2，别的程序靠它认）、`spec`、`copyright`（空，"由 Blessing Skin 驱动"已定了不做）、`site_name`。

`/api/user` 不给注册地址 `ip`，照原版。`GET /api/admin/closet/{user}` 是网页接口里没有的，回这个用户衣柜里的全部材质。

`/api`（`/api/yggdrasil` 除外）和 `/oauth/token` 合起来每个地址每分钟 60 次，超了回 429 和 `Retry-After`。计数在内存里，最多记一万个地址。

### D7 页面

应用管理页放在用户中心的菜单里：应用的表（编号、名字、密钥、回调地址、操作）照原版，下面加一张授权过的应用，能撤销。原版只有接口没有这张表，用户没法从页面上撤销。

授权页用登录那种小框：应用名、要的权限、授权和取消两个按钮。它不用 JS 也能点。

## Risks / Trade-offs

- 令牌不是 JWT，自己解析令牌取用户编号的应用用不了 → 改取 `/api/user`，这是正常的用法。
- 应用密钥存的是原文，拿到数据目录的人能看到 → 同一个目录里已经有签名私钥，保护的办法一样。
