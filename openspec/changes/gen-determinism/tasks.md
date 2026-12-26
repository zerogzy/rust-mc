照 `docs/冲刺.md`「续期」（含第 11、12 条）做；cargo 命令都经排队脚本。

## 1. 换掉

- [ ] 1.1 `levelgen` 六处、`world/src/ore.rs` 两处换成 `libm`（D1）。验证：`cargo test -p levelgen`、`cargo test -p world`，和原版的对照数据逐位一致。

## 2. 测试

- [ ] 2.1 场景测试 `gen_determinism.rs`（D2、D3）。矿脉的那条在 `world` 的单元测试里。
- [ ] 2.2 变异检查两处：`random.rs` 的 `log` 换回标准库、扫描漏掉一个函数名，各有测试失败。写进 `review.md`。
- [ ] 2.3 `bench_worldgen` 改前改后各跑一轮，写进 `bench.md`。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`。
- [ ] 3.2 归档，排进下一趟成批合回：叠上前一层，单项测试过；全量和截图在最上层跑。
- [ ] 3.3 写收尾说明，留言板写一行。
