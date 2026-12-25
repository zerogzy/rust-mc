# 基准：compat-bridge-4

收尾前记一次，只记不设线。2026-12-25 23:00，Intel Core i5-14600KF，release，代码 `0ffed32a`。拿着 `e2e.lock`（跑分）、占住全部编译位子跑的，开始时没有编译进程。

## 企鹅走桥和移植版并排

`cargo test --release -p jvmbridge --no-run --test bench_bridge_waddles` 编好，直接跑 `bench_bridge_waddles-*.exe --ignored --nocapture`，钉 P 核（0xFFF）、高优先级；装法由环境变量 `RMC_BENCH_WADDLES` 给，两种装法轮流各跑两遍。只装 Waddles 一个模组，超平坦的测试世界。每个数是 9 轮的中位数，两遍的数都列出来。

| 项 | 走桥（原 jar） | 移植版 |
|---|---|---|
| 一只企鹅每刻进 JVM | 1.5 次 | 0 |
| 一只企鹅每刻 | 644、659 ns | 141、151 ns |
| 20 只企鹅一刻多花 | 12.1、12.0 µs（每只约 600 ns，进 JVM 30 次） | 3.0、3.0 µs（每只约 150 ns） |
| 每帧每只算动画（取状态、问贴图、摆姿势） | 3159、3167 ns，进 JVM 1 次 | 232、232 ns |
| 启动（扫 jar、起桥、建注册表） | 337、340 ms | 57、58 ms |

- "每刻"是生物那一段走一刻的时间减去一只都不放的时间（约 490 ns）；先走 20000 刻预热。
- 每刻 1.5 次：`aiStep` 每刻一次；灭火那条 Goal 的 `canUse` 隔一刻问一次（引擎没在跑的 Goal 两刻挑一次）。别的 Goal 是原版类，直接是引擎的，不进 JVM。
- 20 只走桥的企鹅一刻多花 12 µs，一刻 50 ms，占 0.024%；比移植版多 9 µs。
- 每帧每只走桥约 3.2 µs，是移植版的 14 倍：进一次 JVM、Java 里跑 `extractRenderState` 和 `setupAnim`、把每个零件的姿势抄回来。画 100 只是 0.32 ms。
- 启动多出来的约 280 ms 里有起 JVM（约 50～70 ms）和装桥的 Java 类。

## 装 Waddles jar 多占的内存

`client.exe --offscreen --preset 上次 --no-minimap --mods incontrol,mcwwindows,appleskin,mousetweaks,carryon,ls_spooky_foods --ui-test bridge:show`，三种装法轮流各 3 轮，每 0.1 秒取一次进程的专用内存（private bytes），记最高值。`run/mods` 里别的 jar（家具等 9 个走桥的）三种装法都在。

| 轮 | 走桥（jar 在，`--mods` 不写 waddles） | 移植版（jar 在，`--mods` 加 waddles） | 都没有（jar 挪开） |
|---|---|---|---|
| 1 | 2227 MB | 2208 MB | 2204 MB |
| 2 | 2243 MB | 2211 MB | 2183 MB |
| 3 | 2219 MB | 2237 MB | 2204 MB |

- 走桥比都没有多 15～60 MB，比移植版多 -18～32 MB；轮与轮的波动（同一种装法差二三十 MB）和差别一样大，只能说多出来的在几十 MB 以内。
- 这个视图里没有企鹅，量的是装上这个模组（类、注册、模型层、贴图）多占的，不含每只企鹅的 Java 副本。
- "跑模组代码和算形状"走桥 0.97～1.24 s、另两种 1.04～1.11 s，看不出差别。
