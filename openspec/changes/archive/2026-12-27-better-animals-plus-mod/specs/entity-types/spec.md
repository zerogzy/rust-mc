## MODIFIED Requirements

### Requirement: 注册实体类型

模组在初始化时 SHALL 能注册实体类型，全名是 `<模组 id>:<路径>`，写法照 `EntityType.Builder`：`of(实体类, 分类)`、`sized(宽, 高)`、`eye_height`、`client_tracking_range`、`update_interval`、`can_spawn_far_from_player`；不写尺寸时是 0.6×1.8。注册返回的键里有全名和种类编号，编号接在原有 11 种后面，按模组列表的顺序和注册的先后排。全名同时是这种生物的存档名和按名字查种类用的名字。路径不合法、同一个全名注册两次时启动 SHALL 失败，报错里有模组 id 和这个名字。

#### Scenario: 注册后按全名查得到

- **WHEN** 测试模组 `rmc_test_e` 注册 `critter`（分类 `Creature`，`sized(0.4, 0.95)`）
- **THEN** 按名字 `rmc_test_e:critter` 查到这个种类，它的存档名是 `rmc_test_e:critter`，宽 0.4 高 0.95；按 `critter` 查不到

#### Scenario: 编号接在原有的后面

- **WHEN** 测试模组先注册 `critter` 再注册 `beast`，模组列表里它前面没有别的模组注册实体类型
- **THEN** `critter` 的编号是 11，`beast` 是 12，生物种类一共 13 种

#### Scenario: 不写尺寸取默认值

- **WHEN** 测试模组注册一个类型，只写了分类
- **THEN** 这个种类宽 0.6 高 1.8

#### Scenario: 同名注册两次

- **WHEN** 测试模组把 `critter` 注册了两次
- **THEN** 启动失败，报错里有 `rmc_test_e:critter`

#### Scenario: 路径不合法

- **WHEN** 测试模组注册路径 `Bad Name`
- **THEN** 启动失败，报错里有 `rmc_test_e` 和 `Bad Name`

### Requirement: 存档里的名字

模组生物存档时种类 SHALL 写类型的全名，读档时按全名找回类型；原有 11 种照旧写短名。存档格式不变。读到的名字没有对应的类型时（模组卸掉了），这些生物 SHALL 被丢掉，并写一条警告，警告里有这个名字和丢掉了几只；别的生物照常读回。

#### Scenario: 存全名、读得回

- **WHEN** 世界里有一只 `rmc_test_e:critter`（血量 5，幼体），存档再读档
- **THEN** 存档里它的种类是 `rmc_test_e:critter`；读回来的世界里有一只这个类型的幼体，血量 5，位置和存的时候一样

#### Scenario: 原有的照旧写短名

- **WHEN** 世界里有一头牛，存档
- **THEN** 存档里它的种类是 `cow`

#### Scenario: 模组卸掉以后

- **WHEN** 存档里有 2 只种类写着 `gone_mod:thing` 的生物和 1 头牛，读档
- **THEN** 读回来的世界里只有那头牛；日志里有一条警告，里面有 `gone_mod:thing` 和 2

### Requirement: 自然生成的登记

模组 SHALL 能登记群系修改器的类型（照 NeoForge `BIOME_MODIFIER_SERIALIZERS`）和生成位置规则（照 `RegisterSpawnPlacementsEvent.register`）。启动时引擎读各模组 jar 的 `data/<命名空间>/neoforge/biome_modifier/*.json`，按 `type` 交给登记的类型，由它回答哪些气候带加哪些生成项（类型、权重、一群几只）。引擎没有群系，用五个气候带代替：寒冷带带群系标签 `c:is_snowy`、`c:is_cold`，五个带都带 `c:is_overworld`，别的标签哪个带都没有；群系标签文件从 jar 的 `data/<命名空间>/tags/worldgen/biome/` 读。加的生成项排在这个气候带原有名单的后面，生成时还要过登记的位置规则。`type` 没人登记的文件 SHALL 写一条警告后跳过。

#### Scenario: 修改器加的生成项进了名单

- **WHEN** 测试模组登记修改器类型 `rmc_test_e:add`（给包含标签里的气候带加一项）；测试 jar 里的修改器文件写着类型 `rmc_test_e:critter`、权重 7、一群 2～3 只、包含 `#c:is_snowy`
- **THEN** 寒冷带的名单是原有 2 项后面多一项 `critter` 权重 7，它一群 2～3 只；另外四个气候带的名单不变

