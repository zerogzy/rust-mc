# 基准：levelgen-features

收尾前记一次，不设线。2026-12-25 06:10 和 06:16，Intel Core i5-14600KF，release，单线程，钉 P 核。每种群系 8 个区块 × 5 轮取中位数，不含生成地形：

`cargo run --release -p levelgen --bin bench_features -- <官方 jar 的路径>`

两遍跑的时候都有别的会话在编译，多数群系两遍差 1%～34%，海洋差了三倍多，只看量级。

| 群系 | 每个区块（06:10） | 每个区块（06:16） | 改动的格数 |
|---|---|---|---|
| plains | 0.20 ms | 0.26 ms | 61 |
| forest | 0.64 ms | 0.48 ms | 481 |
| flower_forest | 0.43 ms | 0.41 ms | 364 |
| dark_forest | 0.94 ms | 1.02 ms | 837 |
| taiga | 0.74 ms | 0.55 ms | 482 |
| old_growth_spruce_taiga | 1.14 ms | 1.19 ms | 1001 |
| jungle | 1.54 ms | 1.43 ms | 1430 |
| bamboo_jungle | 1.05 ms | 1.09 ms | 1336 |
| swamp | 0.51 ms | 0.54 ms | 379 |
| desert | 0.07 ms | 0.08 ms | 9 |
| ocean | 0.11 ms | 0.38 ms | 87 |
| snowy_plains | 0.12 ms | 0.14 ms | 542 |

- 只做一次的：读 jar 0.40～0.44 秒，解析全部地物、排总次序 3.5 ms。
- 参照：`levelgen-noise` 的底层取法只算地表一段加上群系约 1.5 ms 一个区块。最密的丛林，装饰和生成地形差不多贵；森林约三分之一。
- 时间里含把写到的区块复制一份（`Region` 写到才复制）。没有做剖析，也没有做优化。
