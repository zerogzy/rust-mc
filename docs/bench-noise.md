# 基准的波动

同一份热路径代码按产品配置（release：codegen-units 16；2026-12-29 `mod-dll` 以前还有跨 crate 的 thin LTO，下面的数字是那时量的）编出的几个 exe 之间的差别。怎么量、怎么用见 `docs/review-and-testing.md`「性能怎么判定」。基准本身改了（场景、计时方法）或者换了机器，要重测、改这里的记录。

机器：本机，20 个逻辑核，sim 基准钉 P 核（`/affinity FFF`，逻辑核 0～11）、高优先级跑。

| 基准 | 波动 | 怎么量的 | 日期、源码、出处 |
|---|---|---|---|
| bench_hooks 挖方块（none，ns/格） | 3.6% | 两个 exe 交替 7 轮取中位数：`8768739` 原样编的 1071；同一份 sim 代码多编了一段运行时不调用的采样器代码的 1034 | 2026-12-23，`8768739`，`openspec/changes/archive/2026-12-23-mod-registry/bench.md` 第 5.3 节 |
| bench_hooks 爆炸（ns/次） | 1.6% | 两个 exe 交替 7 轮取中位数，none、empty 取大的：`868bf54` 原样编的 none 45356、empty 45277；多编了一个运行时不调用的函数（sim 里一个 `#[inline(never)]` 函数，`main` 开头看一个不存在的环境变量才调）的 none 46054、empty 45993 | 2026-12-24，`868bf54`，`openspec/changes/archive/2026-12-24-vanilla-parity/bench.md` 第 2 节 |
| bench_hooks 自然生成（ns/刻） | 2.9% | 同上：原样 none 10341、empty 10351；多编一个函数的 none 10575、empty 10648 | 同上 |
| bench_hooks 随机刻（ns/刻） | 1.0% | 同上：原样 none 112548、empty 113098；多编一个函数的 none 113549、empty 114257 | 同上 |
| 客户端启动（ms，`--bench` 的 `startup_ms`） | 5.8% | 客户端 `--offscreen --bench 10 --preset 上次`，两个 exe 交替 7 轮（同一批里还有分支的 exe，三个轮流排先后）取中位数：`868bf54` 原样编的 1985；多编一个运行时不调用的函数的 1876 | 2026-12-24，`868bf54`，`openspec/changes/archive/2026-12-24-vanilla-parity/bench.md` 第 5 节 |
| 客户端进世界（ms，`enter_ms`） | 4.2% | 同上：原样 44.3；多编一个函数的 46.1 | 同上 |
| 客户端平均帧时间（ms） | 0.03% | 同上：原样 1.6545；多编一个函数的 1.6539 | 同上 |
| 客户端 1% 低帧（p99 帧时间，ms） | 4.4% | 同上：原样 4.274；多编一个函数的 4.463 | 同上 |
