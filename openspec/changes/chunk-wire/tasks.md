照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做；cargo 命令都经排队脚本。

## 1. 列和编码

- [ ] 1.1 `Column` 带群系，`climate`、`is_biome` 从列里读（D1）。验证：`cargo test -p world`，`scenario_vanilla_biomes`。
- [ ] 1.2 `wire` 的编码、解码、名字表（D2～D4）。验证：`cargo test -p world`。

## 2. 发

- [ ] 2.1 `wire::track`：视野、成批、估算（D6）。
- [ ] 2.2 `wire::Changes`、`wire::Inbox`（D7）。
- [ ] 2.3 `protocol`：区块包改成只编码一次，加批次的三个包和名字表的包，改动挪通道（D5、D7、D8）。验证：`cargo test -p protocol`。

## 3. 测试

- [ ] 3.1 派子代理写 `scenario_chunk_wire.rs`（规格的全部场景；要官方 jar 的单独一个文件，加进 `tools/ci/test.ps1` 的清单）。
- [ ] 3.2 变异检查：编码前不放矿、换算表不看属性、限速不看确认、`Inbox` 不看 `seq`，各自有场景测试失败。写进 `review.md`。
- [ ] 3.3 用真的编码重跑 `chunk_wire` 量数（大小、编码、压缩、解码），写进 `bench.md`。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`。
- [ ] 4.2 合 `origin/main`，展示清单 16 个视图，退出码 0、看截图。
- [ ] 4.3 推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；写收尾说明，留言板写一行。
