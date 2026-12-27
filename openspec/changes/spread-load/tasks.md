每组是一个功能，组内先写场景测试、再写实现和单元测试，点名测试通过后一起提交；审查记录写进本目录的 `review.md`；冲刺期不派审查子代理，自查一轮。

## 1. 量出原因

- [x] 1.1 `ChunkGenerator::work`：各种中间结果算过几个、留着几个、占多少字节；`bench_worldgen <jar> spread <几个人>` 数散开的人每给出一列要算多少。验证：4、8、16、32 个人的数写进 proposal.md
- [x] 1.2 `update_all` 每次要多久，看有没有随人数平方涨的。验证：数写进 proposal.md

## 2. 散开的人不反复重算

- [x] 2.1 场景测试 `crates/world/tests/scenario/spread_loading.rs`，在新加的模块里；要读官方 jar，进本机清单（`tools/ci/test.ps1`）
- [x] 2.2 `PackedChunk`：没装饰过的地形压起来、还原。验证：`levelgen` 的 `region::tests::band_behaves_like_the_whole_chunk`
- [x] 2.3 `Cache` 满了只扔八分之一、能改大小；`ChunkGenerator::crowd` 照同时在几处加载放大缩小，有上限。验证：`cargo test -p world --lib vanilla::` 和 `--test scenario -- spread_loading:: vanilla_features:: vanilla_terrain:: multi_player::`
- [x] 2.4 变异一处：换回以前的扔法和大小，`jar_work_per_column_stays_flat` 要失败
- [x] 2.5 主线程上：走一步只看走开的地方（`ChunkStore`、`Lights`），铺完的不再每刻查一遍。验证：`multi_player::`、`chunk_store::`（CI），`bench_worldgen <jar> moving 100` 改前改后的数写进 proposal.md
- [x] 2.6 自查，写 `review.md`

## 3. 收尾

- [ ] 3.1 合入最新的 main，CI 两项都过；本机那一半由合车整车跑一次（用户 2026-12-28 定）
- [x] 3.2 拿 `e2e.lock` 用 `crowd_bench` 量 16、32 个人改前改后，数写进 review.md
- [ ] 3.3 收尾说明、合并说明，归档
