# 设计

## D1 什么时候定衣服和职业

原版一造出来就抽职业，`finalizeSpawn` 里照群系定衣服。引擎的 `finalize_spawn` 看不到世界，所以只记下「等着定」，第一刻由实体类的 `tick` 照脚下的群系定；没走 `finalizeSpawn` 的（带 NBT 的 `/summon`）穿平原的，和原版一样。职业也在第一刻抽。

## D2 字段

和僵尸共用 `ZombieData`，多一个 `villager`，这样僵尸那边的生成、打人、叫增援原样能用。存盘的键照原版：`VillagerData`（`type`、`profession`、`level`）、`VillagerDataFinalized`。

## D3 帽子

原版从贴图的 `.mcmeta` 里读职业的帽子盖住多少。26.3 的 jar 里只有六种职业写了，各地的衣服都没写，写成一张表。
