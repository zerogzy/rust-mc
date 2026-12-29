# vanilla-extra Specification

## Purpose

规定原版扩展模组（`vanilla_extra`）：底层不做的原版内容都放在这个模组里，默认不装，装上就补上原版的生物、盔甲和它们的掉落、外观、声音。

## Requirements

### Requirement: 开关

模组 `vanilla_extra` SHALL 默认不装，模组目录里有 `vanilla_extra.dll` 或者写进 `--mods` 才装。它注册的内容 SHALL 用 `minecraft` 命名空间。不装时群系名单里的这些生物照旧抽中了也不放。

#### Scenario: 默认不装

- **WHEN** 模组目录是空的，不写 `--mods`
- **THEN** 装上的模组里没有 `vanilla_extra`，查不到 `minecraft:zombie`

#### Scenario: 放模组文件

- **WHEN** 模组目录里有 `vanilla_extra.dll`
- **THEN** 查得到 `minecraft:zombie`、`minecraft:skeleton`、`minecraft:creeper`、`minecraft:spider`，和物品 `minecraft:bow`、`minecraft:arrow`、四种刷怪蛋

#### Scenario: 名单认得它们

- **WHEN** 装上它，用官方 jar 建各群系的名单
- **THEN** 引擎不认识的生物是 37 种（不装时 46 种，每补一种少一种），平原的怪物名单里僵尸、骷髅、苦力怕、蜘蛛都有种类

### Requirement: 盔甲

模组 SHALL 注册皮革、铜、锁链、铁、金、钻石六套盔甲，数值照 26.3 `ArmorMaterials`，玩家穿上照样减伤、磨损。僵尸、骷髅 SHALL 照 `Mob.populateDefaultEquipmentSlots` 按区域难度穿。

#### Scenario: 玩家穿一套

- **WHEN** 查六套每件的护甲值、韧性和耐久
- **THEN** 和 26.3 一样：整套铁是 15、钻石是 20 加韧性 8，铁胸甲耐久 240

#### Scenario: 难度越高穿得越多

- **WHEN** 困难难度、区域难度到顶，生成 2000 只僵尸；再在简单难度、世界刚开始时生成 2000 只
- **THEN** 前一批里 240 到 360 只穿着东西，后一批一只也没有

#### Scenario: 合成得出来

- **WHEN** 本机有官方 jar，在工作台上照原版摆皮革、铜、铁、金、钻石的四件盔甲，以及弓、箭
- **THEN** 合成出来的和原版一样，箭一次 4 支

### Requirement: 僵尸

僵尸 SHALL 照 26.3 `Zombie`：血 20、速度 0.23、攻击 3、护甲 2、跟随 35 格；5% 是小的，小的速度多一半；打玩家，挨打还手并叫来同类；白天着火；着火时空手打人会点着对方；困难难度下挨打时可能召来增援。

#### Scenario: 追着打玩家

- **WHEN** 夜里，生存模式的玩家在 10 格外，走 200 刻
- **THEN** 玩家挨过僵尸的打，普通难度下一下 3 点（没有盔甲）

#### Scenario: 小僵尸

- **WHEN** 生成 2000 只
- **THEN** 小的在 60 到 140 只之间，移动速度是大的 1.5 倍

#### Scenario: 掉落

- **WHEN** 打死 300 只
- **THEN** 掉腐肉，每只 0 到 2 个；玩家打死的另外偶尔有铁锭、胡萝卜、马铃薯

### Requirement: 骷髅

骷髅 SHALL 照 26.3 `AbstractSkeleton`、`Skeleton`：血 20、速度 0.25，拿着弓；15 格内看得见目标就停下、左右挪着射箭，普通难度隔 40 刻、困难隔 20 刻一箭；手里没有弓时近战；躲狼；白天找阴凉、着火。

#### Scenario: 射玩家

- **WHEN** 夜里，生存模式的玩家站在 10 格外不动，走 400 刻
- **THEN** 骷髅射出过箭，玩家被箭打中过

#### Scenario: 掉落

- **WHEN** 打死 300 只
- **THEN** 掉箭和骨头，每样每只 0 到 2 个

### Requirement: 苦力怕

苦力怕 SHALL 照 26.3 `Creeper`、`SwellGoal`：血 20、速度 0.25；离目标 3 格以内开始蓄力，满 30 刻爆炸，威力 3；目标到 7 格外或看不见时退回去；躲猫和豹猫；用打火石点它也会炸；被雷劈过的威力加倍。

#### Scenario: 靠近就炸

- **WHEN** 夜里，生存模式的玩家在 5 格外站着不动，走 200 刻
- **THEN** 炸了一次，苦力怕没有了，玩家受了爆炸伤害，地上有坑

#### Scenario: 走开就停

- **WHEN** 蓄力到 15 刻时玩家到了 10 格外，再走 40 刻
- **THEN** 没有炸，蓄力退到 0

#### Scenario: 规则关着不破坏方块

- **WHEN** 规则 `mob_griefing` 关着，苦力怕炸了
- **THEN** 玩家照样受伤，方块一格没少

#### Scenario: 躲猫

- **WHEN** 苦力怕旁边 4 格有一只猫
- **THEN** 它走开，离猫比原来远

### Requirement: 蜘蛛

蜘蛛 SHALL 照 26.3 `Spider`：血 16、速度 0.3，宽 1.4 高 0.9；撞着墙就往上爬；亮度到 0.5 就不找新目标，亮处打着打着也可能不打了；离目标 2 到 4 格时扑过去；不怕毒。

#### Scenario: 夜里打人，白天不打

- **WHEN** 玩家在 8 格外，走 300 刻；一次是午夜，一次是正午
- **THEN** 午夜玩家挨了打，正午没有

#### Scenario: 爬墙

- **WHEN** 蜘蛛和玩家之间有一堵 4 格高、很长的墙，玩家在墙那边
- **THEN** 600 刻里它的脚到过 4 格以上的高度

#### Scenario: 掉落

- **WHEN** 玩家打死 300 只
- **THEN** 掉线和蜘蛛眼，线每只 0 到 2 个，蜘蛛眼每只 0 到 1 个

### Requirement: 外观和声音

四种的模型 SHALL 照 26.3 的模型类，贴图、声音 SHALL 在运行时从官方 jar 读，不进仓库和程序。

#### Scenario: 画得出来

- **WHEN** 装上它，用官方 jar 加载客户端的生物模型
- **THEN** 四种都有渲染器，每张贴图都读得到，没有紫黑格子

#### Scenario: 截图

- **WHEN** 离屏渲染一个夜里的场景，四种各一只（端到端，主代理看图）
- **THEN** 四种的样子和原版一样，骷髅手里拿着弓

### Requirement: 存档

四种生物 SHALL 随世界存下来，读回来种类、位置、血量、大小、手里的东西、苦力怕的蓄力都一样。

#### Scenario: 存了再读

- **WHEN** 四种各一只，苦力怕带电，僵尸是小的，存了再读
- **THEN** 逐项一样

#### Scenario: 用命令摆出来

- **WHEN** 用 `/summon` 放一只写着 `powered`、`ExplosionRadius` 的苦力怕，和一只写着 `IsBaby` 的僵尸，再用 `/data merge` 去掉 `powered`
- **THEN** 苦力怕先带电后不带电，爆炸半径一直是写的那个数；僵尸是小的，跑得比大的快一半
