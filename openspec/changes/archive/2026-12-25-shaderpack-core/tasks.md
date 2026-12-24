# Tasks

每组是一个功能：场景测试由子代理照规格写，主代理先写接口，再写实现和单元测试；单项测试通过后和实现一起提交。照 `docs/冲刺.md`「2026-12-25 当天的做法」：不派审查子代理，自查一次记在 `review.md`；不接进游戏，没有端到端和截图；性能只记数字。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。只编 `shaderpack`，带 `-j 4`；`e2e.lock` 第一行是 `跑分` 时不编译。

砍线，从先砍的排起：额外的包（6.3）；`particle.properties`；语言文件；磁盘缓存。两个试点包的读取和翻译不砍。

场景放在哪个测试文件见 design.md D10；`真实的包读得进`、`真实的包翻译得过` 在 `jar_shaderpack_pilots`，`标准 uniform 名字表` 里试点包那一半也在，其余按能力分在两个 `scenario_` 文件里。

## 1. 骨架

- [x] 1.1 crate 骨架：全部公开类型和函数签名（D2）。验证：`cargo check -p shaderpack --all-targets` 通过。
- [x] 1.2 派两个子代理各写一个 `scenario_` 文件（IR 解释器放在 `tests/common`）。验证：能编译。

## 2. 读包

- [x] 2.1 `source`、`props`、`include`、程序清单、语言文件。验证：`读光影包的文件`、`程序清单`、`展开 include`、`语言文件` 的场景通过。
- [x] 2.2 `pp`、`env`。验证：`预处理` 的场景通过。
- [x] 2.3 选项、预设、布局、选项文件。验证：`选项` 的场景通过。
- [x] 2.4 `shaders.properties`、源码约定、编号表。验证：对应的场景通过。
- [x] 2.5 自定义 uniform。验证：`自定义 uniform` 的场景通过。
- [x] 2.6 试点包读取的测试。验证：`jar_shaderpack_pilots` 里读取那半通过；提交。

## 3. 翻译

- [x] 3.1 词法、解析、类型。验证：单元测试通过；两个试点包的源码全部解析得过。
- [x] 3.2 内置量改写、uniform、接口、深度（D4、D5）。验证：对应的场景通过。
- [x] 3.3 naga 的缺口（D6）。验证：`老写法和编译器的缺口`、`翻译不了的说清楚` 的场景通过。
- [x] 3.4 标准 uniform 表。验证：它的场景通过。
- [x] 3.5 试点包逐个程序翻译。验证：`jar_shaderpack_pilots` 全过；提交。

## 4. 缓存

- [x] 4.1 `cache` 和并行翻译。验证：`确定的结果和磁盘缓存` 的场景通过；提交。

## 5. 工具链对比（仓库外）

- [x] 5.1 同一份中间产物用本机官方文件里的 shaderc 编，带几何着色器的程序也试；记过的数量、耗时、代价。验证：数字写进 `bench.md`。
- [x] 5.2 全部 SPIR-V 过一遍官方 SPIRV-Tools 的校验（shaderc.dll 里导出的）。验证：结果写进 `review.md`。

## 6. 收尾

- [x] 6.1 `tools/ci/test.ps1` 清单加 `jar_shaderpack_pilots`；`README.md`、`docs/总纲/计划.md`「进度」各加一行。验证：把包的路径指到不存在的地方时测试失败。
- [x] 6.2 `bench.md`：读包、翻译、有缓存时各多久。验证：两个包的数字都有。
- [x] 6.3 查试点包有没有更新的版本，下 Complementary、BSL 当额外数据。验证：结果写进 `bench.md`、`debt.md`。
- [x] 6.4 自查：场景对照表、通读 `git diff origin/main...HEAD`、抽查照搬的数值。写 `review.md`、`debt.md`。验证：每条有结论。
- [x] 6.5 合 origin/main，推分支跑 CI，本机跑 `cargo test -p shaderpack`。验证：两半在同一个提交上通过。
- [x] 6.6 拿 `merge.lock`，归档、合回 main、删分支。验证：main 上有合并提交。
