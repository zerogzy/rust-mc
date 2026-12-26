## Context

查过 `levelgen`、`structure`、`world` 里和生成有关的代码（2026-12-27）：

- 没有按 CPU 分支的代码，没有 `mul_add`，没有放宽浮点规则的写法。
- 生成时遍历的都是列表或有序表；`HashMap` 只用来查，`feature/java.rs` 的 `JavaSet` 照 Java 的次序。
- 标准库的 `ln`、`powf`、`sin`、`cos` 剩在 `compile.rs`、`density.rs`、`interval.rs`、`random.rs`、`spawn.rs`、`hash.rs` 和 `world/src/ore.rs`。
- `noise.rs` 的 `powi` 只算 2 的整数次幂，反复平方每一步都是精确的，不换。

## Goals / Non-Goals

**Goals:** 同一份程序、同一个种子、同样的数据，在不同 CPU 上生成的方块逐位相同。

**Non-Goals:** 生成器指纹、按种子发区块（接着的变更）；真实地球模组。

## Decisions

### D1 用 `libm`

它是 FreeBSD msun 的纯 Rust 移植，只用加减乘除，结果只由输入定。`feature/`、`structure` 已经在用。原版的高斯随机数、密度函数调 `Math.log`、`Math.pow`，Java 规定的误差是 1 ulp 以内，没有规定末位；和原版导出的对照数据照旧逐位比，过了就行。

`ore.rs` 第二处是 f32 的正弦，用 `libm::sinf`。原版用的是查表的 `Mth.sin`，这个差别早就有，矿也不是照原版的种子放，这里不改。

### D2 怎么防止以后又用回去

场景测试扫 `levelgen/src`、`structure/src` 和 `world/src/ore.rs`，出现 `.ln(`、`.powf(`、`.sin(` 这类调用就失败，报出文件和行号。不用 clippy 的 `disallowed_methods`：CI 不跑 clippy。

### D3 怎么测跨机器

CI 的机器和本机 CPU 不同。同一个常数两边都要算出来。这组测试不读官方 jar，数据写在测试里，两半都跑。

## Risks / Trade-offs

- `libm` 的 `pow`、`log` 比系统的慢一些。生成一列里它们占得很少（原版主世界的路由里 `pow` 的指数多是常数，走平方、开方的特例），跑一遍 `bench_worldgen` 看数字。
