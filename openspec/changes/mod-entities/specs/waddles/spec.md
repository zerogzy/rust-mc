## ADDED Requirements

### Requirement: 模组和资源

模组 `waddles` SHALL 在游戏的模组列表里，照 Waddles 0.15.0（NeoForge 26.3）的 jar 手工移植，声明资源和数据从 `run/mods/` 里 modId 是 `waddles` 的 jar 读（对照的版本是 0.15.0）：企鹅的贴图、刷怪蛋的物品模型和贴图、语言文件、声音。jar 不随程序分发；jar 不在时照常启动，只是这些资源读不到。配置（`ModConfigSpec`）不读文件，取 jar 里的默认值：`dropFish` 否、`dropExp` 是、`darkostoDefault` 否。

#### Scenario: 在模组列表里

- **WHEN** 用游戏的模组列表启动
- **THEN** 启动成功，列表里有 `waddles`，按名字 `waddles:adelie_penguin` 查得到生物种类

#### Scenario: 刷怪蛋的名字从 jar 的语言文件来

- **WHEN** `run/mods/` 里有 Waddles 的 jar，语言是简体中文，取物品 `waddles:adelie_penguin_spawn_egg` 的显示名
- **THEN** 是"阿德利企鹅刷怪蛋"；语言是英语时是"Adélie Penguin Spawn Egg"

#### Scenario: 刷怪蛋的图标从 jar 来

- **WHEN** `run/mods/` 里有 Waddles 的 jar，烘焙物品 `waddles:adelie_penguin_spawn_egg` 的外观
- **THEN** 用的贴图是 jar 里的 `assets/waddles/textures/item/adelie_penguin_spawn_egg.png`（16×16），不是缺失贴图

#### Scenario: jar 不在

- **WHEN** 模组目录里没有 Waddles 的 jar，用游戏的模组列表启动
- **THEN** 启动成功，日志里有一条含 `waddles` 的警告；`waddles:adelie_penguin` 照样注册了

### Requirement: 实体类型和属性

`waddles` SHALL 注册实体类型 `waddles:adelie_penguin`，照 `PenguinRegistry` 和 `AdeliePenguinEntity`：分类 `CREATURE`，宽 0.4 高 0.95，眼高 0.9，追踪范围 64，更新间隔 1，能在离玩家远的地方生成；属性是动物的默认值加最大生命 8、移动速度 0.16；幼体的尺寸是成体的 0.5 倍（眼高 0.5）。

#### Scenario: 类型的尺寸

- **WHEN** 查 `waddles:adelie_penguin` 这个种类
- **THEN** 它宽 0.4 高 0.95，存档名是 `waddles:adelie_penguin`

#### Scenario: 血量和速度

- **WHEN** 放一只成体企鹅
- **THEN** 它的血量是 8，血量上限是 8，这个种类的速度是 0.16

#### Scenario: 幼体的尺寸

- **WHEN** 放一只幼体企鹅
- **THEN** 它的碰撞箱宽 0.2 高 0.475

### Requirement: Goal 清单

企鹅的实体类 SHALL 照 `AdeliePenguinEntity.registerGoals` 登记 10 条 Goal，优先级和参数原样：0 `FloatGoal`；1 `EntityAIExtinguishFire`（`PanicGoal(2.0)` 的子类，条件是"是幼体或者着火"）；2 `PanicGoal(1.5)`；3 `BreedGoal(0.8)`；4 `AvoidEntityGoal(北极熊, 6.0, 1.0, 1.2)`；5 `TemptGoal(1.0, 鳕鱼和鲑鱼, 不会被吓跑)`；6 `FollowParentGoal(1.1)`；7 `RandomStrollGoal(1.0)`；8 `LookAtPlayerGoal(玩家, 6.0)`；10 `RandomLookAroundGoal`。引擎没有北极熊，第 4 条不起作用；引擎的生物不会着火，第 1 条只剩"是幼体"。

