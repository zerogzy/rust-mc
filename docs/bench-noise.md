# 基准的波动

同一份热路径代码按产品配置（release：thin LTO、codegen-units 16）编出的几个 exe 之间的差别。怎么量、怎么用见 `docs/review-and-testing.md`「性能怎么判定」。基准本身改了（场景、计时方法）或者换了机器，要重测、改这里的记录。

机器：本机，20 个逻辑核，sim 基准钉 P 核（`/affinity FFF`，逻辑核 0～11）、高优先级跑。

| 基准 | 波动 | 怎么量的 | 日期、源码、出处 |
|---|---|---|---|
| bench_hooks 挖方块（none，ns/格） | 3.6% | 两个 exe 交替 7 轮取中位数：`8768739` 原样编的 1071；同一份 sim 代码多编了一段运行时不调用的采样器代码的 1034 | 2026-12-23，`8768739`，`openspec/changes/archive/2026-12-23-mod-registry/bench.md` 第 5.3 节 |
