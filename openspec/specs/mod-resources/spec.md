# mod-resources Specification

## Purpose

兼容桥的第 1 层：游戏启动时从 `run/mods/` 里的 MC 26.3 NeoForge 模组 jar 按命名空间直接读资源和数据（方块状态、模型、贴图、物品模型定义、语言、声音、标签、合成配方、战利品表），这些文件不随程序分发。

## Requirements

### Requirement: 找模组 jar

游戏启动时 SHALL 扫 `run/mods/` 目录（路径从 `paths.rs` 取）里的 `*.jar`，读每个 jar 的 `META-INF/neoforge.mods.toml`，取 `[[mods]]` 下的 `modId` 和 `version`。`modId` 是模组列表里某个模组的 id 时，这个 jar 就是那个模组的资源来源。目录不存在时 SHALL 当作空目录。

#### Scenario: 认出窗户模组

- **WHEN** 测试用的模组目录里有 `mcw-windows-2.4.3-mc26.3neoforge.jar`
- **THEN** 认出 modId `mcwwindows`、版本 `2.4.3`，它是 `mcwwindows` 模组的资源来源

#### Scenario: 目录不存在

- **WHEN** 测试用的模组目录不存在
- **THEN** 启动照常，没有模组 jar

### Requirement: 不能用的 jar

`modId` 不在模组列表里的 jar（还没有 Rust 实现，要等兼容桥第 2 层）SHALL 不读，日志写一条警告，含有文件名和 modId。不是 zip、或者没有 `META-INF/neoforge.mods.toml` 的 jar SHALL 跳过，日志写一条含有文件名的警告。两个 jar 声明同一个 `modId` 时 SHALL 启动失败，报错里含有两个文件名，照 NeoForge 对重复模组的处理。

#### Scenario: 没有实现的模组

- **WHEN** 测试用的模组目录里有一个 `neoforge.mods.toml` 写着 `modId="rmc_test_unported"` 的 jar
- **THEN** 启动照常，日志里有一条同时含有这个文件名和 `rmc_test_unported` 的警告

#### Scenario: 坏 jar

- **WHEN** 测试用的模组目录里有一个内容是随便几个字节的 `broken.jar`
- **THEN** 启动照常，日志里有一条含 `broken.jar` 的警告

#### Scenario: 同一个模组两个 jar

- **WHEN** 测试用的模组目录里有两个 modId 都是 `mcwwindows` 的 jar，`a.jar` 和 `b.jar`
- **THEN** 启动失败，报错信息里同时含有 `a.jar` 和 `b.jar`

### Requirement: jar 缺了或者版本不对

模组列表里的模组声明了要从 jar 读资源、但找不到它的 jar 时，SHALL 照常启动：方块和物品照样注册，存档里它的方块不丢；只是没有模型（画成缺失贴图）、名字显示翻译键、没有配方、方块不掉东西；日志写一条警告，含有 modId 和移植时对照的 jar 版本。jar 的版本和移植时对照的版本不同时，SHALL 照样读，日志写一条警告，含有两个版本号。

#### Scenario: 没放窗户的 jar

- **WHEN** 模组列表里有 `mcwwindows`，模组目录是空的
- **THEN** 能查到方块 `mcwwindows:oak_window`；它的物品名显示 `item.mcwwindows.oak_window`；它的模型是缺失贴图的模型；日志里有一条同时含 `mcwwindows` 和 `2.4.3` 的警告

#### Scenario: 版本不同

- **WHEN** 模组目录里窗户 jar 的 `neoforge.mods.toml` 写的版本是 `2.4.4`
- **THEN** 照样读出它的资源，日志里有一条同时含 `2.4.3` 和 `2.4.4` 的警告

### Requirement: 按命名空间读资源

`命名空间:路径` 形式的资源引用（方块状态、模型、贴图、物品模型定义、声音、语言）SHALL 到这个命名空间的来源里找：`minecraft` 到原版 jar，模组的命名空间到这个模组的 jar。模型的父模型、贴图引用 SHALL 能跨命名空间。找不到的模型或贴图 SHALL 用缺失贴图代替，日志写一条含有那个引用的警告，不崩。

#### Scenario: 模组模型的父模型在原版

