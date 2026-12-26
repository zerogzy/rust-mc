照 `docs/冲刺.md`「续期」和第八次分工做；cargo 命令都经排队脚本。

## 1. 动作抽出来

- [x] 1.1 `sim`：趴下进度、身体转向从 `Player::tick` 抽成函数，新 `player/shown.rs`（D2、D3）。验证：`cargo test -p sim`。

## 2. 服务端

- [x] 2.1 `game`：数每人挥了几次手，`Game::people`。验证：`cargo test -p game`。
- [x] 2.2 `sync/player.rs`（D1、D2），协议版本加一。验证：`cargo test -p server --test scenario player_sync`。

## 3. 客户端

- [x] 3.1 `replica/player.rs`（D3）。验证：`client` 的 `scenario_player_sync`，规格里每个场景一条。
- [x] 3.2 `people.rs` 画人、画名字（D4），测试视图 `people`。验证：debug 客户端看视图。

## 4. 收尾

- [ ] 4.1 变异检查一处（D5），写 `debt.md`。（`debt.md` 写了；变异检查没跑成，报头后补）
- [x] 4.2 改到的 crate 全部跑一遍单项测试，`cargo build --workspace`。
- [x] 4.3 归档，推分支，写合并说明、收尾说明，报头；全量由合车的人跑。