#### Scenario: 成体受惊

- **WHEN** 一只成体企鹅被玩家打了一下、没死，过 1 刻
- **THEN** 它在逃跑，速度倍数是 1.5

#### Scenario: 幼体受惊

- **WHEN** 一只幼体企鹅被玩家打了一下、没死，过 1 刻
- **THEN** 它在逃跑，速度倍数是 2.0

#### Scenario: 鳕鱼和鲑鱼引得动

- **WHEN** 一只成体企鹅站在离玩家 6 格的平地上，玩家主手拿着鳕鱼，过 300 刻；换成鲑鱼再来一次
- **THEN** 两次里它都进入过跟随，跟随时的速度倍数是 1.0，最后离玩家不到 3.5 格

#### Scenario: 别的东西引不动

- **WHEN** 同上，但玩家主手拿的是熟鳕鱼，过 300 刻
- **THEN** 这 300 刻里它没有进入过跟随

#### Scenario: 幼体跟成体

- **WHEN** 一只幼体企鹅离一只成体企鹅 8 格，玩家手里没有东西，过 20 刻
- **THEN** 幼体在跟随，速度倍数是 1.1

#### Scenario: 走向配偶

- **WHEN** 两只成体企鹅相距 6 格、都在求偶，过 1 刻
- **THEN** 它们走向对方的速度倍数是 0.8

#### Scenario: 北极熊那一条写警告

- **WHEN** 用游戏的模组列表启动
- **THEN** 日志里有一条警告，里面有 `waddles:adelie_penguin` 和 `AvoidEntityGoal`

### Requirement: 喂食和繁殖

企鹅的食物 SHALL 是鳕鱼和鲑鱼（`TEMPTATION_ITEMS`，`isFood` 和 `TemptGoal` 用的是同一份），生出来的是 `waddles:adelie_penguin` 的幼体（`getBreedOffspring`）。

#### Scenario: 喂鳕鱼进入求偶

- **WHEN** 生存模式玩家主手拿 2 个鳕鱼，右键一只成体企鹅
- **THEN** 手里剩 1 个，它的求偶时间是 600 刻

#### Scenario: 喂鲑鱼也行

- **WHEN** 生存模式玩家主手拿 2 个鲑鱼，右键一只成体企鹅
- **THEN** 手里剩 1 个，它的求偶时间是 600 刻

#### Scenario: 熟鳕鱼不行

- **WHEN** 生存模式玩家主手拿 2 个熟鳕鱼，右键一只成体企鹅
- **THEN** 手里还是 2 个，它没有进入求偶

#### Scenario: 生出小企鹅

- **WHEN** 两只成体企鹅相距 2 格，各喂 1 个鳕鱼，过 200 刻
- **THEN** 世界里有 3 只企鹅，新的那只是 `waddles:adelie_penguin` 的幼体

### Requirement: 刷怪蛋

`waddles` SHALL 注册物品 `waddles:adelie_penguin_spawn_egg`（`类型路径 + "_spawn_egg"`，一叠 64 个，对应企鹅），并把它加进原版的刷怪蛋物品页（`Waddles$Events.addToCreativeTab`）。

#### Scenario: 在刷怪蛋物品页里

- **WHEN** 用游戏的模组列表启动，看刷怪蛋物品页
- **THEN** 页里有 `waddles:adelie_penguin_spawn_egg`，排在原有的刷怪蛋后面

#### Scenario: 用蛋放一只企鹅

- **WHEN** 创造模式玩家拿着企鹅刷怪蛋，对着草方块的顶面右键
- **THEN** 那一格上方多了一只成体企鹅，血量 8

#### Scenario: 蛋点在企鹅身上

- **WHEN** 生存模式玩家拿 2 个企鹅刷怪蛋，右键一只成体企鹅
- **THEN** 多了一只幼体企鹅，手里剩 1 个

### Requirement: 掉落

