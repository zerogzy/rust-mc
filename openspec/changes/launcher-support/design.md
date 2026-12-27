# Design

## Context

启动器是另一个仓库（PCL CE 改的，在本机）。它要能把 `client.exe` 和游戏目录放在任意位置，把登录好的账号交进来，并且知道哪些模组、数据包、资源包、光影包验证过。

现在的情况：

- `crates/client/src/paths.rs` 的 `ROOT`、`RUN` 按 `CARGO_MANIFEST_DIR` 算。绕过 `RUN`、自己拼 `run` 的有 `paths::mods()`、`paths::config()`、`packswap::dir()`、`shaderpacks.rs` 的 `dir()`、`cache()` 和 `shaderc()`。
- 兼容桥的 `java_home::places(root)` 自己拼 `run/`。用它的有客户端（仓库根目录）、专用服务器（服务器目录）、`jvmbridge/build.rs`（仓库根目录）和几个测试。
- 官方 jar 已经能用 `--jar` 传；声音、语言从 jar 往上三层的 `assets\` 找（`AssetIndex::find`）。
- 账号存在 `account.json`，`Login::load` 启动时读，令牌过期会刷新并写回。

## Goals / Non-Goals

**Goals:** 启动器不改客户端就能换游戏目录、交账号；一份机器能读、测试守着的兼容清单，别的线验证完一个文件就能自己加一项。

**Non-Goals:** 启动器本身、打包脚本、发布渠道、整合包、专用服务器的目录、微软账号。

## Decisions

### D1 目录算一次，放在一个值里

`paths.rs` 里加 `Dirs { game, data }`：

- `Dirs::new(args, cwd, exe_dir, root) -> Result<Dirs, String>` 是纯函数，不碰全局状态、不建目录。参数、当前目录、exe 所在目录、仓库根目录都由调用方给，测试不用起进程。
- 每个位置是 `Dirs` 的方法（`saves()`、`mods()`……）；现有的自由函数 `paths::saves()` 等不改名，改成问全局的那一份，调用的地方不用动。
- 全局的一份在 `client()` 最前面、`hooks::load` 之前用 `paths::init` 装上，并建出游戏目录。没装过就用默认的（测试、工具照旧）。

`--game-dir` 和 `--mods` 一样要在装模组之前读，所以 `parse_args` 只跳过它的值。值的检查照 `modconfig::dir`：没有、是空的、以 `--` 开头都报错，错误里带 `--game-dir`。

不用环境变量：启动器起进程时命令行够用，而且从任务管理器里看得见。

### D2 程序自带的数据

exe 旁边 `shaders\`、`rules\` 都在才用那里的，否则都用源码目录。两个一起判断，免得打包漏了一个时一半新一半旧，画面和规则对不上。

开发时 `target\debug`、`target\release` 里没有这两个目录，行为不变。

原版天空贴图照旧写进 `shaders\vanilla\`：`//! load` 按着色器目录找文件，换地方要改 `gfx` 的查找规则。打包后程序目录要能写；启动器把程序放在用户自己的目录里，满足这一条。写不进去时天空贴图是黑的，这次加一条日志，写明目录。

### D3 兼容桥收游戏目录

`java_home::places` 的参数从"仓库根目录"改成"放 `java-home.txt` 和 `jre` 的目录"，不再自己拼 `run`。`Options::root` 跟着改名 `java_dir`。调用方：

- 客户端给游戏目录；
- 专用服务器给 `<目录>/run`，和现在找的地方一样；
- `build.rs` 给 `<仓库>/run`；
- 测试给 `<根>/run`。

说明文字从 `run/java-home.txt`、`run/jre` 改成 `java-home.txt`、`jre`，后面本来就跟着完整路径。`build.rs` 按这个文字去掉 `jre`，同一个提交里改。

### D4 账号：用现有的文件，不加新的接口

启动器启动前写 `<游戏目录>/account.json`，字段就是 `Login::save` 写的那些。不走命令行：命令行别的程序看得见，令牌会漏。

客户端刷新后会写回新令牌，所以启动器下次启动前要先把文件读回来，不能拿自己存的旧令牌盖掉。这条写进规格，给启动器那边照着做。

`Login::load` 只改一处：`profile.id` 不带连字符也认，账号服务器和启动器都是这么写的。`save` 不改。加测试守住字段名，免得以后改了格式启动器跟着坏。

### D5 清单放在 `compat/verified.json`

一项的样子：

```json
{
  "kind": "mod",
  "name": "AppleSkin",
  "modrinth": { "project": "EsAfCjCV", "version": "6vok7cLb", "number": "3.0.10+mc26.3" },
  "file": { "name": "appleskin-neoforge-mc26.3-3.0.10.jar", "size": 80755, "sha1": "…", "sha512": "…" },
  "install": { "dir": "mods", "name": "appleskin-neoforge-mc26.3-3.0.10.jar" },
  "support": "native",
  "mod": "appleskin",
  "test": { "file": "crates/client/src/scenario_appleskin.rs", "name": "icons_from_jar" }
}
```

