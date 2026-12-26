# account-oauth Specification

## Purpose

让别的网站和程序"用账号服务器的账号登录"：应用怎么登记，用户怎么授权和撤销，授权码怎么换令牌，令牌能在 `/api` 下做什么。照 blessing-skin 的 OAuth2 来。

## Requirements

### Requirement: 应用管理
登录的用户 SHALL 能在 `/oauth/clients` 建、列、改、删自己的 OAuth2 应用，字段照 Laravel Passport。回调地址 MUST 有协议头、不带 `#`，`javascript`、`data` 这类协议头 MUST 拒绝。别人的应用 MUST 回 404。删应用时它的令牌 MUST 一起作废。

#### Scenario: 建应用
- **WHEN** 登录后 `POST /oauth/clients`，带 `name` 和 `redirect`
- **THEN** 回 `id` 和非空的 `secret`，`GET /oauth/clients` 里有它

#### Scenario: 不收的回调地址
- **WHEN** 建应用时 `redirect` 是 `javascript:alert(1)`
- **THEN** 回 422，`errors` 里有 `redirect`，没有建

#### Scenario: 别人的应用
- **WHEN** 另一个用户 `PUT` 或 `DELETE` 这个应用
- **THEN** 回 404，应用不变

### Requirement: 授权页
`GET /oauth/authorize` SHALL 显示应用名和要的权限，用户同意后转到回调地址并带 `code` 和原样的 `state`，拒绝时带 `error=access_denied`。应用不存在或回调地址和登记的不同时 MUST 回 401，不转到那个地址。登记的是本机回环地址时端口可以不同。公开应用 MUST 带 `code_challenge`。没登录的 SHALL 先登录，登录后回到带着全部参数的授权页。

#### Scenario: 同意
- **WHEN** 用户打开授权页并同意，`state` 是 `a&b=c`
- **THEN** 转到登记的回调地址，`state` 解码后还是 `a&b=c`，`code` 能换到令牌

#### Scenario: 回调地址不对
- **WHEN** `redirect_uri` 是没有登记的地址
- **THEN** 回 401，响应里没有 `Location`

#### Scenario: 没登录
- **WHEN** 没登录就打开授权页，再登录
- **THEN** 登录响应的 `data.redirectTo` 是带着原来全部参数的授权页

#### Scenario: 授权过的不再问
- **WHEN** 用户已经给有密钥的应用授权过，再用同样的权限范围打开授权页
- **THEN** 直接转到回调地址；带 `prompt=consent` 时仍然显示授权页

### Requirement: 换令牌
`POST /oauth/token` SHALL 支持 `authorization_code` 和 `refresh_token`，应用的密钥放请求体或 `Authorization: Basic`。授权码 10 分钟过期，用过一次 MUST 作废。授权时带了 `code_challenge` 的 MUST 核对 `code_verifier`。刷新后旧的一对令牌 MUST 作废，权限范围不能变多。错误的格式照 league/oauth2-server。

#### Scenario: 授权码只能用一次
- **WHEN** 用同一个授权码换两次令牌
- **THEN** 第一次成功，第二次回 400 和 `invalid_request`

#### Scenario: 密钥不对
- **WHEN** 用错的 `client_secret` 换令牌
- **THEN** 回 401 和 `invalid_client`

#### Scenario: PKCE 对不上
- **WHEN** 授权时用 `S256` 的 `code_challenge`，换令牌时给了别的 `code_verifier`
- **THEN** 回 400 和 `invalid_grant`

#### Scenario: 刷新
- **WHEN** 用刷新令牌换新的
- **THEN** 新的访问令牌能用，旧的访问令牌回 401，旧的刷新令牌再用也不行

#### Scenario: 刷新时想多要权限
- **WHEN** 令牌只有 `User.Read`，刷新时 `scope` 写 `Player.ReadWrite`
- **THEN** 回 400 和 `invalid_scope`

### Requirement: 撤销授权
`GET /oauth/tokens` SHALL 列出用户授权过的应用，`DELETE /oauth/tokens/{id}` 撤销以后，访问令牌和刷新令牌都 MUST 不能再用。应用管理页 SHALL 显示这份列表。

#### Scenario: 撤销
- **WHEN** 用户撤销一个授权
- **THEN** 那个访问令牌取 `/api/user` 回 401，刷新也失败

### Requirement: 权限范围
权限范围的名字 SHALL 照 blessing-skin，没写时是 `User.Read`。每个 `/api` 接口 MUST 查令牌有没有对应的权限范围，没有的回 `code` 403。管理员接口还 MUST 查用户现在是不是管理员。原版拼错的 `Closet.ReadWrtie` SHALL 当成 `Closet.ReadWrite`。

#### Scenario: 权限不够
- **WHEN** 只有 `Player.Read` 的令牌 `POST /api/players`
- **THEN** 回的 `code` 是 403，没有建角色

#### Scenario: 不是管理员
- **WHEN** 普通用户的令牌带着 `UsersManagement.ReadWrite` 取 `/api/admin/users`
- **THEN** 回 403

### Requirement: 应用用的接口
`/api` 下 SHALL 有 blessing-skin `routes/api.php` 的全部接口，用 `Authorization: Bearer` 认人，不要会话和防跨站令牌，请求和响应同网页接口。没有令牌、令牌过期的 MUST 回 401，被封禁的回 403。同一个地址每分钟超过 60 次 MUST 回 429。`/api/yggdrasil` 不受影响。

#### Scenario: 取自己的资料
- **WHEN** 用有 `User.Read` 的令牌取 `/api/user`
- **THEN** 回 `uid`、`email`、`nickname`、`score`，没有 `password` 和 `ip`

#### Scenario: 管理角色
- **WHEN** 用有 `Player.ReadWrite` 的令牌建角色、改名、删除
- **THEN** 每一步 `code` 都是 0，`GET /api/players` 看得到变化

#### Scenario: 封禁以后
- **WHEN** 用户授权以后被封禁
- **THEN** 他的令牌取 `/api/user` 回 403

#### Scenario: 请求太多
- **WHEN** 同一个地址一分钟内请求 `/api` 61 次
- **THEN** 第 61 次回 429，同时 `/api/yggdrasil/` 照常回 200
