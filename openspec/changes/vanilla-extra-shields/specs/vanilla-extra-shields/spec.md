## ADDED Requirements

### Requirement: 物品冷却

引擎 SHALL 照 26.3 `ItemCooldowns` 给每个玩家按组记冷却，组默认是物品 id，组件 `use_cooldown.cooldown_group` 写了就照它。冷却中的物品 SHALL 不能用，两只手都一样；快捷栏和界面的格子上 SHALL 盖着按剩余比例变矮的白色。冷却不存档。

#### Scenario: 冷却中用不了

- **WHEN** 给玩家的盾牌加 100 刻冷却，主手和副手各拿一面，按住右键
- **THEN** 第 1 到第 99 刻都举不起来，第 100 刻起能举

#### Scenario: 只告诉本人

- **WHEN** 专用服务器上两个人，其中一个的盾牌开始冷却，100 刻后结束
- **THEN** 他收到两个 `cooldown` 包（时长 100 和 0），另一个人一个都收不到

#### Scenario: 换一格不清冷却

- **WHEN** 冷却中把盾牌丢掉再捡起来，或者换成另一面盾牌
- **THEN** 还在冷却

### Requirement: 盾牌物品

装着 `vanilla_extra` 时 SHALL 有 `minecraft:shield`：耐久 336，只叠 1 个，配方和修理材料照官方 jar。带 `base_color` 的 SHALL 按底色叫名字，提示框列出图案。按右键 SHALL 不会把它换到副手的格子里；在物品栏里 Shift 点它 SHALL 放到空着的副手，换到副手时 SHALL 响 `item.armor.equip_generic`。对着盔甲架按右键 SHALL 不举；对着别的玩家、对右键没反应的生物按，SHALL 和对着空处一样举，自己这边不等服务端。创造模式的战斗用品页里 SHALL 排在武器和盔甲之间。

#### Scenario: 合成和修理

- **WHEN** 按官方的 `shield` 配方摆 6 块木板和 1 个铁锭；另把掉了耐久的盾牌和木板放进铁砧
- **THEN** 合成一面盾牌；铁砧能修

#### Scenario: 名字

- **WHEN** 一面盾牌带 `base_color: red`，另一面没有
- **THEN** 名字的键分别是 `item.minecraft.shield.red` 和 `item.minecraft.shield`

#### Scenario: 对着人和生物举

- **WHEN** 联机时手里拿着盾牌，准星分别对着另一个玩家、一只僵尸，按住右键
- **THEN** 自己这边当场举起来，手不挥；服务端收到以后也举着

### Requirement: 给盾牌装饰

一面旗帜和一面没有图案的盾牌 SHALL 合成带这面旗的图案和底色的盾牌，盾牌原来的耐久、名字、附魔都留着，旗帜用掉。

#### Scenario: 装饰

- **WHEN** 掉了 10 点耐久、叫"门"的盾牌，和带两层图案的红旗放在合成格里任意两格
- **THEN** 得到掉了 10 点耐久、叫"门"的盾牌，`base_color` 是红色，图案是那两层

#### Scenario: 没有图案的旗帜也行

- **WHEN** 用一面没有图案的蓝旗
- **THEN** 得到底色是蓝色、没有图案层的盾牌

#### Scenario: 摆错了不成

- **WHEN** 盾牌已经有图案层，或者放了两面旗帜、两面盾牌、多了别的东西
- **THEN** 没有产物

### Requirement: 举盾挡伤害

按住右键举着带 `blocks_attacks` 的物品，过了它的延迟（盾牌 5 刻）以后，SHALL 照 26.3 `LivingEntity.applyItemBlocking` 挡住从头朝向的水平 90 度以内来的伤害。带 `bypasses_shield` 标签的、没有来处的、穿透的箭 SHALL 挡不住。

#### Scenario: 举够 5 刻才挡

- **WHEN** 正面被僵尸打中，盾牌举了 4 刻；另一次举了 5 刻
- **THEN** 第一次照常掉血，第二次不掉血

#### Scenario: 角度

- **WHEN** 伤害来自正前方、正好侧面 90 度、比 90 度再往后 1 度、正后方，头抬着和低着各一遍
- **THEN** 前两个挡住，后两个挡不住，和抬头低头无关

#### Scenario: 挡不住的伤害

- **WHEN** 举着盾牌，正面来的分别是：`bypasses_shield` 里的每一种伤害、没有来处的 `/damage`、穿透的箭
- **THEN** 都照常受伤，盾牌不掉耐久

