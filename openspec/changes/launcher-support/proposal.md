# 让启动器能启动游戏（launcher-support）

## Why

用户 2026-12-27 定：拿 PCL CE 改成我们的启动器，资源下载只显示验证过兼容的。现在客户端按编译时的源码目录找存档、模组和着色器，换个地方就跑不了；哪些模组、数据包、光影包验证过，也只散在各个测试里，启动器读不到。

## What Changes

- 客户端加命令行参数 `--game-dir <目录>`：存档、设置、`mods`、`config`、资源包、光影包、账号、截图、缓存都放在这个目录里。不给时照旧用仓库的 `run\`。
- 程序自带的数据（`shaders\`、`rules\`）先在 exe 旁边找，两个目录都在就用那里的；没有时照旧用源码目录。
- 兼容桥找 Java 时，`java-home.txt`、`jre\` 跟着游戏目录走。
- 定下启动器交账号的办法：启动前往游戏目录写 `account.json`，格式就是客户端现在存的格式。
- 加兼容清单 `compat/verified.json`：每一项写类别、来源编号、验证过的确切文件和哈希、装到哪、怎么支持的、哪个测试验证的。只收有测试真的加载过的文件。
- 加两种核对清单的测试：格式和测试名在 CI 上核对，文件哈希在本机核对。
- 给 Carry On、Mouse Tweaks、BSL、Complementary 各补一个读确切文件的本机测试，它们才能进清单。

不做：启动器本身（在另一个仓库）；打包和发布渠道；专用服务器的目录（它本来就能给目录）；整合包。

## Capabilities

### New Capabilities

- `game-directory`：客户端的游戏目录、程序自带数据的位置，以及启动器往游戏目录里放账号的格式。
- `verified-content`：验证过兼容的模组、数据包、资源包、光影包的清单，和清单怎么保证是真的。

### Modified Capabilities

无。现行规格里写的 `run/…` 是默认的游戏目录，默认行为不变。

## Impact

- `client`：`paths.rs`、`main.rs`（启动最前面读参数）、`packswap.rs`、`shaderpacks.rs`、`java_mods.rs`。
- `jvmbridge`：找 Java 的函数改成收游戏目录；`server` 和 `build.rs` 跟着改，行为不变。
- 新目录 `compat/`；`tools/ci/test.ps1` 的本机清单加几行。
- 存档格式、协议版本不变。
