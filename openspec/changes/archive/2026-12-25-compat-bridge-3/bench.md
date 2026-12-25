# 基准：compat-bridge-3

收尾前记一次，不设线。2026-12-25 15:27，Intel Core i5-14600KF，release。跑之前等到没有编译和别的 worktree 的测试程序；跑的时候拿着 `e2e.lock`（跑分）。

## 进一次 JVM 要多久

`cargo test --release -p jvmbridge --no-run --test bench_bridge` 编好，直接跑 `bench_bridge-*.exe --ignored --nocapture`，钉 P 核（0xFFF）、高优先级，跑两遍。每个数是 9 轮的中位数，括号里是最快～最慢的一轮。模组是测试模组 `rmc_test_bench`。

| 项 | 第 1 遍 | 第 2 遍 |
|---|---|---|
| 带空的每刻回调的方块实体，每个每刻 | 641 ns | 643 ns |
| 27 格、每刻读写自己格子的方块实体，每个每刻 | 1061 ns | 1075 ns |
| 一次事件回调（`PlayerTickEvent.Post`，一个监听） | 1935 ns（1548～3197） | 1245 ns（1236～1273） |
| 一次吃完回调（`finishUsingItem`，里面调 `super`） | 1217 ns（913～2294） | 951 ns（910～1062） |

- 方块实体的两行：世界里放 512 个走一刻，减去一个都不放的时间，除以 512。
- 后两行第 1 遍波动大，看第 2 遍。
- 一刻 50 ms，1000 个这样的方块实体每刻大约花 0.6～1.1 ms。家具的储物方块没有每刻回调，不花这个时间。

后两行是补 compat-bridge-2 欠的数字。

## 装家具 jar 多占的内存

`client.exe --offscreen --preset 上次 --no-minimap --mods incontrol,mcwwindows,appleskin,mousetweaks,waddles,carryon,ls_spooky_foods --ui-test bridge:show`，`run/mods` 里有、没有家具 jar 交替各 3 轮，每 0.1 秒取一次进程的专用内存（private bytes），记最高值：

| 轮 | 有 | 没有 | 差 |
|---|---|---|---|
| 1 | 2179 MB | 2136 MB | 43 MB |
| 2 | 2214 MB | 2172 MB | 42 MB |
| 3 | 2178 MB | 2121 MB | 57 MB |

- 多出来的约 40～60 MB 是整个进程的（Java 堆、方块表、模型、贴图），没有拆开。
- 退出前最后一次取到的值在 864～1408 MB 之间乱跳（正在释放），不能用，没有列。
- 启动 JVM 70～84 ms；跑模组代码和算形状，有家具 1.2～1.4 s，没有 1.0～1.9 s，轮与轮的波动比差别大，看不出家具多花了多少。
