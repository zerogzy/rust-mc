# Tasks

照 `docs/冲刺.md`「续期」的放宽做：场景测试由子代理写，功能由主代理写；不派审查子代理，做完自查一次。cargo 走排队脚本。

## 1. 实现

- [ ] 1.1 `CommandSource.actor` 可以没有，`player()`，`executes_on`、`targets`（D1、D2）
- [ ] 1.2 宿主逐个换人跑，控制台认模组指令（D2、D3）
- [ ] 1.3 FTB Essentials、Carry On 的每条指令照原件分成"要玩家""对选到的人做""都不用"

## 2. 测试

- [ ] 2.1 场景测试：`mods/ftbessentials/tests/scenario/console.rs`
- [ ] 2.2 `sim`、`game`、`server`、`client`、`ftbessentials` 的测试和 `cargo build --workspace` 通过

## 3. 收尾

- [ ] 3.1 自查，变异检查 1 处，写 `review.md`
- [ ] 3.2 归档、推送、收尾说明、合并说明、留言板报头
