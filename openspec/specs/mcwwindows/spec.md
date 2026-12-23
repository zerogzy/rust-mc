# mcwwindows Specification

## Purpose

试点模组 Macaw 的窗户（`mcwwindows`）在游戏里的行为：各类窗户、百叶窗、护窗板、窗帘、女儿墙、哥特窗、马赛克玻璃的放置、右键、联动、外形、掉落，照 MC 26.3 NeoForge 版 2.4.3 的 jar（以字节码为准），包括它在 26.3 里失效的地方。

记号：坐标 x 向东、z 向南；"玩家朝向"是放置时玩家面朝的水平方向；"点在这一格的 x=0.3 处"指点到的位置减去这一格的坐标后 x 分量是 0.3。各场景都装着窗户模组，`run/mods/` 里放着窗户 jar。

## Requirements

### Requirement: 方块和物品

模组 SHALL 注册 346 个方块（命名空间 `mcwwindows`）、351 个物品（346 个方块物品，加上 `window_base`、`window_half_bar_base`、`window_centre_bar_base`、`hammer`、`key`），以及一个标题键为 `itemGroup.mcwwindows` 的创造模式物品页。

#### Scenario: 数量

- **WHEN** 数注册表里命名空间是 `mcwwindows` 的方块和物品
- **THEN** 方块 346 个，物品 351 个

#### Scenario: 创造模式物品页

- **WHEN** 打开创造模式物品栏，翻到标题为 `Macaw's Windows` 的那一页
- **THEN** 里面有 `mcwwindows:oak_window2` 和 `mcwwindows:hammer`

### Requirement: 平开窗的放置和开关

平开窗（`oak_window2`、`oak_four_window` 这一类，以及竖排窗 `oak_pane_window`）放下时 SHALL 是 `facing` 为玩家朝向、`windowstate=closed`。主手不是钥匙、也不是这种窗户的物品时右键 SHALL 这样变：关着的打开，开向按点到的位置定（facing=north 时 x≤0.5 为 `open_right`，否则 `open_left`；south 相反；west 时 z≥0.5 为 `open_right`；east 时 z≤0.5 为 `open_right`）；开着的关上。打开播放 `mcwwindows:block.window_open`，关上播放 `mcwwindows:block.window_close`，音量 0.5，音调在 0.8 到 0.9 之间。

#### Scenario: 放下

- **WHEN** 玩家朝向北，放下 `mcwwindows:oak_window2`
- **THEN** 那一格是 `mcwwindows:oak_window2[facing=north,windowstate=closed]`

#### Scenario: 按点的位置往右开

- **WHEN** (0,64,0) 是 facing=north、closed 的 oak_window2，玩家空手右键，点在这一格的 x=0.3 处
- **THEN** 它变成 `windowstate=open_right`；这一刻发出一条 `mcwwindows:block.window_open`，音量 0.5，音调不小于 0.8、小于 0.9

#### Scenario: 往左开

- **WHEN** 同上，点在 x=0.7 处
- **THEN** 它变成 `windowstate=open_left`

#### Scenario: 关上

- **WHEN** (0,64,0) 是 facing=north、open_left 的 oak_window2，玩家空手右键
- **THEN** 它变成 `windowstate=closed`；这一刻发出一条 `mcwwindows:block.window_close`

#### Scenario: 拿着同种窗户右键是放一个

- **WHEN** (0,64,0) 是 facing=north、closed 的 oak_window2，玩家主手拿 oak_window2，朝北，右键它的顶面
- **THEN** (0,64,0) 还是 closed；(0,65,0) 放下了一个 oak_window2

### Requirement: 平开窗竖着连动

平开窗开关时，SHALL 从被点的那格分别向上、向下逐格找：同一种方块、`facing` 相同、`windowstate` 不等于目标值的，设成目标值并继续往外找，遇到不满足的格就停，每个方向最多 101 格。水平方向不连动。连动时上了锁的窗也会被改掉。

#### Scenario: 三格一起开

- **WHEN** (0,64,0)、(0,65,0)、(0,66,0) 是 facing=north、closed 的 oak_window2，玩家空手右键 (0,65,0)，点在 x=0.3 处
- **THEN** 三格都是 `open_right`；只发出一条开窗声音

#### Scenario: 朝向不同就停

