# 留下的问题

## 和 blessing-skin 有意不同

- 令牌是随机串，不是 JWT（design D4）。
- 公开应用每次都问用户，原版授权过一次就不再问。
- 每个用户对一个应用最多 20 对令牌，原版不限。
- 权限范围拼错的 `Closet.ReadWrtie` 当成对的用，原版里它没有用处。
- 应用管理页多一张"授权过的应用"。

## 小地方不一样

- 建应用回 200，Laravel 对新建的记录回 201。
- `prompt=none` 而用户没登录时去登录页，Passport 是转回去说 `access_denied`。`prompt=login` 不处理。
- 响应里没有 `X-RateLimit-*`，只有超了以后的 `Retry-After`。
- `GET /api` 的 `copyright` 是空的。

## 部署时要注意

- 次数按地址算。放在反向代理后面而没开 `trust_proxy` 时，所有人算同一个地址，`/api` 很快就会 429。
