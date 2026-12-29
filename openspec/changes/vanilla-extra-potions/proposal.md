# 药水：物品、内容和喝

## 为什么

原版扩展模组还没有药水。用户 2026-12-30：原版扩展模组把村民、村庄的所有功能做了，交易要用的附魔、药水、地图、旗帜「村民那套一起做了」。药水分四个变更做，这是第一个：先有药水这样东西，能拿、能喝、能存、能发给客户端，村民的药箭交易也要靠它。

## 改什么

- 引擎认得药水：模组登记药水（名字、带哪些效果），物品上的 `minecraft:potion_contents` 读成药水内容，算颜色、名字、提示文字；照 26.3 `Potion`、`PotionContents`。
- 引擎有瞬时效果（`MobEffect.isInstantaneous`、`applyInstantaneousEffect`），`/effect`、喝药水当场生效；亡灵的治疗和伤害反过来。
- 原版扩展模组：46 种药水、药水 / 喷溅药水 / 滞留药水 / 药箭四种物品，底层缺的六种效果，喝药水，玻璃瓶从水和炼药锅装水、水瓶倒回炼药锅、水瓶浇土变泥。
- `/give` 写的药水内容统一成一种写法，同一种药水能叠到一起、比得出来；战利品函数 `set_potion`、`set_random_potion` 起作用。
- 模组接口：物品按内容起名字、创造模式物品栏里一种物品摆好几样。

## 不做

- 扔喷溅药水、滞留药水和药水云：变更 vanilla-extra-thrown-potions。
- 酿造台和材料：变更 vanilla-extra-brewing。
- 药箭射出去的效果、合成药箭：变更 vanilla-extra-tipped-arrows。
- 蓄风、编织、渗浆、寄生这四种效果死的时候、挨打的时候的反应：和生物身上的效果一起，在 vanilla-extra-thrown-potions。

## 影响

- 能力：新增 `potion-contents`、`vanilla-extra-potions`。
- 代码：`crates/sim`（效果、组件、物品行为、炼药锅、战利品）、`crates/game`、`crates/client`（名字、创造物品栏）、`crates/modapi`、`mods/vanilla_extra`；用农夫琐事 2 水瓶的三个模组也认原版的水瓶。
- 联机：组件和效果早就同步，包不变。
- 存档：格式不变。没装原版扩展模组时，行为和以前一样。
