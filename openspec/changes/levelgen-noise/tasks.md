# 任务

不派审查子代理，任务做完主代理自查一次（`docs/冲刺.md`）。做不完时从后往前砍：第 6 组的提速、第 5 组的"只算一段"；砍掉的记 `debt.md`。第 1～4 组不砍。

单项测试：`cargo test -j 4 -p levelgen --lib --test scenario_<能力>`；每组提交前 `cargo test -j 4 -p levelgen`。只编这个 crate。

## 1. 骨架、对照数据和基准

- [ ] 1.1 `tools/地形导出`：用官方代码导出随机数、噪声、路由各项、参数表、群系、温度、两种取法的区块。验证：同一输入导出两次，文件相同。
- [ ] 1.2 `crates/levelgen` 骨架和接口（`todo!()`）。验证：`cargo check -p levelgen` 通过。
- [ ] 1.3 场景测试由子代理照规格和接口写：`tests/scenario_levelgen_noise.rs`、`scenario_levelgen_biomes.rs`、`scenario_levelgen_surface.rs`；找不到官方 jar 必须失败；读 jar 的加进 `tools/ci/test.ps1` 本机清单。验证：能编译，未实现时失败。
- [ ] 1.4 基准程序 `src/bin/bench_levelgen.rs`，和现有地形 `Terrain::column` 的耗时。验证：`bench.md` 有现有地形的数字。

## 2. 随机数和噪声

- [ ] 2.1 随机源、派生、各种噪声。验证：对应场景通过；`bench.md` 记单次采样的耗时。

## 3. 数据和密度函数

- [ ] 3.1 读 jar，解析密度函数、噪声设置。验证：读数据的场景通过。
- [ ] 3.2 编译、缓存、切片、插值、样条，单点和体积两条路。验证：路由各项的场景通过。
- [ ] 3.3 完整和底层两种取法填方块。验证：两种取法的场景通过；`bench.md` 记一个区块的耗时。

## 4. 群系和地表

- [ ] 4.1 参数表、R 树、放大、温度。验证：`scenario_levelgen_biomes` 通过。
- [ ] 4.2 地表规则。验证：`scenario_levelgen_surface` 通过；`bench.md` 记耗时。

## 5. 只算地表上下一段

- [ ] 5.1 定上下界、只算一段。验证：对应场景通过；`bench.md` 记耗时，和现有地形一列摆在一起。

## 6. 提速（不改结果）

- [ ] 6.1 按剖析结果去掉明显的浪费（分配、重复查表）。验证：全部场景仍通过；`bench.md` 记改前改后。

## 7. 收尾

- [ ] 7.1 自查，写 `review.md`、`debt.md`。
- [ ] 7.2 合 `origin/main`，推分支跑 CI，本机跑新加的读官方 jar 的测试，两半在同一提交上通过。
- [ ] 7.3 拿 `merge.lock`，归档，合回 main（2026-12-25 22:00 到 12-26 06:36 之间不合），删分支和 worktree，写收尾说明。
