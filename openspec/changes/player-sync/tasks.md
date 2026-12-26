照 `docs/冲刺.md`「续期」（含第 11、12 条）做；cargo 命令都经排队脚本。

## 1. 动作抽出来

- [ ] 1.1 `sim`：`Player::tick`、`ride` 里算披风、趴下进度、身体转向、步幅、翅膀的几行抽成一个函数（D3）。验证：`cargo test -p sim`，玩家的逐刻对照不变。
- [ ] 1.2 `sim`：`Player::follow` 和 `player/shown.rs`（状态的编号、和默认值比）。验证：走 `tick` 的和走 `follow` 的画面字段逐刻相同。

## 2. 服务端

- [ ] 2.1 `sync/player.rs`：谁看得见谁（D1）、出现、消失、移动、状态、装备、骑乘、挥手（D2）；协议版本加一。验证：`cargo test -p server --test scenario player_sync`。

## 3. 客户端

- [ ] 3.1 `replica/player.rs`：收包、收齐了再走（D3、D4）。验证：`client` 场景测试 `scenario_player_sync`，规格里每个场景一条。
- [ ] 3.2 `people.rs`：画人、画名字（D5）；测试视图 `people`。验证：debug 客户端看视图；名字的距离规则有测试。

## 4. 收尾

- [ ] 4.1 变异检查两处（D6），写 `review.md`、`debt.md`。
- [ ] 4.2 改到的 crate 全部跑一遍单项测试，`cargo build --workspace`；推分支，等 CI。
- [ ] 4.3 归档，写合并说明、收尾说明，报头；全量和 release 截图在这一趟的最上层跑。
