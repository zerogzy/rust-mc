# rust-mc

用 Rust + Vulkan 从头写的 MC 式游戏：性能优先，不兼容原版，要联机，光影做在游戏里、参数可调。
贴图、模型、声音在首次运行时从本机的官方 jar 读取，不随程序分发。

## 怎么编译、启动
仓库根目录就是 Cargo 工作区，在根目录跑：

```
cargo build --release      # 产物在 target\release\client.exe
cargo test -p sim          # 测某个 crate
```

工具链锁在 `rust-toolchain.toml`。编好后双击桌面的「从零重写」快捷方式（指向 `target\release\client.exe`）。
从哪个目录启动都可以：路径由 `crates\client\src\paths.rs` 统一管理。

## 装模组

往 mods 文件夹里放一个文件就装上，删掉它，下次启动就没有。文件夹是空的就是原版。客户端看 `run\mods\`（带 `--game-dir <目录>` 的是 `<目录>\mods\`），专用服务器看 `<目录>\mods\`，两边要放得一样。

- **移植好的模组和本项目自己的模组放 `<id>.dll`**，id 就是下面表里 `mods\` 后面的名字。`cargo build --release --workspace` 以后在 `target\release\` 里，发布的版本里单独给。
- **dll 只能配同一次编译出来的游戏**：换了游戏的版本，dll 也要换成那个版本的。对不上的不装，日志里写着是哪个文件。
- **六个模组还要把原 jar 也放进来**：`mcwwindows`、`ls_spooky_foods`、`mcwfurnitures`、`appleskin`、`waddles`、`carryon` 的贴图和文字在 jar 里，只放 dll 会缺。别的移植好的模组什么都在 dll 里，不用放 jar：`cc_system_devices` 也是，放了 `cc_sable_control` 的 jar 也只装 dll 这一份。
- **没移植过的模组放原 jar**，由兼容桥跑它的 Java。移植过的只放 jar、不放 dll，也交给兼容桥；桥跑不了就不装，日志里写着要放哪个 dll。
- **四个科技模组还在程序里**（`immersiveengineering`、`immersivepetroleum`、`mekanism`、`mekanismgenerators`）：放原 jar，或者放一个名字是 `<id>.rmcmod` 的空文件。别的模组不认 `.rmcmod`。
- **有的模组要和别的一起装**：`corn_delight` 要 `farmersdelight`，`kaleidoscope_grilling` 要 `kaleidoscope_cookery`，`warbornrenewed` 要 `curios`，`real_earth` 要 `trees`，`immersivepetroleum` 要 `immersiveengineering`，`mekanismgenerators` 要 `mekanism`。少了的时候游戏不启动，报错写着要补哪个文件。

`client.exe`、`server.exe` 旁边要有 `engine.dll` 和 `std-<哈希>.dll`（引擎和 Rust 标准库，模组和游戏共用），挪动时一起挪。

命令行 `--mods <id,id,…>` 给测试和跑分用：给了就只装它列的，不看文件夹里有什么（没列进去的 jar 由兼容桥跑）；dll 先在 mods 文件夹里找，再到可执行文件旁边找，都没有就不启动。`--no-java` 不跑 Java 模组。

## 目录

| 目录 | 是什么 | 进不进 git |
|---|---|---|
| `Cargo.toml`、`crates\` | **全部代码**：Cargo 工作区，`crates\` 下是各个模块（见下表） | 进 |
| `mods\` | 按统一接口写的模组：每个模组一个 crate，只依赖 `modapi`，测试用 `modtest`；它的 `dll\` 是编成 `<id>.dll` 的外壳。全都默认不装，怎么装见上面「装模组」 | 进 |
| `mods\mcwwindows` | Macaw 的窗户：照 26.3 NeoForge 版 2.4.3 的 jar 移植的方块、物品、创造模式物品页和方块行为；贴图、模型、语言文件、配方从 `run\mods\` 里的 jar 读；默认不装，同样照 jar 移植、默认不装的还有 `incontrol`、`ls_spooky_foods`、`mcwfurnitures`、`appleskin`、`mousetweaks`、`waddles`、`carryon`（`modload::PORTS`） | 进 |
| `mods\real_earth` | 真实地球地形：登记预设 `real_earth:earth`（老名字 `rmc:earth` 是它的别名），里面的 `earth\` 是地形数据的下载和换算；默认不装，要和 `trees` 一起装（命令行 `--earth`、`--map-world` 也要装着它们） | 进 |
| `mods\vanilla_extra` | 原版扩展模组：底层不做的原版内容，用原版的名字（`minecraft:zombie`）；先补底层没有的生物，掉落、贴图、声音从官方 jar 读；默认不装 | 进 |
| `mods\diorama` | 世界地图（M）、小地图、路标，和命令行出图 `--map-bake`、`--map-world`；默认不装 | 进 |
| `mods\trees` | 圆枝干的树：树苗一段段长大、砍断整棵倒，和蓬松树叶、草随风摆、落叶堆在地上三种画法；默认不装，`real_earth` 要它一起装 | 进 |
| `mods\passablefoliage` | 叶间穿行：树叶不挡人和生物，在里面走得慢、摔进去被托住；默认不装，不装时树叶照原版站得住人 | 进 |
| （还在 `crates\` 里的老模组） | 沉浸工程、沉浸石油、通用机械和它的发电机 4 个，代码还没搬出来（冲刺后搬，见 `docs/待办.md` 第 14 条），装不装由 mods 文件夹决定，和别的模组一样默认不装。id 列在 `crates\modload\src\old.rs` | 进 |
| `mods\ftbessentials` | FTB Essentials 的指令：家、路径点、返回、随机传送、治疗飞行无敌速度、随身界面、套件；默认不装，不装时只有原版命令 | 进 |
| `mods\betteranimalmodels` | Better Animal Models：牛、猪、羊、鸡、狼、狐狸、猫换成它的模型和贴图；默认不装，不装时照原版画 | 进 |
| `mods\betteranimalsplus` | Better Animals Plus：鹿、驯鹿、瞪羚、野猪、棕熊、黑熊、野狼、郊狼、獾、松鼠、雉鸡、火鸡十二种动物，和它们的肉、皮毛、鹿角、蛋；默认不装，不装时只有原版的动物 | 进 |
| `mods\jei` | 配方查看（JEI 的样子和操作）：容器界面旁边的物品列表、搜索、书签和配方窗口；默认不装 | 进 |
| `mods\curios` | 饰品栏（Curios）：背饰、腰带、护符等格子和物品栏左边的面板，戴着的指南针、时钟、地图显示在左上角；默认不装，`warbornrenewed` 要它一起装 | 进 |
| `mods\carryon` | Carry On：两手空着，按住搬运键（默认左 Shift）右键，把箱子、机器和动物搬在手上走；默认不装 | 进 |
| `mods\effortless` | 轻松建造（Effortless Structure）：左 Alt 轮盘选线、墙、长方体、圆等 14 种模式，成片放、拆、复制粘贴，能撤销；默认不装 | 进 |
| `mods\farmers_dislikes` | 农夫琐事2（Farmers Dislikes）：牛猪羊鸡要养熟、要喂，会饿会拉，饲料槽、鸡笼、镰刀、熟肥、牧羊、蜂箱口粮、分份的奶桶，老鼠、麻雀和稻草人；默认不装，不装时动物和种田照原版 | 进 |
| `mods\sophisticatedbackpacks` | 精妙背包（Sophisticated Backpacks）：五档背包、四十八张升级卡、背包界面和存储设置；默认不装 | 进 |
| `mods\warbornrenewed` | WarBorn Renewed：头盔、防弹衣、吉利服、夜视仪、望远镜、电子战背包；要和 `curios` 一起装，默认不装 | 进 |
| `mods\pointblank` | Point Blank：61 把枪、配件、弹药、改枪界面、武器打印机；背上、腰上的格子要 `curios`；默认不装 | 进 |
| `mods\refurbished_furniture` | 重制版家具：桌椅柜子、厨房电器、接线供电、电视、电脑、工作台、邮箱；默认不装 | 进 |
| `mods\butchercraft` | 屠宰工艺：肉钩、屠宰台、绞肉机、尸体和各种肉、动物头、衣服、屠宰刀；默认不装 | 进 |
| `mods\kaleidoscope_tavern` | 森罗酒馆：酒桶、压榨桶、龙头、葡萄、酒和鸡尾酒、酒架、黑板和摆设；默认不装 | 进 |
| `mods\kaleidoscope_cookery` | 森罗厨房：炒锅、汤锅、蒸笼、石磨、案板、桌椅、茶壶、垃圾桶、农夫的衣帽；默认不装 | 进 |
| `mods\kaleidoscope_grilling` | 森罗烧烤：烤架、串、调料、榨油机、大缸、厨具架、花椒和鱼腥草；要和森罗厨房一起装，默认不装 | 进 |
| `mods\farmersdelight` | 农夫乐事：炉灶、厨锅、平底锅、砧板、作物、沃土、绳子、橱柜、派和宴席、帆布告示牌；默认不装 | 进 |
| `mods\corn_delight` | 玉米乐事：两截高的玉米、玉米做的菜；要装农夫乐事，默认不装 | 进 |
| `mods\physics_structures` | 物理结构：方块搭的船，会浮、会撞；物理内核在它的 `phys\`；现在只有测试视图会放，默认不装 | 进 |
| `mods\cc_system_devices` | 系统高级电脑和口袋电脑（cc_sable_control 的 `cc_system_devices`）：屏幕、键盘、红石、扬声器；跑 Lua 的核心在它的 `computer\`，默认不装 | 进 |
| `shaders\` | 光影着色器（运行时热重载；`vanilla\` 是首次运行从 jar 提取的原版天空贴图） | 进；`vanilla\` 不进 |
| `mods\incontrol\rules\` | InControl 的七份空规则模板，取包时放到 exe 旁的 rules 目录 | 进 |
| `rules\` | 开发时的本地规则。启用 InControl 且目录不存在时自动创建。**升级和回退前都要先把自定义规则备份到仓库外**，切换后按需放回。旧版跟踪这些文件，默认切回旧版可能直接覆盖忽略的本地规则。用 `git checkout --no-overwrite-ignore <旧版本>` 遇到冲突会中止 | 不进 |
| `target\` | 编译产物 | 不进 |
| `run\` | **游戏自己写的东西**：`saves\` 存档、`backups\` 存档备份、`options.json` 设置、`presets\` 光影预设、`screenshots\` 截图、`bench-results\` 跑分 | 只有内置的光影预设进 |
| `run\mods\` | 模组的 dll、jar 和开关文件，自己放进来；启动时看这里有什么定装哪些模组，也从 jar 里读资源和数据 | 不进 |
| `docs\总纲\` | `计划.md`（总体设计和全部进度日志）、`内容取舍.md`（原版内容留哪些、砍哪些） | 进 |
| `docs\物理\` | 物理引擎（替代 Sable）的设计稿和接入方案 | 进 |
| `docs\交接单\` | 每批搬运模组的进度、偏差和测试办法：科技、食物、材质包、WarBorn、精妙背包 | 进 |
| `reference\` | 只读的参考资料：原版 26.3 反编译源码、参考光影包（Derivative、iterationT）、从原版整理出来的交互参考和渲染参考 | 只有那两份 .md 进 |
| `tools\` | 从原版或模组导出数据的脚本（`*导出\`），生成 `crates\*\data\` 里的 .bin；`模型比对\` 是比对原版模型的工具；`ci\test.ps1` 是全量测试分 CI 和本机两半跑的脚本，开头是只能在本机跑的测试清单；`bench\bench.ps1` 是两个 exe（`bench_hooks`、`client`）钉 P 核交替跑分、输出 bench.md 表格的脚本 | 进；第三方 jar 和原版客户端不进 |
| `.github\workflows\` | GitHub Actions：推送 main、`change/`、`fix/` 分支时，在 GitHub 上跑全量测试的 CI 那一半 | 进 |
| `docs\` 根下 | `待办.md`（留着以后研究的事）、`review-and-testing.md`（测试和审查规则）、`lessons.md` / `lessons-summary.md`（踩坑记录）、`bench-noise.md`（各项基准自己的波动） | 进 |
| `openspec\` | OpenSpec：`specs\` 是已定的需求，`changes\` 是进行中和归档的变更 | 进 |
| `research\` | 模型研究的成果：要搬的模组的模型、动画怎么搬才不出错，含清单、标准答案、审查报告 | 进 |

## crates 里的模块

| 模块 | 管什么 |
|---|---|
| `client` | 游戏本体：窗口、输入、界面、所有玩法和模组的客户端部分 |
| `game` | 权威一侧：玩家、背包、掉落物、交互、每刻的推进；玩家的操作以动作（`Action`）交给它。不依赖图形、声音、窗口，以后服务端直接用。枪、成片放置、装备姿态、容器界面还在 `client` |
| `server` | 专用服务器：配置、名单、登录检查、控制台，QUIC 和 WebSocket 都能连；世界还没接进来。`server [目录]`，模组看 `<目录>\mods\`，`--mods` 和客户端的一样 |
| `sim` | 客户端和服务器共用的模拟：移动、碰撞、方块更新、红石、流体、机器 |
| `modapi` | 模组的统一开发接口：模组只依赖它，它只重新导出模组能用的类型和函数（事件、命令、上下文等，实现在 `sim::hooks`） |
| `modlist` | 全部模组静态连在一起的列表，只给测试用；顺序就是初始化顺序，和 `modload::KNOWN` 一样 |
| `modload` | 启动时装模组：模组目录里的 dll、jar 和开关文件（客户端 `run\mods\`，专用服务器 `<目录>\mods\`）；两端走同一个函数 |
| `engine` | 把 `modapi`、`sim`、`world` 编成 `engine.dll`，游戏和模组共用一份；不是工作区成员，原因见它的 `Cargo.toml` |
| `modtest` | 模组测试用的辅助（测试世界、建好的一局、临时规则目录），只给 `mods\*` 做 dev-dependency |
| `bench_hooks` | 事件总线的基准程序（`cargo run --release -p bench_hooks`），不进 `cargo test` |
| `world` | 方块、区块、地形生成、网格化、光照、区块流式加载 |
| `levelgen` | 原版 26.3 地形的噪声、群系、地表规则，和地表的树、花草等地物（`feature`），读官方 jar；世界预设 `minecraft:normal` 用它生成（`world/src/vanilla.rs`）。对照数据用 `tools/地形导出/导出.sh`、`tools/地物导出/导出.sh` 重新导出。基准：`cargo run --release -p levelgen --bin bench_levelgen -- <官方 jar>`，地物的换成 `bench_features` |
| `structure` | 原版 26.3 的结构模板、拼图拼接、选址、改地形的密度，读官方 jar 和数据包；原版世界里生成数据包和模组 jar 定义的拼图式结构（`world/src/vanilla/structures.rs`），`/locate structure`、`/place` 用它。基准：`cargo run -p structure --release --example bench_structure` |
| `shaderpack` | 读 OptiFine / Iris 格式的光影包，把里面的 GLSL 翻译成 SPIR-V，给出每个程序的 uniform、采样器、顶点输入、输出清单；渲染里用它跑选中的光影包（`gfx/src/pack`，在设置里选包、改选项）。看一个包翻译得怎么样：`cargo run -p shaderpack --release --example translate -- <包>` |
| `account_server` | 账号服务器：账号、角色、皮肤，Yggdrasil 接口（兼容 blessing-skin 加 `yggdrasil-api`），纯 Rust、数据全在一个目录里。`account_server serve <目录>` 单独跑，也能当库嵌进别的程序 |
| `net` | 联机的传输层：内存通道、QUIC、WebSocket 用同一个接口；还没接进游戏。回显服务器和压测：`cargo run --release -p net --bin net_bench` |
| `account` | 账号服务器的客户端这一侧（Yggdrasil 接口，authlib-injector 的规范）：登记和查询会话、皮肤下载，启动器和测试用的登录、刷新令牌。游戏里不登录：账号由启动器用命令行传来（`--username`、`--uuid`、`--accessToken`、`--yggdrasilRoot`，见 `crates/client/src/user.rs`），不传就是离线身份。特性 `fake-server` 是测试用的假账号服务器 |
| `protocol` | 联机的协议框架，在 `net` 上面：阶段、包表、登录、注册表同步、模组消息；还没接进游戏。基准：`cargo run --release -p protocol --bin protocol_bench` |
| `gfx` | Vulkan 渲染和光影模块 |
| `assets` | 从官方 jar 读取并烘焙贴图、模型 |
| `geo` | GeckoLib 格式的模型和动画 |
| `audio` / `jobs` / `profile` | 声音、线程池（分大小核）、性能统计 |

## 怎么干活
工作规则在根目录的 `CLAUDE.md`：每个需求走一个 OpenSpec 变更，在 `change/<变更名>` 分支上做，测试、审查都过了、用户确认后再合回 main。测试和审查的细则在 `docs\review-and-testing.md`。

## 想了解现状
1. `docs\总纲\计划.md` 最前面的「原则」和「架构」，以及末尾的「进度」。
2. `openspec\changes\`：进行中的变更。
3. `docs\交接单\`：2026-12-22 之前各批模组搬运的进度和偏差（那时的工作方式已经废弃，进行中的工作也已废弃）。
