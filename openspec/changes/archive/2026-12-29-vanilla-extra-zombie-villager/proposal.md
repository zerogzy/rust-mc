# 原版扩展模组：僵尸村民

## 为什么

原版里和僵尸一起刷，每个群系的怪物名单都有它。引擎不认识，刷不出来。

## 改什么

- `vanilla_extra` 加僵尸村民，照 26.3：打起来和僵尸一样，长着村民的脸，衣服照生成的群系，职业随便抽，有自己的声音和掉落。
- 僵尸村民自己的模型、盔甲、一层层的衣服（`VillagerProfessionLayer`）。
- 模组接口：`GoalCtx::biome_is`。

## 不做

见 `debt.md`，最要紧的是治不好：引擎没有村民可变。

## 影响

- 能力：新增 `vanilla-extra-zombie-villager`；`vanilla-extra` 里不认识的生物从 34 种减到 33 种。
- 代码：`mods/vanilla_extra`、`crates/sim`。
- 联机：包不变。存档：多一种生物，旧存档照读。
