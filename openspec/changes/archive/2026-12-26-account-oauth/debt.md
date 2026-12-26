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

## 没查到原因的测试失败

- 2026-12-26 17:49，单元测试 `server::tests::early_answer_is_not_lost`（`account-web` 带来的）失败过一次：测试自己连 `127.0.0.1` 等了 21 秒没人应（10060），还没走到断言。当时别的 worktree 在编译。之后单独跑 30 次、和场景测试同时跑 5 轮都没有再现。试过"端口碰上 TIME_WAIT"的猜想，不成立。测试没有改，也没有加重试；再出现时从连接这一步查起。

## 部署时要注意

- 次数按地址算。放在反向代理后面而没开 `trust_proxy` 时，所有人算同一个地址，`/api` 很快就会 429。