- 认文件靠哈希和 `version` 编号。`number` 只用来显示：Macaw's Roofs 的文件名是 2.3.3，Modrinth 上写的是 2.3.2。
- `curseforge` 是 `{ "project": 数字, "file": 数字 }`，可以没有。接口要密钥，现在一项都没有。
- `support`：`native` 是有 Rust 移植版，`bridge` 是走兼容桥（要 Java 25，启动器据此提示），`data` 是只有数据。
- `mod`：移植版在 `modlist::ALL` 里的 id，只有 `native` 的有。启动器用它写 `--mods`：只启用装了 jar 的移植版，加上不靠 jar 的 `incontrol`。不写 `--mods` 时没装 jar 的移植版也会启用，方块、物品全是缺失贴图。Macaw's Furniture 的移植版只有 96 个柜台，所以标 `bridge`、不写 `mod`，整个 jar 走兼容桥。
- `format` 只在旧的启动器会读错时才加一。加新字段不加；启动器不认识的字段忽略，`format` 比它认识的大时用内嵌的那份。
- 数据包的 `install.name` 以 `.zip` 结尾：世界的 `datapacks` 不收 `.jar`。只改名字，内容不动。

### D6 核对清单的测试

放在 `crates/modtest/tests/`，它已经依赖 `modjar`、`sim`、`world`，别的 crate 不用加依赖。

- CI 上跑的 `scenario/verified_content.rs`：字段齐全、不重复、`install` 的目录和后缀、`test` 指的源文件里有这个测试函数、这个测试在 `tools/ci/test.ps1` 的本机清单里。最后一条按文件位置判断：`tests/<程序>/<模块>.rs` 看模块名，`tests/<名字>.rs` 看程序名，`src/` 下的看单元测试过滤串。
- 本机跑的 `integration/jar_verified_files.rs`：逐项找文件，核对字节数和两个哈希；把清单里的数据包按 `install.name` 放进临时世界，用 `sim` 列数据包的代码列一遍。

找文件的次序：`run/<install.dir>`、`run/mods`、本仓库旁边的 `jars/`、`rust-mc-wt/jars/`（含 `光影包/` 下一层）。找到几份就核对几份：各测试读的地方不一样，有一份不对就说明测的不是清单里的文件。

哈希用 `sha1`、`sha2` 这两个 crate，先看工作区里有没有现成的。

### D7 四个缺测试的文件

| 文件 | 补的测试 | 看什么 |
|---|---|---|
| Carry On 2.12.4 | `mods/carryon/tests/integration/jar_carryon.rs` | jar 认得出、版本等于移植时对照的 `2.12.4`、没有因为 Mixin 被拿掉、语言文件读得到 |
| Mouse Tweaks 2.31 | `mods/mousetweaks/tests/integration/jar_mousetweaks.rs` | 同上，版本 `2.31`；这个 jar 没有语言文件，改看设置界面的文字和配置键在 jar 的类里都有 |
| BSL 10.1.10 | `crates/shaderpack/tests/integration/jar_shaderpack_verified.rs` | 从 zip 读、默认选项下全部程序翻译得过 |
| Complementary Reimagined r5.10.1 | 同上 | 同上 |

光影包在游戏里的画面由现有视图 `shaderpack:<包>` 看，收尾时各跑一张。某个文件过不了就不进清单，不改测试迁就它。

### D8 别的线怎么加一项

`compat/README.md` 写三步：写好读这个文件的本机测试并登记进 `test.ps1`；跑 `tools/compat/entry.ps1 <文件> <类别> <支持方式> <测试源文件> <测试函数>`，它按文件的 sha512 查 Modrinth，打印填好的一项；`native` 的自己补上 `mod`；贴进清单，跑 D6 的两组测试。

脚本查不到这个哈希时非 0 退出，不拿文件名去猜。

### D9 `--log`：客户端自己写日志文件

启动器不能用管道接客户端的输出：玩家玩着玩着把启动器关了，管道就断了，`println!` 写不出去会 panic，游戏跟着没了。所以让客户端自己写进文件，启动器只在出错时读文件的末尾。

做法是启动最前面打开文件，用 `SetStdHandle` 换掉标准输出和标准错误的句柄。Rust 标准库每次写都重新取句柄，所以现有的 `println!`、`eprintln!` 和 panic 的信息不用改就都进文件。JVM 和驱动自己打印的不一定进得来。

只做 Windows；别的平台给一条警告，照旧写到标准输出。

## Risks / Trade-offs

- 漏改一处自己拼 `run` 的代码，文件会写进源码目录 → 规格第一个场景把全部位置都列出来测；另加一条守门测试，`crates/client/src` 里除了 `paths.rs` 和测试，不许出现 `root().join("run")`。
- `--game-dir` 指到用户现有的 `run\` → 和不给参数一样，不坏东西。
- 清单在 main 上改了，旧客户端还没有对应的支持 → 现在没有发行版，启动器用的是本机编的程序。有发行渠道时再按版本取清单，记进 `debt.md`。
- 走桥的模组要客户端编译时本机有 JDK 25 → 照旧，启动器只提示要 Java。

## Migration Plan

不给参数时行为不变，不用迁移。撤掉时回退合并提交即可；启动器会因为取不到清单改用内嵌的。

## Open Questions

无。发行渠道、CurseForge 密钥由用户定，不挡这个变更。