- **WHEN** 同上，但 (0,64,0) 是 facing=east
- **THEN** (0,65,0)、(0,66,0) 是 `open_right`，(0,64,0) 还是 closed

#### Scenario: 隔一格就停

- **WHEN** (0,64,0)、(0,66,0) 是 facing=north、closed 的 oak_window2，(0,65,0) 是石头；玩家空手右键 (0,64,0)
- **THEN** (0,64,0) 打开了，(0,66,0) 还是 closed

#### Scenario: 水平不连动

- **WHEN** (0,64,0)、(1,64,0) 是 facing=north、closed 的 oak_window2，玩家空手右键 (0,64,0)
- **THEN** (1,64,0) 还是 closed

#### Scenario: 连动改掉锁

- **WHEN** (0,64,0) 是 locked、(0,65,0) 是 closed，都是 facing=north 的 oak_window2；玩家空手右键 (0,65,0)，点在 x=0.3 处
- **THEN** 两格都是 `open_right`

### Requirement: 钥匙上锁

主手拿 `mcwwindows:key` 右键平开窗时，不是 `locked` 的 SHALL 上锁、是 `locked` 的 SHALL 解锁成 `closed`，并且向窗户所在平面里左右相邻的一格、上下各一格和隔一格扩散到同一种、`facing` 相同、锁的状态和目标不同的窗；播放 `minecraft:block.iron_trapdoor.close`。上了锁的窗，主手拿钥匙以外的东西右键 SHALL 没有反应。

#### Scenario: 上锁扩散

- **WHEN** (0,64,0)、(1,64,0)、(0,66,0) 是 facing=north、closed 的 oak_window2，(0,65,0) 是石头；玩家主手拿钥匙右键 (0,64,0)
- **THEN** 三格都是 `locked`；这一刻发出一条 `minecraft:block.iron_trapdoor.close`

#### Scenario: 解锁

- **WHEN** (0,64,0) 是 facing=north、locked 的 oak_window2，玩家主手拿钥匙右键它
- **THEN** 它变成 `closed`

#### Scenario: 锁着的窗空手打不开

- **WHEN** (0,64,0) 是 facing=north、locked 的 oak_window2，玩家空手右键它
- **THEN** 它还是 `locked`，没有发出声音

### Requirement: 平开窗的外形

平开窗的轮廓 SHALL 是贴在格子中间的 2 像素薄板（facing 为 north/south 时 box(0,0,7,16,16,9)，east/west 时 box(7,0,0,9,16,16)）；关着和上锁时碰撞和轮廓一样，开着时碰撞为空。被活塞推时 SHALL 被打掉并掉落。

#### Scenario: 开着能穿过

- **WHEN** (1,64,0) 是 facing=east、open_left 的 oak_window2，玩家站在 (0.5,64,0.5) 朝 +x 走 40 刻
- **THEN** 玩家走过了 x=2

#### Scenario: 关着穿不过

- **WHEN** 同上，但窗是 closed
- **THEN** 玩家的 x 一直不大于 1.1375（窗的薄板从 x=1.4375 开始，玩家半宽 0.3）

#### Scenario: 被活塞推

- **WHEN** 活塞朝 +x 推 (1,64,0) 的 oak_window2
- **THEN** (1,64,0)、(2,64,0) 都不是 oak_window2，地上掉出 1 个 oak_window2

### Requirement: 竖排窗的分段

竖排窗（`oak_pane_window` 这一类）的 `part` SHALL 按正上方、正下方是不是同一种方块（不看 facing）定：上下都是为 `middle`，只有下方是为 `above`，只有上方是为 `below`，都不是为 `base`；放下时和邻居变化时都重算。

#### Scenario: 叠三格

- **WHEN** 在 (0,64,0)、(0,65,0)、(0,66,0) 依次放下 oak_pane_window
- **THEN** 三格的 part 依次是 `below`、`middle`、`above`

#### Scenario: 拆掉中间

- **WHEN** 同上，再挖掉 (0,65,0)
- **THEN** (0,64,0) 是 `base`，(0,66,0) 是 `base`

### Requirement: 连体窗的分段

