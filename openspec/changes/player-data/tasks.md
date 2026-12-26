照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做；cargo 命令都经排队脚本。叠在 `multi-player` 上。

## 1. 玩家文件

- [ ] 1.1 `PlayerFile`、读写、坏文件（D1、D5）；`world.json` 少掉那几项、旧的拼回来（D2）；末影箱跟人（D6）。改写死了旧位置的测试。验证：`cargo test -p client save`、`cargo test -p client scenario`。
- [ ] 1.2 房主按 `singleplayer_uuid`（D3）；存档写在场的每个人；`join`、`leave`（D4）。验证：`cargo test -p client`。

## 2. 动物认主人

- [ ] 2.1 `Mob::owner`、`Mobs::people`、`owned_by`，各处的规则（D7）。验证：`cargo test -p sim -p game`。
- [ ] 2.2 存档、命令里的主人，拴绳（D7、D8）。验证：`cargo test -p sim -p client`。

## 3. 测试

- [ ] 3.1 派子代理照规格写场景测试。
- [ ] 3.2 变异检查，写进 `review.md`。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`。
- [ ] 4.2 合 `origin/main`，展示清单 16 个视图。
- [ ] 4.3 推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；写收尾说明，留言板写一行。
