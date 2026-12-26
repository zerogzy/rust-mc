每组是一个功能，组内先写场景测试、再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查按 `docs/冲刺.md`「临时例外」第 2 条，做完自查一次，记进 `review.md`。没有标"需用户"的任务。所有 cargo 命令前面加排队脚本。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks。验证：`openspec validate account-server --strict` 通过，提交。

## 2. 骨架和存储

- [x] 2.1 接口定义：`Config`、`start`、`AccountServer`、`Site` 的公开方法。验证：`cargo check -p account_server`。
- [x] 2.2 实现存储（`db.rs`）、站点设置（`options.rs`）、密码和令牌（`secret.rs`）、签名（`signing.rs`）、材质图片（`image.rs`）、用户和角色的规则（`site/`），带单元测试：事务失败退回、重开后一样、唯一性、PNG 处理、签名。验证：`cargo test -p account_server --lib`。

## 3. Yggdrasil 接口

- [x] 3.1 派子代理写场景测试 `crates/account_server/tests/scenario_account_server.rs`：全部需求，起真的服务器，`ureq` 当客户端；「命令行建账号」跑真的程序。不读本机文件，CI 上能跑。验证：能编译，没实现的失败。
- [x] 3.2 HTTP 服务（`http/`）：接受循环、TLS、大小和时间限制；Yggdrasil 路由；材质文件和 CustomSkinAPI。单元测试：反向代理头、TLS 用现生成的证书连一次。验证：本能力的全部场景测试通过，`cargo test -p account_server`。
- [x] 3.3 提交前自查：规格的每个场景都有测试，测试没有改弱。

## 4. 程序

- [x] 4.1 `main.rs`：`serve`、`register`。`README.md` 模块表加一行。验证：「命令行建账号」两个场景通过。

## 5. 收尾

- [ ] 5.1 自查一次，写 `review.md`、`debt.md`。
- [ ] 5.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 5.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。不跑端到端和跑分：这个变更不动客户端和模拟。
