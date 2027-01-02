# Spec Delta

## ADDED Requirements

### Requirement: 模组往包的列表里加包

模组 SHALL 能在初始化时登记一个回调，照 NeoForge 26.3 `AddPackFindersEvent` 往资源包或数据包的列表里加包。回调里看得到这次列的是哪一种。能加自己 jar 里的一个目录，写明种类、显示的名字、来源、是否一直启用、放最上还是最下，编号是 `mod/<modid>:<路径>`，种类和这次列的不同时不加；也能加一个来源，每次列包都 SHALL 重新问它，它给的包可以是 jar 里的目录，也可以是现场生成的文件。写的命名空间不是装着的模组时 SHALL 启动失败。那个模组没放 jar 时 SHALL 照常启动、没有这个包、写警告。坏包见「模组加的包坏了就报错」。同一种里两个包编号相同时 SHALL 用后加的；和引擎自己的包编号相同时 SHALL 不列、写警告。

#### Scenario: jar 里的一个目录

- **WHEN** 测试模组 `rmc_test_p` 的 jar 里有 `packs/a/pack.mcmeta`、`packs/a/data/p/function/f.mcfunction`、`packs/ab/data/p/function/g.mcfunction`，它把 `rmc_test_p:packs/a/` 登记成数据包
- **THEN** 数据包里有编号 `mod/rmc_test_p:packs/a/` 的包，包里的文件正好是 `data/p/function/f.mcfunction` 和 `pack.mcmeta`

#### Scenario: 现场生成的包

- **WHEN** 测试模组加一个来源，给的包编号是 `rmc_test_p:made`，文件是内存里的 `pack.mcmeta` 和 `data/p/function/f.mcfunction`
- **THEN** 数据包里有 `rmc_test_p:made`，读 `data/p/function/f.mcfunction` 得到的字节和给的一样

#### Scenario: 每次列包都重新问

- **WHEN** 来源第一次给一个包 `p:one`，以后给 `p:one` 和 `p:two`；打开世界以后执行 `reload`
- **THEN** 打开时只有 `p:one`，`reload` 以后两个都有

#### Scenario: 只列写明的那一种

- **WHEN** 模组把 `rmc_test_p:packs/a` 登记成资源包
- **THEN** 资源包里有它，数据包里没有

#### Scenario: 命名空间不是装着的模组

- **WHEN** 测试模组登记数据包 `nothing_here:packs/a`，启动
- **THEN** 启动失败，报错里有 `rmc_test_p` 和 `nothing_here`

#### Scenario: 没放 jar

- **WHEN** 测试模组登记了 `rmc_test_p:packs/a`，但没有它的 jar，启动
- **THEN** 启动成功，没有这个包，日志里有一条警告写着 `mod/rmc_test_p:packs/a`

#### Scenario: 编号相同

- **WHEN** 两个来源先后给编号都是 `p:same` 的包，里面 `data/p/function/f.mcfunction` 不同；第三个来源给编号是 `vanilla` 的包
- **THEN** `p:same` 只有一个，里面是后一个来源的文件；`vanilla` 还是引擎自己的，日志里有一条警告写着 `vanilla`

### Requirement: 模组加的包坏了就报错

