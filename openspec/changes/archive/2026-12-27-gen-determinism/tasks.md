照 `docs/冲刺.md`「续期」（含第 11、12 条）做；cargo 命令都经排队脚本。

## 1. 换掉

- [x] 1.1 `levelgen` 六处、`world/src/ore.rs` 两处不再用标准库；高斯随机数的对数用 `structure::ln`（D1）。验证：`cargo test -p structure -p levelgen -p world`，和原版的对照数据逐位一致。

## 2. 测试

- [x] 2.1 场景测试 `gen_determinism.rs`（D2、D3）。矿脉的那条在 `world` 的单元测试里。
- [x] 2.2 变异检查两处：`random.rs` 写回标准库的 `ln`、`structure::ln` 少算几项，各有测试失败。写进 `review.md`。

`bench_worldgen` 的对照照冲刺的规定推迟，记在 `debt.md`。

## 3. 收尾

- [x] 3.1 自查，写 `review.md`、`debt.md`。
- [ ] 3.2 归档，排进成批合回：叠上前一层，单项测试过；全量和截图在最上层跑。
- [ ] 3.3 写收尾说明，留言板写一行。
