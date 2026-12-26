# account-oauth：第三方应用用 OAuth2 接账号服务器

## Why

blessing-skin 能让别的网站和程序"用皮肤站账号登录"，再拿令牌管理角色、衣柜和用户。`account-web` 只有给网页自己用的接口，要带会话和防跨站令牌，别的程序用不了。

## What Changes

- 应用管理页 `/user/oauth/manage`：建应用、改名、改回调地址、删除；同一页列出授权过的应用，能撤销。
- 授权页 `/oauth/authorize`，令牌接口 `/oauth/token`（授权码、刷新），支持 PKCE。
- 15 个权限范围，名字照 blessing-skin。
- `/api` 下的接口：自己的资料、通知、角色、衣柜，管理员的用户、角色、衣柜、举报、发通知。
- 每个地址每分钟 60 次的限制。

## Capabilities

### New Capabilities

- `account-oauth`：OAuth2 应用、授权、令牌和 `/api` 接口。

### Modified Capabilities

无。

## Impact

- 只动 `crates/account_server`，没有新依赖。
- 数据库加应用、OAuth2 令牌两张表，旧数据目录直接能用。
- 登录后回到原来的页时带上查询参数，授权页要用；别的页跟着变。
