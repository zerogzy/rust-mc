## MODIFIED Requirements

### Requirement: 哪些 jar 走兼容桥

启动时 SHALL 从 `run/mods/` 里挑出要跑 Java 的 jar：它自己的 `[[mods]]` 里没有一个是这次装了 Rust 移植版的、没有 Mixin 配置、jar 里有带 `@Mod` 的类。不带 `--mods` 时，有移植版的 jar 会装上移植版（见 `mod-loading`「模组目录决定装哪些」），所以 SHALL 只读资源、不跑它的 Java；带 `--mods` 时，没写进去的移植模组的 jar 照样走桥。带 Mixin 配置的 SHALL 写一条含文件名和 `Mixin` 的警告并跳过。没有要跑 Java 的 jar、或者给了 `--no-java` 时 SHALL 不启动 JVM。

#### Scenario: 没移植过的 jar 由桥加载

- **WHEN** 模组目录里有测试模组的 jar `rmc_test_java`，模组列表里没有它
- **THEN** 注册表里有方块 `rmc_test_java:plain`，jar 的资源读得到

#### Scenario: 有移植版的只读资源

- **WHEN** 模组列表里有 id 是 `rmc_test_java` 的 Rust 模组，模组目录里有同名的 jar
- **THEN** 挑出来的要跑 Java 的 jar 是空的，JVM 没有启动

#### Scenario: 不带参数时用移植版

- **WHEN** 模组目录里有 modId 是 `farmersdelight`、带 `@Mod` 类的 jar，不带 `--mods` 启动
- **THEN** 注册表里有 `farmersdelight:cooking_pot`，桥没有去找 Java，JVM 没有启动

#### Scenario: 带 Mixin 的跳过

- **WHEN** 模组目录里的 jar 在 `neoforge.mods.toml` 里写了 `[[mixins]]`
- **THEN** 日志里有一条同时含这个 jar 文件名和 `Mixin` 的警告，它没有注册任何内容

#### Scenario: 没有要跑的 jar 不启动 JVM

- **WHEN** 模组目录是空的，走完启动时挑 jar 的步骤
- **THEN** JVM 没有启动，进程里没有加载 `jvm.dll`

#### Scenario: 关掉 Java 模组

- **WHEN** 模组目录里有测试模组的 jar，启动时给了 `--no-java`
- **THEN** JVM 没有启动，注册表里没有 `rmc_test_java:plain`，日志里有一条含这个 jar 文件名的警告
