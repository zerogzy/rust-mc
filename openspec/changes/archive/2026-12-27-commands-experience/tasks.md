## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate commands-experience --strict` 通过，提交。

## 2. 经验和命令（sim、game）

- [x] 2.1 `experience.rs`；重生、存档。
- [x] 2.2 `experience`、`xp` 命令，从 `UNDONE` 里删掉；NBT；进度奖励；准则。
- [x] 2.3 场景测试（子代理）。验证：`cargo test -p sim --lib`、`cargo test -p sim -p game --test scenario -- player_experience::`。

## 3. 经验条（client）

- [x] 3.1 HUD 画经验条和等级。
- [x] 3.2 场景测试（子代理）：「经验条」、存和读。验证：`cargo test -p client -- player_experience`。

## 4. 收尾

- [x] 4.1 `commands:show` 的数据包加上加经验，跑一次看截图。
- [x] 4.2 自查一次，写 `review.md`、`debt.md`。验证：`cargo test -p sim -p modtest -p game`、`-p client`。
- [x] 4.3 `cargo build --workspace` 通过，归档，推分支，在留言板报名成批合回；收尾说明写清视图和命令。
- [x] 4.4 两半全量和合回由那一趟的最上层统一做（`docs/冲刺.md` 续期第 11 条）；叠到 `commands-display` 上面时把经验条和定位栏接起来。
