# 玩家拉弓射箭

## 为什么

原版扩展模组有了弓和箭，但只有骷髅会用，玩家拿着弓右键没反应。用户 2026-12-29：玩家能不能用弓射箭，按照原版的逻辑来，缺接口就开发接口。

## 改什么

- 弓：按住右键拉、松手射，力道、速度、散布、暴击、扣箭、掉耐久都照 26.3 `BowItem`、`ProjectileWeaponItem`。
- 箭：能是玩家射的，伤害、击退算到玩家头上；射出去的能捡回来，照 `AbstractArrow.playerTouch`。
- 画面：拉弓时弓的贴图换三张，第一人称的弓往后拉，第三人称两臂举弓。
- 模组接口（照 NeoForge 的命名）：`ItemUse::projectile`（`Player.getProjectile`）、`Mobs::shoot_arrow_by_player`、`Pickup`（`AbstractArrow.Pickup`）。

## 不做

附魔（力量、冲击、火矢、无限）：引擎还没有附魔。药水箭、光灵箭：引擎没有这两样东西，等后面的批次。弩：不在这个变更里。

## 影响

- 能力：新增 `player-bow`。
- 代码：`mods/vanilla_extra`、`crates/sim`（箭、物品使用）、`crates/game`（捡箭）、`crates/client`。
- 联机：箭早就同步，包不变，协议版本不变。
- 存档：不变。