#### Scenario: 经过标签文件再指到群系标签

- **WHEN** 修改器文件的包含写 `#rmc_test_e:cold_places`，测试 jar 的 `data/rmc_test_e/tags/worldgen/biome/cold_places.json` 里是 `#c:is_snowy`
- **THEN** 寒冷带的名单多了这一项

#### Scenario: 位置规则不过就不生成

- **WHEN** `critter` 的位置规则是"脚下是草方块"；寒冷带的一块地表全是雪块，在这里放一群 `critter`
- **THEN** 一只也没有生成

#### Scenario: 位置规则过了就生成

- **WHEN** 同上，但地表是草方块，在这里放一群 `critter`
- **THEN** 生成了 2～3 只 `critter`，生物生成事件的原因是自然生成

#### Scenario: 没人登记的修改器类型

- **WHEN** 测试 jar 里有一个修改器文件，`type` 是 `nobody:thing`
- **THEN** 启动成功，日志里有一条警告，里面有 `nobody:thing` 和这个文件的路径；各气候带的名单不变

## REMOVED Requirements

### Requirement: 不注册实体类型时原有生物不变

**Reason**: 引擎原有的种类从 23 种减到 11 种，十二种搬进模组 `betteranimalsplus`，编号、名单都变了。
**Migration**: 见新需求「引擎原有的生物」；搬走的十二种在能力 `better-animals-plus`。

## ADDED Requirements

### Requirement: 引擎原有的生物

生物种类 SHALL 是运行时的编号：引擎原有 11 种占编号 0～10，`Kind::Cow` 到 `Kind::Bee` 是原版的八种，`Kind::Rat`、`Kind::Sparrow`、`Kind::Scarecrow` 是农夫琐事2 的。没有模组注册实体类型时，这 11 种的存档名、尺寸、生命、速度、行为、掉落、自然生成的名单和生物计数 SHALL 不受模组接口影响。

#### Scenario: 原有 11 种的编号和数值

- **WHEN** 模组列表只有 `incontrol`
- **THEN** 生物种类一共 11 种；编号 0 是牛（存档名 `cow`，宽 0.9 高 1.4，生命 10，速度 0.2），编号 3 是鸡（`chicken`，0.4×0.7，生命 4，速度 0.25），编号 10 是稻草人（`scarecrow`，0.8×2.35，生命 20）；按编号排的存档名依次是 `cow`、`pig`、`sheep`、`chicken`、`wolf`、`fox`、`cat`、`bee`、`rat`、`sparrow`、`scarecrow`

#### Scenario: 按短名查原有的种类

- **WHEN** 按名字 `sheep` 查生物种类
- **THEN** 查到的是羊（编号 2）；按 `minecraft:sheep`、`Sheep` 查不到

#### Scenario: 自然生成的名单不变

- **WHEN** 模组列表只有 `incontrol`，取寒冷气候带（温度小于 0.15）的自然生成名单
- **THEN** 名单是狐狸 4、羊 3，顺序和权重都是这样

#### Scenario: 生物计数的长度

- **WHEN** 模组列表只有 `incontrol`，世界里放 2 头牛、1 只鸡，数一遍生物
- **THEN** 计数表有 11 项，牛那一项是 2，鸡那一项是 1，总数是 3

### Requirement: 模组动物走引擎自带的行为

实体类 SHALL 能登记一份 `Wild`：引擎自带的动物行为（狼、狐狸、猫用的那套）要的数值，包括怕人、打猎、什么时候主动打人、成群还手、扑、刨土、爬树、立起来吼、认主人、不用鞍就能骑、马那样喂。登记了的类型按这份数值走，不跑登记的 Goal；掉落能按这一只挑表。猎物里没有注册的类型 SHALL 跳过。

#### Scenario: 主动打人的

- **WHEN** 测试模组登记一种 `Wild`，写明离它 12 格以内就打；夜里生存模式的玩家站在 2 格外，过 200 刻
- **THEN** 玩家被打过；难度是和平时没有被打

#### Scenario: 挨了打才还手的

- **WHEN** 测试模组登记一种不主动打人、会还手的 `Wild`，玩家打它一下
- **THEN** 打之前它的目标是空的，打之后追着打那个玩家