连体窗（`oak_window` 这一类）放下时玩家朝向北或南为 `facing=north`，东或西为 `facing=east`。`part` SHALL 按六个邻居里同一种方块（不看对方的 facing）算：竖向上下都有为中、只有下方为顶、只有上方为底、都没有为单层；横向 facing=north 看东西两侧，facing=east 看南北两侧，只有西（或北）为左、两侧都有为中、只有东（或南）为右。横向都没有时，单层、顶、中、底依次是 `base`、`top`、`middle`、`bottom`；有横向时是 `single_`、`top_`、`mid_`、`bot_` 加 `l`、`m`、`r`。放下和邻居变化时重算。

#### Scenario: 一行三格

- **WHEN** 玩家朝北，在 (0,64,0)、(1,64,0)、(2,64,0) 依次放下 oak_window
- **THEN** 三格的 part 依次是 `single_r`、`single_m`、`single_l`

#### Scenario: 竖着三格

- **WHEN** 玩家朝北，在 (0,64,0)、(0,65,0)、(0,66,0) 依次放下 oak_window
- **THEN** part 依次是 `bottom`、`middle`、`top`

#### Scenario: 2×2

- **WHEN** 玩家朝北，在 (0,64,0)、(1,64,0)、(0,65,0)、(1,65,0) 放下 oak_window
- **THEN** (0,64,0) 是 `bot_r`，(1,64,0) 是 `bot_l`，(0,65,0) 是 `top_r`，(1,65,0) 是 `top_l`

#### Scenario: 不看邻居的朝向

- **WHEN** (0,64,0) 是 facing=north 的 oak_window，在 (1,64,0) 放一个 facing=east 的 oak_window
- **THEN** (0,64,0) 的 part 是 `single_r`

### Requirement: 用锤子换连体窗的样式

主手拿 `mcwwindows:hammer` 或 `minecraft:shears` 右键连体窗、主手拿 `mcwwindows:hammer` 右键哥特窗，SHALL 把 `part` 按属性取值的顺序换到下一个（最后一个之后回到第一个），不播声音。空手右键连体窗 SHALL 没有反应。

#### Scenario: 锤子换样式

- **WHEN** (0,64,0) 是 `part=base` 的 oak_window，玩家主手拿锤子右键它
- **THEN** 它变成 `part=top`

#### Scenario: 最后一个回到第一个

- **WHEN** (0,64,0) 是 `part=single_r` 的 oak_window，玩家主手拿剪刀右键它
- **THEN** 它变成 `part=base`

#### Scenario: 空手没反应

- **WHEN** (0,64,0) 是 `part=base` 的 oak_window，玩家空手右键它
- **THEN** 还是 `part=base`

### Requirement: 锤子留下的全局标记（照 26.3 原样）

照 26.3 jar 原样：用锤子或剪刀换过一次样式以后，同一种连体窗（或同一种哥特窗）在整个世界里都 SHALL NOT 再因为邻居变化重算 `part`。这个标记不存盘。连体窗的标记在之后放下一个同种连体窗时清掉，放下时朝向北的，相邻的同种窗随之重算；哥特窗的标记不会清掉，直到程序重启。

#### Scenario: 标记还在时拆邻居

- **WHEN** (0,64,0)、(1,64,0) 是一行两格 facing=north 的 oak_window（`single_r`、`single_l`），玩家拿锤子右键 (5,64,0) 的另一个 oak_window；然后挖掉 (1,64,0)
- **THEN** (0,64,0) 还是 `single_r`

#### Scenario: 放下同种窗清掉标记

- **WHEN** (0,64,0) 是 facing=north、`part=base` 的 oak_window，玩家拿锤子右键它（变成 `top`）；然后玩家朝北在 (1,64,0) 放一个 oak_window
- **THEN** (1,64,0) 是 `single_l`；(0,64,0) 被重算成 `single_r`（锤子改的样式没了）

#### Scenario: 哥特窗的标记不清

- **WHEN** 玩家拿锤子右键一个 end_brick_gothic；然后在别处放一个 end_brick_gothic A，再在 A 正上方放一个 end_brick_gothic
- **THEN** A 还是 `part=base`

### Requirement: 百叶窗

百叶窗（`oak_blinds` 这一类）放下时 `facing` 是玩家朝向的反方向，`blindsstate=open`；`part` 在正上方是同一种时为 `bottom`，否则为 `top`。主手不是同种百叶窗的物品时右键，SHALL 把 `blindsstate` 按 closed → open → raised → closed 换到下一个，并向六个方向扩散到所有相连的同一种百叶窗（不看 facing），都设成同一个值；播放 `mcwwindows:block.blinds_close`。照 26.3 原样，百叶窗在任何状态下都 SHALL NOT 挡光。

