照 `docs/冲刺.md`「续期」和第八次分工做；cargo 命令都经排队脚本。

## 1. 范围

- [x] 1.1 `sync/interest.rs`（D1）和各类的范围、间隔表；`properties.rs` 加 `entity-broadcast-range-percentage`。验证：`cargo test -p server --lib`。
- [x] 1.2 生物、掉落物、飞着的、玩家、展示框那类接上；专用服务器限，单人不限。验证：`client` 的 `scenario_interest_management`，规格第一条需求每个场景一条。

## 2. 间隔

- [x] 2.1 `Track` 攒路径、按间隔发（D2）。验证：同一个文件里数包。
- [x] 2.2 客户端按刻放出路径。验证：`client` 的场景测试；`entity_sync`、`player_sync` 照过。
- [x] 2.3 `lag-compensation` 的时刻减掉画面晚的两刻（D3）。验证：`scenario_lag_compensation` 的 `隔几刻才发一次位置`。

## 3. 收尾

- [x] 3.1 变异检查一处（D4），写 `debt.md`。
- [x] 3.2 改到的 crate 跑全部单项测试，`cargo build --workspace`，推分支等 CI。
- [x] 3.3 归档，写合并说明、收尾说明，报头。
