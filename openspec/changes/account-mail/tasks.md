场景测试由子代理照规格写，功能和单元测试由主代理写。审查按 `docs/冲刺.md`「临时例外」第 2 条，做完自查一次，记进 `review.md`。没有标"需用户"的任务。所有 cargo 命令前面加排队脚本。场景测试都起真的服务器和假的 SMTP 服务器、只连本机回环，不读本机文件，CI 上能跑。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks。验证：`openspec validate account-mail --strict` 通过，提交。

## 2. 发信、找回密码、验证邮箱

- [x] 2.1 场景测试 `account_mail`，三个需求。
- [x] 2.2 `config.json` 的 `mail`、`site/mail.rs`、接口和页面、五种语言。单元测试：设置的读取和检查、签名、信里的转义。验证：2.1 通过，`cargo test -p account_server`；浏览器里走一遍找回密码和重发验证信，看截图，控制台没有报错。

## 3. 收尾

- [x] 3.1 自查一次，写 `review.md`、`debt.md`；`README.md` 或命令的说明里写清 `mail` 怎么填。
- [ ] 3.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 3.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。不跑客户端的端到端和跑分：这个变更不动客户端和模拟。