#### Scenario: 放下

- **WHEN** 玩家朝北，放下 oak_blinds
- **THEN** 那一格是 `facing=south,blindsstate=open,part=top`

#### Scenario: 换状态并扩散

- **WHEN** (0,64,0) 是 facing=south、open 的 oak_blinds，(1,64,0) 是 facing=east、raised 的 oak_blinds，(0,65,0) 是 facing=south、closed 的 oak_blinds；玩家空手右键 (0,64,0)
- **THEN** 三格都是 `blindsstate=raised`；这一刻发出一条 `mcwwindows:block.blinds_close`

#### Scenario: 关上也不挡光

- **WHEN** 露天的 (0,70,0) 是 `blindsstate=closed` 的 oak_blinds，下面 (0,69,0) 是空气，中午
- **THEN** (0,69,0) 的天空光是 15

### Requirement: 护窗板

护窗板（`oak_shutter` 这一类）放下时 `facing` 是玩家朝向顺时针转 90°，`open=false`，`hinge` 按点到的位置定（玩家朝北时 x>0.5 为 `right`，否则 `left`）。主手不是同种护窗板的物品时右键，SHALL 把 `open` 取反，并扩散到同一种、`facing` 相同、`open` 和目标不同的邻居：东西南北各一格、上面一格、下面一格和下面隔一格；播放 `mcwwindows:block.window_open`。

#### Scenario: 放下

- **WHEN** 玩家朝北，点在新格子的 x=0.7 处放下 oak_shutter
- **THEN** 那一格是 `facing=east,open=false,hinge=right`

#### Scenario: 往下能隔一格

- **WHEN** (0,64,0)、(0,66,0) 是 facing=east、open=false 的 oak_shutter，(0,65,0) 是空气；玩家空手右键 (0,66,0)
- **THEN** 两格都是 `open=true`

#### Scenario: 往上不能隔一格

- **WHEN** 同上，玩家空手右键 (0,64,0)
- **THEN** (0,64,0) 是 `open=true`，(0,66,0) 还是 `open=false`

### Requirement: 窗帘

窗帘（`red_curtain` 这一类）放下时 `facing` 是玩家朝向顺时针转 90°，`tied=none`。主手不是同种窗帘的物品时右键，SHALL 把 `tied` 按属性取值的顺序换到下一个（最后一个之后回到 `none`），不播声音；两手都空、而且玩家是下蹲姿态时 SHALL 换到上一个。窗帘的碰撞为空，一下就能挖掉。

#### Scenario: 往后换

- **WHEN** (0,64,0) 是 `tied=none` 的 red_curtain，玩家空手、站着右键它
- **THEN** 它变成 `tied=left`

#### Scenario: 下蹲往前换

- **WHEN** 同上，玩家两手空、潜行下蹲着右键它
- **THEN** 它变成 `tied=base_half_wave`

#### Scenario: 能穿过

- **WHEN** (1,64,0) 是 red_curtain，玩家站在 (0.5,64,0.5) 朝 +x 走 40 刻
- **THEN** 玩家走过了 x=2

### Requirement: 女儿墙

女儿墙（`oak_log_parapet` 这一类）放下时 `facing` SHALL 是玩家朝向顺时针转 90°。正上方的方块在 `#minecraft:flower_pots` 里时 SHALL 是 `part=flower`，否则 `part=empty`；只在上方那一格变化时重算。

#### Scenario: 放上花盆

- **WHEN** (0,64,0) 是 `part=empty` 的 oak_log_parapet，在 (0,65,0) 放一个花盆
- **THEN** (0,64,0) 变成 `part=flower`

#### Scenario: 拿走花盆

- **WHEN** 同上，再挖掉花盆
- **THEN** (0,64,0) 变成 `part=empty`

### Requirement: 哥特窗

哥特窗（`end_brick_gothic` 这一类）放下时 `facing` 是玩家朝向的反方向，`open=false`，`part` 规则和竖排的箭孔一样（上下都有为 `middle`，只有下方为 `top`，只有上方为 `bottom`，都没有为 `base`）。主手不是锤子、也不是同种哥特窗的物品时右键，SHALL 把 `open` 取反，并在周围 3×3×3（含斜对角）里扩散到同一种、`facing` 相同、`open` 和目标不同的哥特窗；播放 `mcwwindows:block.bars_open`。扩散 SHALL 完全照原模组：递归，没有深度上限。