- **WHEN** 烘焙 `mcwwindows:oak_window[facing=north,part=base]`
- **THEN** 用的是 `mcwwindows:block/resizeable/oak_single` 这个模型，烘焙出来的面用到的贴图都在 `mcwwindows` 命名空间或 `minecraft` 命名空间下，没有缺失贴图

#### Scenario: 引用了不存在的贴图

- **WHEN** 一个模组模型引用了 `rmc_test_a:block/nothing` 这张贴图
- **THEN** 那些面用缺失贴图，日志里有一条含 `rmc_test_a:block/nothing` 的警告

### Requirement: 方块状态和模型的写法

方块状态文件 SHALL 支持 `variants` 和 `multipart` 两种写法，以及变体上的 `x`、`y` 旋转和 `uvlock`；模型元素 SHALL 支持 26.3 的旋转（含 ±22.5°、±45°）。

模型的每个面画在哪一层 SHALL 一个面一个面地定，照 26.3 `FaceBakery.computeMaterialTransparency` 和 `ChunkSectionLayer.byTransparency`：看这个面的 uv 盖住的那块贴图区域（动画贴图每一帧都看），里面有半透明像素（透明度不是 0 也不是 255）的进半透明层，否则有全透明像素（透明度 0）的进镂空层，否则进实心层；贴图引用写了 `force_translucent` 的面直接进半透明层。模型里的 `render_type` SHALL NOT 影响分层（NeoForge 26.3 没有读它的代码），写了也不报错。

#### Scenario: 半透明的模型画在半透明层

- **WHEN** 测试模组的模型 `rmc_test_a:block/glass` 没写 `render_type`，六个面用的贴图每个像素的透明度都是 128
- **THEN** 烘焙出来的六个面都在半透明层

#### Scenario: 写了 render_type 也按贴图分层

- **WHEN** 测试模组的模型 `rmc_test_a:block/opaque` 写着 `"render_type": "minecraft:translucent"`，六个面用的贴图每个像素的透明度都是 255
- **THEN** 烘焙出来的六个面都在实心层，不在镂空层，也不在半透明层；日志里没有关于 `render_type` 的警告

#### Scenario: 一个模型里的面各算各的

- **WHEN** 测试模组的一张 16×16 贴图：左半（x 0～7）透明度 255，右上四分之一（x 8～15，y 0～7）透明度 0，右下四分之一（x 8～15，y 8～15）透明度 128；一个模型的四个面都用这张贴图，uv 分别是 `[0,0,8,16]`、`[8,0,16,8]`、`[8,8,16,16]`、`[0,0,16,16]`
- **THEN** 四个面依次在实心层、镂空层、半透明层、半透明层

#### Scenario: force_translucent

- **WHEN** 测试模组的模型里，贴图引用写成 `{"sprite": "rmc_test_a:block/solid", "force_translucent": true}`，这张贴图每个像素的透明度都是 255
- **THEN** 用这个贴图引用的面在半透明层

#### Scenario: 变体旋转

- **WHEN** 烘焙 `mcwwindows:oak_window[facing=north,part=bottom]`（方块状态文件里这个变体是 `oak_top` 加 `x: 180`）
- **THEN** 烘焙结果和把 `oak_top` 绕 x 轴转 180° 的结果一样

### Requirement: 物品模型

物品的模型 SHALL 按 26.3 的物品模型定义 `assets/<命名空间>/items/<路径>.json` 找。

#### Scenario: 窗户物品

- **WHEN** 取物品 `mcwwindows:oak_window` 的模型
- **THEN** 用的是 `mcwwindows:block/resizeable/oak_single`

### Requirement: 语言

物品和方块的名字 SHALL 按翻译键（`item.<命名空间>.<路径>` 或 `block.<命名空间>.<路径>`）在当前语言里查，查不到就查 `en_us`，再查不到就显示翻译键本身，照原版。

#### Scenario: 没有简体中文时用英文

- **WHEN** 游戏语言是 `zh_cn`（窗户 jar 里没有 `zh_cn.json`）
- **THEN** 物品 `mcwwindows:oak_window` 的名字是 `Resizeable Oak Window`，物品 `mcwwindows:hammer` 的名字是 `Window Hammer`

### Requirement: 声音

