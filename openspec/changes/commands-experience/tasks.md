## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate commands-experience --strict` 通过，提交。

## 2. 经验和命令（sim、game）

- [ ] 2.1 `experience.rs`；重生、存档。
- [ ] 2.2 `experience`、`xp` 命令，从 `UNDONE` 里删掉；NBT；进度奖励；准则。
- [ ] 2.3 场景测试（子代理）。验证：`cargo test -p sim --lib`、`cargo test -p sim -p game --test scenario -- player_experience::`。

## 3. 经验条（client）

- [ ] 3.1 HUD 画经验条和等级。
- [ ] 3.2 场景测试（子代理）：「经验条」、存和读。验证：`cargo test -p client -- player_experience`。

## 4. 收尾

- [ ] 4.1 `commands:show` 的数据包加上加经验，跑一次看截图。
- [ ] 4.2 自查一次，写 `review.md`、`debt.md`。验证：`cargo test -p sim -p modtest -p game`、`-p client`。
- [ ] 4.3 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。
