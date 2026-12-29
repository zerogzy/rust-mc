# 原版扩展模组：尸壳、流浪者、沼骸、焦骸、洞穴蜘蛛

## 为什么

原版扩展模组第一批只有四种怪物。沙漠、雪原、沼泽的夜里在原版刷的是它们的变种，现在这些群系的名单里有它们的名字，引擎却不认识，刷不出来。

## 改什么

- `vanilla_extra` 加五种怪物，照 26.3：尸壳（打中让人饿）、流浪者（箭带缓慢）、沼骸（箭带中毒，能用剪刀剪下蘑菇）、焦骸（箭带虚弱，自己不怕虚弱）、洞穴蜘蛛（打中让人中毒）。
- 一种变成另一种：尸壳泡在水里变僵尸，骷髅陷在细雪里变流浪者。
- 模组接口：`ConversionTracker`、`GoalCtx::convert_to`（`Mob.convertTo`）、`EntityClass::mob_interact`（`Mob.mobInteract`）、`GoalCtx::add_effect_to`、箭带药效（`AbstractArrow` 的药水内容）、`EntityClass::sinks`（没有 `FloatGoal` 的）、`check_surface_monsters_spawn_rules`。

## 不做

见 `debt.md`：骆驼尸壳、药箭、箭的药水粒子。

## 影响

- 能力：新增 `vanilla-extra-variants`；`biome-spawns` 的例外从装上模组后的 42 种减到 37 种。
- 代码：`mods/vanilla_extra`、`crates/sim`、`crates/game`、`crates/modapi`。
- 第一批的僵尸、骷髅在水里改成沉下去，和原版一样（原来往上浮）。
- 联机：包不变。存档：骷髅、僵尸一类多几个字段，旧存档读回来是默认值。