模组 jar 里的 `assets/<命名空间>/sounds.json` 定义的声音事件 SHALL 能按 `命名空间:事件名` 播放，声音文件从同一个 jar 的 `assets/<命名空间>/sounds/` 里读。

#### Scenario: 窗户的声音

- **WHEN** 播放声音事件 `mcwwindows:block.window_open`
- **THEN** 解码的是窗户 jar 里的 `assets/mcwwindows/sounds/block/window_open.ogg`，解出来的采样数大于 0

### Requirement: 标签合并

模组 jar 里 `data/<命名空间>/tags/block/` 和 `tags/item/` 下的标签 SHALL 和原版、其他模组的同名标签合并，照原版 `TagLoader`：`replace` 为假时把条目加进去，为真时换掉之前的条目；条目可以是 id，也可以是 `#标签`；必需的条目找不到时，整个标签 SHALL 不加载，日志写一条含有标签名和缺的条目的错误。

#### Scenario: 窗户进了原版的墙标签

- **WHEN** 装着窗户模组，查标签 `minecraft:walls`
- **THEN** 里面有 `mcwwindows:oak_window`，也还有 `minecraft:cobblestone_wall`

#### Scenario: 模组自己的标签

- **WHEN** 查标签 `mcwwindows:windows`
- **THEN** 里面有 `mcwwindows:oak_window`

### Requirement: 合成配方

模组 jar 里 `data/<命名空间>/recipe/` 下类型为 `minecraft:crafting_shaped` 和 `minecraft:crafting_shapeless` 的配方 SHALL 加进工作台和配方查看界面，格式照 26.3（材料写 id 或 `#标签`）。其他类型的配方 SHALL 跳过，日志写一条含有配方 id 和类型的警告。

#### Scenario: 合成橡木窗户

- **WHEN** 工作台 3×3 里摆成 ` A / ABA / A `，A 是 `mcwwindows:window_base`，B 是 `minecraft:oak_log`
- **THEN** 产出 4 个 `mcwwindows:oak_window`

#### Scenario: 配方查看界面里有它

- **WHEN** 在配方查看界面里按产出查 `mcwwindows:oak_window`
- **THEN** 能查到工作台类的配方

### Requirement: 方块战利品表

模组方块被按会掉东西的方式拆掉时，SHALL 按模组 jar 里 `data/<命名空间>/loot_table/blocks/<路径>.json` 决定掉落，支持本变更试点用到的写法：`minecraft:item` 条目，条件 `minecraft:match_tool`。`match_tool` 的谓词照 26.3 `ItemPredicate` 读：只认 `items`、`count`、`components`、`predicates`，不认识的键忽略（忽略后是空谓词，任何工具包括空手都满足）。用到不支持的写法时，那张表 SHALL 不掉东西，日志写一条含有表名和那个写法的警告。

#### Scenario: 挖窗户掉自己

- **WHEN** 生存模式玩家空手挖掉 `mcwwindows:oak_window`
- **THEN** 掉出 1 个 `mcwwindows:oak_window`

#### Scenario: 谓词里不认识的键被忽略

- **WHEN** 一张方块战利品表的条件是 `minecraft:match_tool`，谓词是 `{"enchantments":[{"enchantment":"minecraft:silk_touch"}]}`；生存模式玩家空手挖掉这个方块
- **THEN** 照常掉出表里的物品，日志里没有关于这张表的警告

#### Scenario: 不支持的写法

- **WHEN** 测试用的模组 jar 里一张方块战利品表用了条件 `minecraft:random_chance`
- **THEN** 那个方块被挖掉时不掉东西，日志里有一条同时含有表名和 `minecraft:random_chance` 的警告

### Requirement: 不随程序分发

仓库 SHALL NOT 含有模组 jar 和从 jar 里解出来的文件；测试用到窗户 jar 时 SHALL 从本机的 `run/mods/` 读，jar 不在时这些测试 SHALL 失败并在信息里写明缺哪个 jar、放到哪里。

#### Scenario: 缺 jar 时测试的提示

- **WHEN** `run/mods/` 里没有窗户 jar，运行要用它的测试
- **THEN** 测试失败，信息里同时含有 `mcw-windows-2.4.3-mc26.3neoforge.jar` 和 `run/mods`
