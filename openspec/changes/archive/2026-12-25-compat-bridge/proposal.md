# Proposal

## Why

模组接口的最终目标是 MC 26.3 加 NeoForge 的模组 jar 放进 `run/mods/` 就能用（`docs/总纲/计划.md`「原则」和「架构」第 10 节路线第 4 步）。现在 jar 里只有资源能用（兼容桥第 1 层），逻辑要逐个手工移植成 Rust。这个变更做第 2 层：内嵌 JVM，让 jar 里的 Java 代码自己跑。范围和"做完"的标准照 `docs/冲刺.md`「第二波」的 `compat-bridge` 小节。

## What Changes

- 启动时挑出要跑 Java 的 jar：`run/mods/` 里、本次的模组列表没有它的 Rust 移植版、没有 Mixin 配置的。有才启动内嵌的 JVM，没有就不启动。
- 新 crate `crates/jvmbridge`：Rust 这边找 Java 25、启动 JVM、把 Java 注册的方块、物品、创造模式分页接到现有的模组接口，把方块行为回调到 Java；`crates/jvmbridge/java/` 是自己写的同名类（`net.minecraft.*`、`net.neoforged.*`）和桥本身（`rmc.bridge.*`）。
- 继承了有行为的原版方块类（活板门、门、栅栏、楼梯、台阶等）的模组方块，走引擎里那个原版类现有的行为；子类重写了的方法由引擎先回调 Java，Java 里调 `super` 时转回引擎。
- 形状在注册时每个状态算好、存进形状表，碰撞和渲染不进 JVM。
- 命令行 `--no-java`：不跑 Java 模组（对照、跑分用）。
- 试点：Macaw 的窗户原 jar 和手工移植版逐项对照；从没移植过的活板门、小径直接能用；楼梯、屋顶、栅栏、灯、门、桥能跑几个算几个。
- 链接检查工具：读 jar 的常量池，对照桥的 Java 那一半，缺的类和成员逐条列出。
- CI 装 Java 25，编桥的 Java 那一半和自己写的测试模组，桥的场景测试在 CI 上跑。

不做（逐条记进 `debt.md`）：带 Mixin 的 jar；Java 写的渲染器和界面；物品行为、事件、方块实体、菜单、实体；联机。

## Capabilities

### New Capabilities

- `compat-bridge`：兼容桥第 2 层。哪些 jar 走桥、JVM 的启动和参数、注册、形状缓存、行为回调、原版类的行为和 `super`、出错时怎样、三个试点 jar 的结果、链接检查。

### Modified Capabilities

没有（`docs/冲刺.md` 临时例外第 6 条）。`mod-loading` 里"没移植的 jar 写警告、不读"的行为在这些 jar 走桥以后不再适用，差别写在 design.md D2。

## Impact

- 代码：新 crate `crates/jvmbridge`；`crates/sim`（`behavior.rs` 加"重写了哪些方法"、各派发点加一次判断，`hooks/mod.rs` 的 `Registrar` 加取当前模组 id）；`crates/world`（`BlockProps` 加"用引擎的原版类"、每个状态的发光）；`crates/modlist`（`start` 收额外的模组）；`crates/client`（`hooks::load`、测试视图）；`.github/workflows/ci.yml`、`tools/ci/test.ps1`。
- 依赖：`jni` 0.21（已经在 `Cargo.lock` 里）、`libloading`。
- 编译：有 Java 25 时 `build.rs` 编 Java 那一半并嵌进程序；没有时照样能编过，程序里没有桥，遇到要跑 Java 的 jar 报错跳过。
- 运行：要一份 Java 25（怎么找见 design.md D3）。没有要跑 Java 的 jar 时不需要。
- 玩家能感知的变化：`run/mods/` 里以前写警告不读的 jar，现在会加载。
- 存档：格式不动。走桥的方块和手工移植的一样按完整 id 和属性名存。
