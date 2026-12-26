# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」。cargo 命令都经 `cargo-slot.ps1` 排队。

场景测试：`crates/account/tests/scenario_account_login.rs`（客户端登录）、`crates/account/tests/scenario_player_skin.rs`（取得皮肤）、`crates/client/src/scenario_account_screen.rs`（账号页、单人游戏的身份）、`crates/client/src/scenario_player_skin.rs`（画出皮肤）。

## 1. `account`

- [ ] 1.1 `Login`（D1）。验证：`cargo test -p account -j 6`。
- [ ] 1.2 `Skins`：下载、缓存、旧格式、默认皮肤（D2）；假账号服务器能给材质文件。验证：同上。

## 2. 画

- [ ] 2.1 皮肤大图，光影包那条路跟着更新（D3）。
- [ ] 2.2 细手臂、披风、鞘翅贴图、披风开关（D4）。验证：`cargo test -p client --bin client player_skin -j 6`。

## 3. 界面

- [ ] 3.1 账号页（D5）、单人的身份（D6）、`.gitignore` 加 `/run/account.json`。验证：`cargo test -p client --bin client account -j 6`。

## 4. 收尾

- [ ] 4.1 子代理写四个场景测试文件。
- [ ] 4.2 `account` 视图：假账号服务器，登录、选角色、第三人称看皮肤和披风、开光影包再看一次；看截图。客户端 `--bench` 前后对照记 `bench.md`。
- [ ] 4.3 `review.md`（含变异检查）、`debt.md`、`README.md`。
- [ ] 4.4 合 origin/main；推分支跑 CI；本机 `cargo test -p account -p client -p gfx -j 6` 和本机清单那一半。两半在同一个提交通过。
- [ ] 4.5 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；收尾说明，留言板一行。