企鹅死亡 SHALL NOT 掉任何战利品：`shouldDropLoot` 返回配置 `dropFish`，默认是否。jar 里的战利品表放在 `data/waddles/loot_tables/`（目录名是复数），26.3 读的是 `loot_table/`，原模组里这张表本来也读不到，这里不读它。

#### Scenario: 死了什么都不掉

- **WHEN** 玩家杀死一只成体企鹅
- **THEN** 没有掉出任何物品

#### Scenario: 幼体也不掉

- **WHEN** 玩家杀死一只幼体企鹅
- **THEN** 没有掉出任何物品

### Requirement: 模型

`waddles` SHALL 照 `ClientHandler.registerLayerDefinition` 登记两个层：`waddles:penguin#penguin` 是 `PenguinModel.createBodyLayer()`（贴图 32×32，根下 8 个零件，各一个方块），`waddles:penguin_baby#penguin_baby` 是它套上 `BabyModelTransform(["head", "beak"])`。渲染器照 `PenguinRenderer`：`AgeableMobRenderer`，成体用第一个层，幼体用第二个层。

#### Scenario: 成体的 8 个零件

- **WHEN** 烘焙 `waddles:penguin#penguin`
- **THEN** 根下正好有这 8 个零件，没有别的（方块写成 贴图偏移；起点；宽高深）：`head` (0,0)；(−2,−4,−2)；4×4×5，位置 (0,12,0)；`beak` (18,0)；(−0.5,−3,−4)；1×2×3，位置 (0,12,0)；`body` (0,9)；(−2.5,0,−2)；5×11×5，位置 (0,12,1)；`flipper_left` (20,10) 镜像；(0,0,−1)；1×7×3，位置 (2.5,12,0)，zRot −0.08726646；`flipper_right` (20,10)；(−1,0,−1)；1×7×3，位置 (−2.5,12,0)，zRot 0.08726646；`feet_left` (0,25) 镜像；(0,0,−3)；2×1×3，位置 (1,23,0)，yRot −0.2617994；`feet_right` (0,25)；(−2,0,−3)；2×1×3，位置 (−1,23,0)，yRot 0.2617994；`tail` (20,20)；(−1.5,−1,0)；3×3×1，位置 (0,23,3)，xRot 1.2566371

#### Scenario: 幼体的层

- **WHEN** 烘焙 `waddles:penguin_baby#penguin_baby`
- **THEN** `head` 和 `beak` 的位置是 (0,17,2)、缩放 1；其余 6 个零件三个缩放都是 0.5，位置是：`body` (0,18,0.5)，`flipper_left` (1.25,18,0)，`flipper_right` (−1.25,18,0)，`feet_left` (0.5,23.5,0)，`feet_right` (−0.5,23.5,0)，`tail` (0,23.5,1.5)；各零件的旋转和方块同成体

#### Scenario: 一共多少个面

- **WHEN** 加载生物模型，模组列表里有 `waddles`
- **THEN** `waddles:penguin#penguin` 和 `waddles:penguin_baby#penguin_baby` 各有 48 个面

### Requirement: 动作

企鹅的 `setup_anim` SHALL 照 `PenguinModel.setupAnim` 的字节码，余弦用原版 `Mth.cos` 的查表算法。记走路位置 p、幅度 s、c = cos(1.3324p)：幼体先把 `head`、`beak` 的 y 加 1.5、z 减 1.5；`head` 的 xRot、yRot 是俯仰、头的左右角乘 0.017453292，`beak` 跟它一样；`head.zRot` 和 `body.zRot` 是 1.4cs÷6；`feet_right.xRot` 是 1.2cs，`feet_left.xRot` 是 1.2s·cos(1.3324p+π)；`flipper_right.zRot` 是 0.08726646+s，`flipper_left.zRot` 是 −0.08726646−s；`tail.yRot` 是 1.96s·cos(0.6662p)。鳍的公式里本来有 `rotationFlipper`，但实体里 `moveFlipper` 永远是 false，它一直是 0，照搬：鳍只按幅度张开，不拍动。

