## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate commands-entity-actions --strict` 通过，提交。

## 2. 伤害（sim）

- [x] 2.1 导出 `vanilla_damage_types.txt`（`tools/命令导出/damage_types.py`）；`damage_type.rs`：读文件和标签；`Cause::Typed`，各处照标签算。
- [x] 2.2 `damage` 命令，从 `UNDONE` 里删掉。
- [x] 2.3 场景测试（子代理）：「damage 命令」「伤害种类」。验证：`cargo test -p sim --test scenario -- commands_actions::`。

## 3. 骑着（sim、game）

- [x] 3.1 `riding.rs`：表、每刻摆位置、下来、存档；乘客点从 `EntityTypes` 抄；`execute on`、传送接上。
- [x] 3.2 `ride` 命令；`Passengers` 的召唤和读出。
- [x] 3.3 `crates/game`：玩家骑着时的身体和按潜行下来。
- [x] 3.4 场景测试（子代理）：「骑着的实体」「Passengers」。验证：同 2.3，加 `cargo test -p game --test scenario -- riding::`。

## 4. 朝向、挥手、旁观、停声音

- [x] 4.1 `rotate`、`swing`。
- [x] 4.2 `spectate`：附着的状态、每刻的位置、客户端的视角。
- [x] 4.3 `stopsound`：混音器记下名字和类别，按条件停。
- [x] 4.4 场景测试（子代理）：「rotate 命令」「swing 命令」「spectate 命令」「stopsound 命令」。验证：同 2.3、3.4，加 `cargo test -p audio`、`cargo test -p client --bin client scenario_vanilla_commands`。
- [x] 4.5 测试数据包 `rmc_demo` 加骑着的展示实体，`commands:show` 跑一次看截图；旁观拍一张。

## 5. 收尾

- [x] 5.1 自查一次，写 `review.md`、`debt.md`。验证：`cargo test -p sim -p modtest -p game -p audio`、`-p client`。
- [ ] 5.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 5.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。
