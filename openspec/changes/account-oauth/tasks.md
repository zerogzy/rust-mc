场景测试由子代理照规格写，功能和单元测试由主代理写。审查按 `docs/冲刺.md`「临时例外」第 2 条，做完自查一次，记进 `review.md`。没有标"需用户"的任务。所有 cargo 命令前面加排队脚本。场景测试都起真的服务器、只连本机回环，不读本机文件，CI 上能跑。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks。验证：`openspec validate account-oauth --strict` 通过，提交。

## 2. 应用、授权、令牌

- [ ] 2.1 场景测试 `account_oauth_grant`：应用管理、授权页、换令牌、撤销授权。
- [ ] 2.2 两张表、`site/oauth.rs`、`http/web/oauth.rs`；登录后回到原来的页带上查询参数。单元测试：回调地址的检查和比较、PKCE、权限范围的解析、授权码过期。验证：2.1 通过，`cargo test -p account_server`。

## 3. `/api` 接口

- [ ] 3.1 场景测试 `account_oauth_api`：权限范围、应用用的接口、次数限制。
- [ ] 3.2 令牌认人的中间件、权限范围表、路由、次数限制。单元测试：路由表里每条都有权限范围。验证：3.1 通过，`cargo test -p account_server`。

## 4. 页面

- [ ] 4.1 应用管理页、授权页，五种语言。验证：浏览器里走一遍建应用、授权、撤销，看截图，控制台没有报错。

## 5. 收尾

- [ ] 5.1 自查一次，写 `review.md`、`debt.md`；和 `routes/api.php` 逐条对。
- [ ] 5.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 5.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。不跑客户端的端到端和跑分：这个变更不动客户端和模拟。