#### Scenario: 站着不动

- **WHEN** 成体，走路位置 0、幅度 0，头的左右角 0、俯仰 0
- **THEN** `head`、`beak`、`body` 的三个旋转都是 0；`feet_left.xRot`、`feet_right.xRot` 是 0，yRot 还是 −0.2618 和 0.2618；`flipper_right.zRot` 是 0.0873，`flipper_left.zRot` 是 −0.0873；`tail` 的 xRot 是 1.2566、yRot 是 0（误差都不超过 0.001）

#### Scenario: 走路时

- **WHEN** 成体，走路位置 2.0、幅度 0.5，头的左右角 30 度、俯仰 10 度
- **THEN** `head` 的 xRot 0.1745、yRot 0.5236、zRot −0.1037；`beak` 的 xRot 0.1745、yRot 0.5236、zRot 0；`body.zRot` −0.1037；`feet_right.xRot` −0.5331，`feet_left.xRot` 0.5331；`flipper_right.zRot` 0.5873，`flipper_left.zRot` −0.5873；`tail.yRot` 0.2314（误差都不超过 0.001）

#### Scenario: 鳍不拍动

- **WHEN** 成体，幅度 0.5，走路位置分别是 2.0 和 7.0
- **THEN** 两次的 `flipper_right.zRot` 都是 0.5873，`flipper_left.zRot` 都是 −0.5873

#### Scenario: 幼体的头

- **WHEN** 幼体（用幼体的层），走路位置 0、幅度 0
- **THEN** 摆完姿势 `head` 和 `beak` 的位置都是 (0, 18.5, 0.5)

### Requirement: 贴图

企鹅的渲染器 SHALL 声明 4 张贴图 `waddles:textures/entity/penguin/` 下的 `adelie.png`、`adelie_child.png`、`darkosto.png`、`joshie.png`（都是 32×32），照 `PenguinRenderer.getTextureLocation` 选：没有名字时，幼体用 `adelie_child`，成体用 `adelie`（`darkostoDefault` 默认是否）。

#### Scenario: 成体和幼体的贴图

- **WHEN** 渲染状态没有名字，分别是成体和幼体
- **THEN** 成体回答 `waddles:textures/entity/penguin/adelie.png`，幼体回答 `waddles:textures/entity/penguin/adelie_child.png`

#### Scenario: 贴图从 jar 读进图集

- **WHEN** `run/mods/` 里有 Waddles 的 jar，加载生物模型；画一帧有一只成体企鹅
- **THEN** 加载时没有贴图读不到的警告；这只企鹅的实例指向的那 32×32 像素和 jar 里 `adelie.png` 解出来的一样

### Requirement: 按名字换贴图

有名字的企鹅 SHALL 照 `PenguinRenderer.getTextureLocation` 换贴图：名字转小写、去掉两头的空白以后，是 `joshie` 或 `joshiejack` 用 `joshie.png`；是 `darkosto` 用 `darkosto.png`；是 `waddles`、`adelie`、`girafi`、`wiiv` 用不看配置的默认贴图（幼体 `adelie_child`，成体 `adelie`）；别的名字和没有名字一样。前两种不分成体幼体。

#### Scenario: 叫 joshie 的

- **WHEN** 渲染状态的名字是 ` Joshie `（两头有空格），分别是成体和幼体
- **THEN** 两次都回答 `waddles:textures/entity/penguin/joshie.png`

#### Scenario: 叫 joshiejack 和 darkosto 的

- **WHEN** 名字分别是 `JoshieJack` 和 `darkosto`，成体
- **THEN** 分别回答 `joshie.png` 和 `darkosto.png` 那两张

#### Scenario: 叫 girafi 的幼体

