# 基准的波动

同一份热路径代码按产品配置（release：thin LTO、codegen-units 16）编出的几个 exe 之间的差别。怎么量、怎么用见 `docs/review-and-testing.md`「性能怎么判定」。基准本身改了（场景、计时方法）或者换了机器，要重测、改这里的记录。

机器：本机，20 个逻辑核，sim 基准钉 P 核（`/affinity FFF`，逻辑核 0～11）、高优先级跑。

| 基准 | 波动 | 怎么量的 | 日期、源码、出处 |
|---|---|---|---|
| bench_hooks 挖方块（none，ns/格） | 3.6% | 两个 exe 交替 7 轮取中位数：`8768739` 原样编的 1071；同一份 sim 代码多编了一段运行时不调用的采样器代码的 1034 | 2026-12-23，`8768739`，`openspec/changes/archive/2026-12-23-mod-registry/bench.md` 第 5.3 节 |
| bench_hooks 爆炸（ns/次） | 1.6% | 两个 exe 交替 7 轮取中位数，none、empty 取大的：`868bf54` 原样编的 none 45356、empty 45277；多编了一个运行时不调用的函数（sim 里一个 `#[inline(never)]` 函数，`main` 开头看一个不存在的环境变量才调）的 none 46054、empty 45993 | 2026-12-24，`868bf54`，`openspec/changes/vanilla-parity/bench.md` 第 2 节 |
| bench_hooks 自然生成（ns/刻） | 2.9% | 同上：原样 none 10341、empty 10351；多编一个函数的 none 10575、empty 10648 | 同上 |
| bench_hooks 随机刻（ns/刻） | 1.0% | 同上：原样 none 112548、empty 113098；多编一个函数的 none 113549、empty 114257 | 同上 |