#### Scenario: 挡得住的伤害

- **WHEN** 正面来的分别是近战、箭、爆炸，伤害的位置在前面
- **THEN** 都不掉血

#### Scenario: 换了东西当场不挡

- **WHEN** 主手举着盾牌，换到别的格或者把两只手的东西对调，同一刻里正面挨了一下
- **THEN** 照常掉血，换到手里的东西和盾牌都不掉耐久

#### Scenario: 没有实体弄炸的爆炸

- **WHEN** 模组不给实体、直接在举着盾牌的玩家面前炸一下
- **THEN** 照常掉血

#### Scenario: 狼不帮忙

- **WHEN** 主人有一只驯服的狼，举着盾牌全挡住了生物的一下
- **THEN** 狼不去咬那只生物；没有盾牌、主人受伤的那次去咬

### Requirement: 挡住以后怎样

全挡住的一下 SHALL 不掉血、不磨盔甲、不击退，算没有打伤，但照原版开始受伤的无敌时间，并放格挡的声音和受伤的声音；无敌时间里再挡住的 SHALL 没有声音。

#### Scenario: 不磨盔甲也不退

- **WHEN** 穿着一身铁甲举盾，正面挨僵尸一下
- **THEN** 血、盔甲的耐久、速度都不变，听到 `item.shield.block` 和玩家受伤的声音各一次

#### Scenario: 无敌时间里再打

- **WHEN** 挡住一下以后 5 刻，又挡住一下；另一次是挡住一下后马上放下盾牌再挨一下
- **THEN** 第二下没有声音，但照样磨盾牌；放下盾牌的那次照常掉全部的血

#### Scenario: 着火的箭

- **WHEN** 举盾挡住一支着火的箭
- **THEN** 人不着火

### Requirement: 盾牌的耐久

挡住的伤害不到 3 点 SHALL 不磨盾牌，3 点和以上磨 `floor(伤害) + 1` 点，附魔的耐久照算，创造模式不磨。磨坏了 SHALL 当场不再挡，并放 `item.shield.break`。

#### Scenario: 磨多少

- **WHEN** 分别挡住 2.9、3、10 点伤害
- **THEN** 磨 0、4、11 点

#### Scenario: 磨坏了

- **WHEN** 只剩 1 点耐久的盾牌挡住 5 点伤害
- **THEN** 这一下没掉血，盾牌没了，下一下照常掉血

### Requirement: 斧头停用盾牌

近战打中举着的盾牌时，攻击者正用着的那件武器有 `weapon.disable_blocking_for_seconds`（斧头是 5）的，SHALL 让盾牌冷却这么多秒、当场放下，并放 `item.shield.break`。玩家和生物拿斧头都一样。

#### Scenario: 斧头

- **WHEN** 玩家用铁斧打中举着的盾牌；另一次用铁剑
- **THEN** 斧头那次不掉血，盾牌放下、冷却 100 刻；剑那次一直举着

#### Scenario: 从背后打

- **WHEN** 用斧头从背后打
- **THEN** 照常掉血，盾牌不冷却

### Requirement: 弹回去的箭

射中举着的盾牌又被全挡住的箭 SHALL 照 26.3 `ProjectileDeflection.REVERSE` 掉头、慢下来，不留在人身上，也不给人箭上的效果。

#### Scenario: 骷髅的箭

- **WHEN** 骷髅的箭从正面射中举着的盾牌
- **THEN** 箭还在，速度是原来的 −0.1 倍（0.5 × 0.2），人没有掉血

#### Scenario: 毒箭

- **WHEN** 剧毒之箭被挡住
- **THEN** 人没有中毒

### Requirement: 盾牌的样子

盾牌 SHALL 照 26.3 的模型和摆法画：没有底色和图案的用没有图案的贴图，有的叠图案。举着时第一人称、第三人称 SHALL 换成 `shield_blocking` 的摆法，第三人称的手臂照 `poseBlockingArm`。

#### Scenario: 画面

- **WHEN** 分别看物品栏里、地上、展示框里、第一人称拿着和举着、第三人称拿着和举着的盾牌，没图案的和有图案的各一遍，左右手各一遍
- **THEN** 和 26.3 的样子逐条对得上

#### Scenario: 联机

- **WHEN** 专用服务器上甲举着有图案的盾牌，乙看着甲
- **THEN** 乙看到举盾的姿势和盾牌上的图案，甲放下以后乙看到放下
