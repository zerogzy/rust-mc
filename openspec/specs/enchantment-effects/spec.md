# enchantment-effects Specification

## Purpose

附在武器、工具、盔甲上的附魔起什么作用。数值从附魔的 json 来，算法照原版 26.3 的 `EnchantmentHelper`。

## Requirements

### Requirement: 武器的附魔

玩家和生物拿着附了魔的武器打中时，SHALL 照 26.3 `Player.attack`、`Mob.doHurtTarget` 加伤害、击退和打中以后的效果。附魔加的伤害 SHALL 乘蓄力，不乘暴击。效果 SHALL 由附魔 json 的 `effects` 决定，不看附魔的名字。

#### Scenario: 锋利

- **WHEN** 满蓄力用锋利 V 的钻石剑打没有护甲的牛
- **THEN** 伤害是 10；暴击时是 13.5

#### Scenario: 只对某类生物

- **WHEN** 满蓄力用亡灵杀手 V 的钻石剑，分别打僵尸和牛
- **THEN** 减护甲之前的伤害，僵尸是 19.5，牛是 7

#### Scenario: 击退

- **WHEN** 站着不动，用击退 II 的剑和没附魔的剑各打一头牛
- **THEN** 击退 II 的那头沿玩家的朝向退得更远，多出来的速度和 26.3 的公式一样

#### Scenario: 火焰附加

- **WHEN** 用火焰附加 II 的剑打中牛
- **THEN** 牛着火 8 秒

#### Scenario: 横扫之刃

- **WHEN** 满蓄力用横扫之刃 III 的钻石剑横扫，旁边还有一头牛
- **THEN** 旁边那头受 6.25 点伤害；没附魔时是 1 点

#### Scenario: 节肢杀手的缓慢

- **WHEN** 用节肢杀手打中蜘蛛
- **THEN** 蜘蛛得到缓慢 IV，时长在 26.3 的范围里；打中牛没有

#### Scenario: 数据包改了数值

- **WHEN** 数据包把锋利的 `minecraft:damage` 改成每级加 10，打开世界后用锋利 I 打牛
- **THEN** 伤害按数据包的数值算

### Requirement: 盔甲的附魔

挨打的伤害减过护甲和抗性提升以后，SHALL 再按身上全部附魔的保护点数减：加起来夹在 0 到 20，每点减 4%。每种保护 SHALL 只对它管的伤害起作用。玩家和生物 SHALL 一样算。

#### Scenario: 四件保护

- **WHEN** 四件保护 IV、护甲值为 0 的玩家受 10 点生物的伤害
- **THEN** 掉 3.6 点血

#### Scenario: 管不着的伤害

- **WHEN** 穿着火焰保护 IV 的玩家摔落，再被火烧
- **THEN** 摔落的伤害不减，火的伤害减

#### Scenario: 摔落缓冲

- **WHEN** 穿着摔落缓冲 IV 的靴子受 10 点摔落伤害
- **THEN** 掉 5.2 点血

#### Scenario: 荆棘

- **WHEN** 随机数固定成会触发，僵尸打穿着荆棘 III 胸甲的玩家
- **THEN** 僵尸受 1 到 5 点 `minecraft:thorns` 伤害，胸甲多掉 2 点耐久；两边都穿荆棘时也只反一次

### Requirement: 掉耐久

玩家挨打 SHALL 让穿着的盔甲每件掉 `max(1, 伤害/4)` 取整的耐久，伤害用减护甲之前的；不减护甲的伤害 SHALL 不掉。人形的生物照原版不磨盔甲。落下的铁砧砸到戴头盔的玩家时，SHALL 先按整下伤害多磨一次头盔，伤害再剩 75%。耐久附魔 SHALL 照 26.3 逐点决定掉不掉。创造模式 SHALL 不掉。

#### Scenario: 盔甲磨损

- **WHEN** 穿着四件铁甲的生存玩家受 10 点生物的伤害
- **THEN** 每件掉 2 点耐久；受 3 点时每件掉 1 点；挨饿掉血时不掉

#### Scenario: 穿坏了

- **WHEN** 只剩 1 点耐久的头盔又掉 1 点
- **THEN** 头盔没了，放 `entity.item.break`，护甲值跟着少

#### Scenario: 耐久附魔

- **WHEN** 固定种子，耐久 III 的镐挖 1000 个石头，耐久 III 的胸甲挨 1000 次打
- **THEN** 镐掉的耐久约是没附魔的 25%，胸甲约是 70%，误差在抽样的范围里

### Requirement: 装备的属性

装备上的附魔带的属性 SHALL 在穿上、拿起时加，脱下、放下时去掉，不存进存档。只换了附魔、物品没换时 SHALL 也跟着变。联机的客户端 SHALL 照服务端给的属性预测移动和挖掘。

#### Scenario: 效率

- **WHEN** 用效率 V 的钻石镐挖石头
- **THEN** 挖掘速度比没附魔的多 26；用它挖不归镐管的方块不变快

#### Scenario: 脚上和头上的

- **WHEN** 分别穿深海探索者 III、迅捷潜行 III、水下呼吸 III、水下速掘
- **THEN** `water_movement_efficiency`、`sneaking_speed`、`oxygen_bonus`、`submerged_mining_speed` 的值和 26.3 一样，脱下后变回去

#### Scenario: 只换了附魔

- **WHEN** 手里没附魔的钻石镐用命令附上效率 V
- **THEN** 下一刻挖掘速度就变

#### Scenario: 联机挖方块

- **WHEN** 专用服务器上的客户端用效率 V 的镐挖石头
- **THEN** 服务端不拒绝，方块不闪回来

### Requirement: 踩着方块的附魔

灵魂疾行和冰霜行者 SHALL 在脚下的方块变了时照 26.3 `EnchantmentHelper.runLocationChangedEffects` 算；条件不成立以后 SHALL 把加的属性去掉。

#### Scenario: 灵魂疾行

- **WHEN** 穿着灵魂疾行 III 从石头走上灵魂沙，再走回石头
- **THEN** 灵魂沙上的速度和 26.3 一样，不再被拖慢；回到石头上变回平常的速度

#### Scenario: 冰霜行者

- **WHEN** 穿着冰霜行者 II 走到水边、站在地上
- **THEN** 半径 4 以内、上面是空气的静止水面结成霜冰，过一会儿化掉；有生物站着的那格不结

#### Scenario: 踩着烫的

- **WHEN** 穿着冰霜行者的靴子受 `minecraft:hot_floor` 伤害，再受 `minecraft:lava` 伤害
- **THEN** 前一种不受伤，后一种照样受伤

### Requirement: 诅咒

绑定诅咒的盔甲 SHALL 不能从盔甲格拿下来，也不能被右键穿上的换掉，创造模式除外。消失诅咒的物品 SHALL 在玩家死亡时消失，不掉出来。

#### Scenario: 脱不下来

- **WHEN** 生存玩家点、按 Shift 点、按数字键、右键另一件，想换掉绑定诅咒的头盔
- **THEN** 头盔都还在头上；创造模式拿得下来

#### Scenario: 死了就没有

- **WHEN** 生存玩家带着消失诅咒的剑和普通的剑死亡
- **THEN** 只掉普通的剑；开着死亡不掉落时两把都留着