- **WHEN** 名字是 `Girafi`，幼体
- **THEN** 回答 `waddles:textures/entity/penguin/adelie_child.png`

#### Scenario: 别的名字

- **WHEN** 名字是 `pingu`，成体
- **THEN** 回答 `waddles:textures/entity/penguin/adelie.png`

#### Scenario: 起了名的企鹅画出来换了贴图

- **WHEN** `run/mods/` 里有 Waddles 的 jar；玩家用改名为 `joshie` 的命名牌右键一只成体企鹅，画一帧
- **THEN** 这只企鹅的实例指向的像素和 jar 里 `joshie.png` 解出来的一样

### Requirement: 叫声

企鹅 SHALL 照 `AdeliePenguinEntity` 和 `WaddlesSounds` 用这 4 个声音事件：平常叫成体 `waddles:adelie.ambient`、幼体 `waddles:adelie.baby.ambient`，受伤 `waddles:adelie.hurt`，死亡 `waddles:adelie.death`。声音文件从 jar 读（`assets/waddles/sounds.json` 里每个事件对应一个 ogg）。

#### Scenario: 挨打和死亡的声音

- **WHEN** 一只成体企鹅被打了一下、没死；再把它打死
- **THEN** 先放了一次 `waddles:adelie.hurt`，死的时候放了一次 `waddles:adelie.death`

#### Scenario: 幼体的平常叫声

- **WHEN** 玩家站在一只幼体企鹅 4 格外，过 4000 刻
- **THEN** `waddles:adelie.baby.ambient` 至少放过一次，`waddles:adelie.ambient` 一次也没放

#### Scenario: 四个声音都解得出来

- **WHEN** `run/mods/` 里有 Waddles 的 jar，依次播放这 4 个声音事件
- **THEN** 解码的分别是 jar 里 `assets/waddles/sounds/` 下的 `adelie_ambient.ogg`、`adelie_baby_ambient.ogg`、`adelie_hurt.ogg`、`adelie_death.ogg`，每个解出来的采样数都大于 0

### Requirement: 自然生成

`waddles` SHALL 登记群系修改器类型 `waddles:penguin_spawn`（照 `PenguinSpawn.PenguinBiomeModifier`：群系在 `includeBiomes` 里、不在 `excludeBiomes` 里就加 `spawn` 写的生成项）和企鹅的生成位置规则（照 `AdeliePenguinEntity.canPenguinSpawn`：脚下的方块在标签 `waddles:penguin_spawnable_blocks` 里，并且这一格的亮度大于 8）。生成项和标签都从 jar 读：`add_penguin_spawn.json` 写的是企鹅、权重 10、一群 1～4 只，包含 `#waddles:spawn_include`（里面是 `#c:is_snowy`），排除 `#waddles:spawn_exclude`（`#c:is_forest`、`#c:is_mountain`、`#c:is_nether`）；能落脚的方块只有草方块。

#### Scenario: 寒冷带的名单多了企鹅

- **WHEN** `run/mods/` 里有 Waddles 的 jar，用游戏的模组列表启动
- **THEN** 寒冷气候带的自然生成名单是原有 5 项后面多一项企鹅、权重 10，企鹅一群 1～4 只；另外四个气候带的名单里没有企鹅

#### Scenario: 草方块上亮的地方能生成

- **WHEN** 寒冷带的一块平地地表是草方块，天空光 15；在这里放一群企鹅
- **THEN** 生成了 1～4 只企鹅

#### Scenario: 雪块上不生成

- **WHEN** 同上，但地表是雪块
- **THEN** 一只企鹅也没有生成

#### Scenario: 暗的地方不生成

- **WHEN** 地表是草方块，但落脚那一格的天空光和方块光都是 8
- **THEN** 一只企鹅也没有生成

#### Scenario: jar 不在就不自然生成

- **WHEN** 模组目录里没有 Waddles 的 jar，启动
- **THEN** 五个气候带的名单里都没有企鹅