模组加的包没有 `pack.mcmeta`、它不是 JSON、里面没有 `pack.description` 或者 `overlays` 段写错，就是坏包。照 NeoForge 26.3，有一个坏包，这一种包 SHALL 整个列不出来，不管它是不是必选、有没有启用；报错 SHALL 写明哪个模组加的、包的编号和原因。启动时列不出来 SHALL 启动失败，客户端两种都列，专用服务器只列数据包。启动以后来源才给坏包的，打开世界 SHALL 失败并说明原因，`world.json` 不变，新建的不留下存档目录；命令见 `commands-chat`，资源包见 `resource-packs`。格式版本不兼容或者写错的 SHALL 照列。来源自己看出包坏了、没交出来的 SHALL 只是没有这个包。玩家放进 `datapacks` 目录和 `run\resourcepacks\` 的坏包 SHALL 只写警告、不列，MUST NOT 让启动和打开世界失败。

#### Scenario: 启动时有坏的数据包

- **WHEN** 测试模组的来源给两个能停用的数据包：`p:bad` 里没有 `pack.mcmeta`，`p:good` 是好的；启动
- **THEN** 启动失败，报错里有 `rmc_test_p`、`p:bad` 和 `pack.mcmeta`

#### Scenario: 怎样算坏

- **WHEN** 依次只给一个包，`pack.mcmeta` 是：不是 JSON 的字；没有 `description` 的 `pack`；`overlays` 里没有 `entries`；版本范围不含现在的；`supported_formats` 是一个字符串
- **THEN** 前三次列不出来，报错里都有这个包的编号；后两次照列

#### Scenario: jar 里没有那个目录

- **WHEN** 测试模组的 jar 里没有 `packs/none`，它把 `rmc_test_p:packs/none` 登记成数据包，启动
- **THEN** 启动失败，报错里有 `mod/rmc_test_p:packs/none`

#### Scenario: 打开世界时才坏

- **WHEN** 来源启动时给好的 `p:a`，以后给的 `p:a` 里没有 `pack.mcmeta`；打开一个有的世界，再新建一个世界
- **THEN** 两次都打不开，说明里有 `rmc_test_p` 和 `p:a`；有的那个 `world.json` 的内容不变，新建的没有留下存档目录

#### Scenario: 来源自己挑掉

- **WHEN** 来源做了 `p:bad` 和 `p:good`，看到 `p:bad` 读不出来就没有交出来，启动
- **THEN** 启动成功，数据包里有 `p:good`，没有 `p:bad`

#### Scenario: 玩家放的坏包

- **WHEN** 测试模组加了好的 `p:good`；世界的 `datapacks` 目录里有没有 `pack.mcmeta` 的 `bad.zip` 和好的 `a`，打开这个世界
- **THEN** 打得开，启用的里有 `file/a` 和 `p:good`，没有 `file/bad.zip`，日志里有一条警告写着 `bad.zip`

### Requirement: 一直启用的数据包在启动时读

模组加的一直启用的数据包里，标签（方块、物品、兴趣点、群系、实体类型）、配方、方块和实体的战利品表、战利品修改器、群系修改器、地物 SHALL 在启动时和模组 jar 的 `data/` 一起读。标签按层合并；别的目录里同一路径的文件 SHALL 只用最上面一层的：放最上的包盖过模组 jar，模组 jar 里后面的盖过前面的，放最下的包在官方的下面，只补官方和模组 jar 都没有的。能停用的包里的这几类 SHALL NOT 生效，启动时每个包写一条警告，写明编号和是哪几类。

#### Scenario: 盖过 jar 里的配方

- **WHEN** 测试模组的 jar 里 `data/rmc_test_p/recipe/x.json` 是一个泥土合成一个石头，一直启用、放最上的包里同一路径的文件是一个泥土合成一个钻石
- **THEN** 合成格里放一个泥土得到一个钻石，规则表里材料只有泥土的配方只有一条

#### Scenario: 放最下的只补缺

- **WHEN** 同样的 jar，一直启用、放最下的包里有 `data/rmc_test_p/recipe/x.json`（泥土合成钻石）和 `data/rmc_test_p/recipe/y.json`（一个沙子合成一个钻石）
- **THEN** 泥土合成石头，沙子合成钻石

#### Scenario: 标签按层合并

- **WHEN** jar 的 `data/c/tags/item/rmc_test.json` 里有泥土，放最上的包同一路径的文件里有沙子；再换成包里的写着 `"replace": true`
- **THEN** 第一次标签里有泥土和沙子，第二次只有沙子

#### Scenario: 方块的战利品表

- **WHEN** 一直启用、放最上的包里 `data/minecraft/loot_table/blocks/dirt.json` 掉一个钻石，用空手挖泥土
- **THEN** 掉一个钻石，没有泥土

#### Scenario: 每一类都读得到

- **WHEN** 一个一直启用的现场生成的包里，方块、兴趣点、群系、实体类型的标签，战利品修改器、群系修改器和放置地物各有一个文件
- **THEN** 建出来的标签、战利品修改器、生成名单和地物表里各有它写的那一项

#### Scenario: 能停用的包

- **WHEN** 能停用的包里有 `data/rmc_test_p/recipe/y.json`（沙子合成钻石）和一个函数
- **THEN** 沙子合不出东西，启动的日志里有一条警告写着这个包的编号和 `recipe`

### Requirement: 模组加的数据包里的结构和维度

世界里启用的、模组加的数据包里的结构和维度 SHALL 和 `datapacks` 目录里的包一样读，不管包的内容在 jar 里还是现场生成的。生成地形的指纹 SHALL 算上它们：两端一样时相同，内容不同、或者只有一端启用时不同。

#### Scenario: 现场生成的结构

- **WHEN** 现场生成的能停用的包里有一个结构和它的结构集，新建世界；再把包停用、保存、重新打开
- **THEN** 第一次新生成的地形里有这种结构，第二次新生成的没有

#### Scenario: jar 里的维度

- **WHEN** 测试模组 jar 的 `packs/a/data/p/dimension/cave.json` 声明一个维度，`packs/a` 登记成数据包，新建世界
- **THEN** 世界里有维度 `p:cave`

#### Scenario: 地形的指纹

- **WHEN** 两端各有一个编号、内容都相同的现场生成的包，里面有 `data/p/worldgen/structure_set/a.json`；再改掉一端这个文件里的一个字；再让一端停用这个包
- **THEN** 第一次两端的指纹相同，后两次不同
