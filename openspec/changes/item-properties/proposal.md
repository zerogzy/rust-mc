# 登记物品时写防火、附魔值和修理材料

存档格式不变，联机协议不变（不加版本号），没有要用户先定的事。

## Why

26.3 的 `Item.Properties` 有 `fireResistant`、`enchantable`、`repairable`，写出来是 `damage_resistant`、`enchantable`、`repairable` 三个数据组件。引擎的 `ItemProps` 写不了这三样：模组的装备附不上魔、没有材料能修，掉进岩浆一定烧掉。机械动力的铜、纸板、下界合金装备（变更 `create-registry`）等着用。

原版物品的这三个组件早就从官方导出了（`crates/sim/data/vanilla_components.txt`），但有两处规则没看组件，是按物品名字写死的：

- 铁砧的修理材料按名字开头认（`crates/sim/src/anvil.rs` 的 `material`），皮革、锁链盔甲和海龟壳没写进去，所以拿材料修不了。
- 掉落物烧不烧按名字开头是不是 `netherite` 认（`crates/game/src/tick.rs`）。

## What Changes

- `ItemProps` 加 `fire_resistant()`、`enchantable(n)`、`repairable("物品 id" 或 "#标签")`，成为这种物品默认的三个组件。附魔值不是正数、修理的物品没有注册时启动失败。
- 铁砧的修理材料、配方窗口的铁砧页改成看 `repairable` 组件，删掉按名字写死的表。
- 掉落物在火、岩浆、岩浆锅里烧不烧，改成看 `damage_resistant` 组件，删掉按名字的判断。
- 穿着的装备挨打掉不掉耐久，原来只认 `"#minecraft:is_fire"` 这一种写法，改成照 `DamageResistant.isResistantTo` 认标签、单个和一列伤害类型。
- 附魔值不用改规则：战利品表的 `enchant_with_levels`、生物出生装备的附魔已经看组件，模组物品有了默认值就生效。

## 玩家能看出来的变化

- 装着 `vanilla_extra` 时，铁砧上皮革能修皮革盔甲，铁锭能修锁链盔甲，海龟鳞甲能修海龟壳，配方窗口的铁砧页多出这几条。都是照原版补上。
- 用命令给物品加、去掉这三个组件会起作用：加了防火的木棍掉进岩浆不烧，去掉 `repairable` 的铁剑用铁锭修不了。
- 穿着防火的装备踩岩浆块也不掉耐久，原来只有火和岩浆不掉。
- 其余原版物品照旧：工具、铜铁金钻盔甲、盾牌、鞘翅的修理材料和原来一样。引擎里还没有下界合金物品和远古残骸，所以它们没有变化。

## 不做

- 缺口清单的 F1、F3、F4，物品传输，附魔台，铁砧上的附魔书和经验花费。
- 掉落物的生命值，和爆炸、闪电炸掉掉落物：引擎没有这些行为，掉落物碰到火照旧当场消失。
- NeoForge 的 `IItemExtension.canBeHurtBy`、`AnvilUpdateEvent`：属于清单的 E4。
- 兼容桥的 Java 那一边。
- 给已经搬过来的模组的装备补数值：记进 `docs/待办.md`。

## 影响

- 能力：`content-registry`、`item-data` 各加需求，不改现有的需求。
- 代码：`world`（注册）、`sim`（默认组件、铁砧、磨损）、`game`（掉落物）、`client`（配方窗口的铁砧页）、`modtest`（测试物品）、`vanilla_extra`（只加测试、改一行注释）。
- 下游：`create-registry` 合进这个变更以后直接写这三个方法。它的下界合金装备用 `#minecraft:repairs_netherite_armor` 修，里面只有 `minecraft:netherite_ingot`，引擎还没有这个物品：能启动，但要等有了下界合金锭才修得了。
