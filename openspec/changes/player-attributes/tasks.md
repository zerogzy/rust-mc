## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate player-attributes --strict` 通过，提交。

## 2. 属性和命令（sim）

- [x] 2.1 `attribute.rs`：40 种属性的表、哪种实体有哪些；`Attrs`；生物的基础值能改。
- [x] 2.2 `attribute` 命令，从 `UNDONE` 里删掉。
- [x] 2.3 `attributes` 的 NBT、存档、重生。
- [x] 2.4 场景测试（子代理）：「attribute 命令」「attributes 的 NBT」。验证：`cargo test -p sim --lib`、`cargo test -p sim --test scenario -- commands_attribute::`。

## 3. 起作用（sim、game、client）

- [x] 3.1 玩家：生命上限、移动、潜行、跳、台阶、重力、摔落、护甲、击退、憋气、着火。
- [x] 3.2 触及距离、挖掘、攻击；第三人称镜头距离。
- [x] 3.3 场景测试（子代理）：「玩家的属性」。验证：同 2.4，加 `cargo test -p game --test scenario -- player_attributes::`。

## 4. 收尾

- [x] 4.1 `commands:show` 的数据包加上改生命上限，跑一次看截图。
- [x] 4.2 自查一次，写 `review.md`、`debt.md`。验证：`cargo test -p sim -p modtest -p game`、`-p client`。
- [ ] 4.3 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。
