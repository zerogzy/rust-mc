# 设计：better-animals-plus-mod

## Context

十二种动物的行为和原版的狼、狐狸、猫共用 `sim/src/mob/brain.rs`，哪种怎样是按种类名写死的。模组类型现在只能跑登记的 Goal。

## Goals / Non-Goals

- 目标：十二种动物的数据、模型、物品全部离开 `crates/`，玩起来和搬之前一样。
- 不做：不逐个移植原模组的 Goal（之前移植时用户就定了"臃肿的就重写"）；不补原模组里别的动物、方块、头颅。

## Decisions

### D1 行为留在引擎，数值由模组给

`brain.rs` 原版的动物也要用，搬不走。按名字写死的判断换成 `Spec` 里的数据（`Tame`、`Hostile`、`Fodder` 和几个开关），模组用 `EntityClass::wild(Wild { spec, prey, loot })` 登记一份，引擎照它走，不跑 Goal。
另一种做法是用现有的 Goal 重写十二种：手感会变，要重测，也没有原模组 jar 对照，不取。

### D2 物品、配方、掉落走模组自己的数据文件

和别的模组一样放在 `data/betteranimalsplus/`，数据包能改。掉落按花色时，`Wild::loot` 回答用哪张表。引擎还不能往原版的食物、材料页加东西，肉和皮毛放模组自己的创造页，刷怪蛋进原版的刷怪蛋页。

### D3 自然生成按气候带

引擎没有群系，五个带里只有寒冷带分得出标签。登记自己的群系修改器类型 `climate_spawns`，`BiomeLookup::band()` 告诉它是哪个带，名单写在 json 里。

### D4 眼睛

`EntityRenderer::eyes_layer` 照原版 `EyesLayer`：同一个姿势换一张贴图全亮再画一遍。郊狼夜里换贴图要知道是不是夜里，渲染状态里没有时间，由行为那边每刻设 `flag::PROWL`。

## Risks / Trade-offs

- 旧存档里的这十二种动物读不出来 → 开发阶段允许，读档写警告。
- `Spec` 多了十几个字段，每种都带一份 → 只有几十种，不影响每刻的开销。
