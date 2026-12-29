# 原版扩展模组：水里的生物

## 为什么

原版的海、河里有鱼和鱿鱼，引擎的水里什么都没有。群系名单里它们占的种类最多。

## 改什么

- `vanilla_extra` 加鳕鱼、鲑鱼、热带鱼、河豚、鱿鱼、发光鱿鱼，照 26.3：游泳、成群、河豚鼓起来扎人、鱿鱼喷墨、离了水憋死、生成规则、样子。
- 引擎加水里的寻路和移动（`WaterBoundPathNavigation`、自己写 `travel` 和移动控制），水里的生物按自己的分类和一群几只生成。
- 模组接口：实体类的 `water_bound`、`move_control`、`travel`、`max_spawn_cluster`、`not_leashable`、`cube_mob`；渲染器的 `model_tint`、`block_light_level`；`SpawnCtx::sea_level`。

## 不做

见 `debt.md`，最要紧的是鱼桶。

## 影响

- 能力：新增 `vanilla-extra-water-mobs`；`vanilla-extra` 里不认识的生物从 33 种减到 27 种。
- 代码：`mods/vanilla_extra`、`crates/sim`、`crates/world`、`crates/modapi`、`crates/client`。
- 联机：包的格式不变。存档：多几种生物，旧存档照读。