#### Scenario: 斜对角也连动

- **WHEN** (0,64,0)、(1,65,0) 是 facing=south、open=false 的 end_brick_gothic，玩家空手右键 (0,64,0)
- **THEN** 两格都是 `open=true`；这一刻发出一条 `mcwwindows:block.bars_open`

#### Scenario: 没有深度上限

- **WHEN** (0,64,0) 到 (199,64,0) 一排 200 格都是 facing=south、open=false 的 end_brick_gothic，玩家空手右键 (0,64,0)
- **THEN** 200 格全部是 `open=true`

### Requirement: 马赛克玻璃和单向玻璃

马赛克玻璃（`white_mosaic_glass` 这一类）的 `part` SHALL 照箭孔的规则（上下都有为 `middle`，只有下方为 `top`，只有上方为 `bottom`，都没有为 `base`）；它是完整方块、不挡天空光，同种相邻时接触面不画。单向玻璃 `one_way_glass` SHALL 挡光 1 级；`one_way_glass_pane` 不挡光。

#### Scenario: 马赛克玻璃叠三格

- **WHEN** 在 (0,64,0)、(0,65,0)、(0,66,0) 依次放下 white_mosaic_glass
- **THEN** part 依次是 `bottom`、`middle`、`top`

#### Scenario: 单向玻璃挡光 1 级

- **WHEN** 露天的 (0,70,0) 是 one_way_glass，下面 (0,69,0) 是空气，中午
- **THEN** (0,69,0) 的天空光是 14

### Requirement: 和原版方块连接

在原版 `#minecraft:walls` 里的窗户（由窗户 jar 的标签加进去），SHALL 让原版玻璃板、铁栏杆、墙在朝它的一侧连上，栅栏门挨着它时 `in_wall=true`。

#### Scenario: 玻璃板连上窗户

- **WHEN** (0,64,0) 是 oak_window2，在 (1,64,0) 放一块原版玻璃板
- **THEN** (1,64,0) 的玻璃板 `west=true`

#### Scenario: 墙连上窗户

- **WHEN** (0,64,0) 是 oak_window2，在 (1,64,0) 放一段圆石墙
- **THEN** (1,64,0) 的墙 `west` 不是 `none`

### Requirement: 挖掘和掉落

挖掘速度和合适工具 SHALL 按窗户 jar 合并后的 `minecraft:mineable/*` 标签（经 `#minecraft:walls` 进了 `mineable/pickaxe` 的木窗，用镐也算合适工具）。掉落 SHALL 按窗户 jar 的战利品表：346 个方块都掉自身；马赛克玻璃、单向玻璃的表里那条旧写法的精准采集条件在 26.3 里不起作用（照 26.3 `ItemPredicate` 只认 `items`、`count`、组件），所以不用精准采集也掉自身，爆炸炸掉的也掉。

#### Scenario: 斧子比空手快

- **WHEN** 生存模式玩家分别空手、拿铁斧挖 oak_window2
- **THEN** 拿铁斧挖完用的刻数比空手少

#### Scenario: 镐子也算合适工具

- **WHEN** 生存模式玩家分别空手、拿铁镐挖 oak_window2
- **THEN** 拿铁镐挖完用的刻数比空手少

#### Scenario: 空手挖马赛克玻璃掉自身

- **WHEN** 生存模式玩家空手挖掉 white_mosaic_glass
- **THEN** 掉出 1 个 `mcwwindows:white_mosaic_glass`

#### Scenario: 炸掉也掉

- **WHEN** TNT 炸掉 (0,64,0) 的 oak_window2
- **THEN** 掉出 1 个 `mcwwindows:oak_window2`

### Requirement: 不能当燃料（照 26.3 原样）

照 26.3 原样：NeoForge 26.3 不再调用模组的 `getBurnTime`，窗户的物品 SHALL NOT 能当燃料。

#### Scenario: 放进熔炉燃料格

- **WHEN** 熔炉的原料格放 1 个铁矿石，燃料格放 1 个 `mcwwindows:oak_window2`
- **THEN** 过 200 刻熔炉没有点着，燃料格还是 1 个 oak_window2
