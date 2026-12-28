# 设计

## D1 引擎在一个动态库里

模组和游戏要用同一份全局状态（注册表、jar 表、`world::old`）。`crates/engine` 是只出 dylib 的 crate，自己没有代码，把 `modapi`、`sim`、`world` 和几个模组都用的第三方库装进 `engine.dll`。可执行程序写一句 `use engine as _;`，rustc 就从 `engine.dll` 里拿这些 crate，不另带一份。

- **各 crate 照旧是 rlib。** 不把 `modapi` 改成 dylib：那样每个依赖它的测试都要跟着动态连接。测试程序不写那一句，一切照旧是静态的，测的还是同样的东西。
- **`engine` 不是工作区成员**（根 `Cargo.toml` 的 `exclude`）。cargo 只给"不是这次点名要编的包"的 dylib 加 `-C prefer-dynamic`；是成员的话，`--workspace` 时标准库会静态装进 `engine.dll`，再连它的 crate 就有两份标准库，rustc 报错。
- 标准库因此也是动态的，`std-<哈希>.dll` 要一起带上。

## D2 每个模组一个外壳

`mods/<id>` 照旧是 rlib，`mods/<id>/dll` 是只有一句 `export_mod!` 的 dylib，编出 `<id>.dll`。连着别的模组的（`corn_delight` 用 `farmersdelight` 的代码，`kaleidoscope_grilling` 用 `kaleidoscope_cookery` 的），外壳再依赖那个模组的外壳，代码从那个 dll 里来，静态数据只有一份。

## D3 说明书和版本

Rust 没有稳定的 ABI，模组和引擎必须是同一次编译的。符号名里的哈希不跟着源码变，旧 dll 有可能装得上、然后崩，所以自己比：

- `modapi` 的 `build.rs` 把 `engine.dll` 里各 crate 的源码、`Cargo.lock`、工具链和编译配置算成一个编号；外壳的 `build.rs` 算出本模组的编号，和它连着的模组 dll 的编号。
- 每个 dll 里有一段说明书（`modapi::plugin::stamp`，512 字节，开头是固定的串）：id、依赖、引擎编号、自己的编号、连着谁。
- 装之前先从文件里读说明书，不对的不装，写一条警告。依赖也从说明书里看，少了就能照旧写明补哪个文件，不用先把 dll 装进来。
- 装进来以后再比一次 `modapi::plugin::ANCHOR` 的地址：可执行程序忘了连 `engine.dll` 时，模组登记的东西游戏看不到，要报错。

dll 装进来就不卸载，装卸都要重启游戏。

## D4 不做跨 crate 的 LTO

可执行程序连着动态库时，rustc 1.100 的 thin LTO 会丢掉动态库里静态数据的 `dllimport`，链接不过；dylib 自己做 LTO 要不稳定的 `-Zdylib-lto`。release 改成 cargo 默认的（只在 crate 里面做）。

量下来丢掉 LTO 影响不大，慢的是动态库的边界：泛型的热循环（`Mobs::tick`、`collide::collect`）编在可执行程序里，里面调的小函数在 `engine.dll` 里，没法内联。给这些小函数写 `#[inline]`。注册表按名字查的八张表也换成 `fast::Map`，补回挖方块慢的那一点。数字见 `bench.md`。

## D5 测试

- `modlist`（全部模组静态连在一起的列表）只给测试用。测试程序调 `modlist::link()`，`modload` 就从这份列表里拿模组的代码，挑模组、查依赖、读说明书走的还是同一条路，目录里放的是现场拼的、只有说明书的假文件。
- 真的 dll 装进真的程序：`crates/server/tests/scenario/dedicated_server.rs` 起服务器程序，模组 dll 是 dev-dependency，cargo 会先编好。
- `modload::KNOWN`（装的先后）和 `modlist::ALL` 要一样，有测试守着。先后决定方块编号和处理器的次序，和原来一样。

## D6 `--mods` 和测试模组

`--mods a,b` 只装列出来的：还写在引擎里的直接算；别的先找模组目录里的 dll，再找可执行文件旁边的 `<id>.dll`（cargo 编出来的、CI 传上来的都在那里，跑分和测试视图不用先复制）。找不到、不是同一次编译的，启动失败。没列进去的 jar 照旧由兼容桥跑。

生物试玩视图用的测试模组借企鹅的外观，原来带着 Waddles 的代码编在客户端里，现在是 `rmc_test_ai.dll`，用 `--mods waddles,rmc_test_ai`。

## D7 发布的样子

- 压缩包根目录：`client.exe`、`engine.dll`、`std-<哈希>.dll`、`shaders\`、`rules\`；`run\mods\` 是空的。
- 服务器：`server.exe` 旁边也要那两个 dll。
- 模组 dll 单独给，不放在 `client.exe` 旁边。
- CI 上传的一份里全都有：可执行文件、两个引擎 dll 和全部模组 dll 在同一个目录。
