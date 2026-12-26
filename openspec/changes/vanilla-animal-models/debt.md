# 留下的

- 牛、猪、鸡的寒带和暖带变种、狼的群系变种没有，都画温带的。
- 坐下、躺下是一下子到位，没有原版的过渡；狐狸歪头、扑、栽进雪里，狼甩水没有。
- 狼的项圈受伤时跟着变红，原版不变红。
- 猪的鞍仍在 `things.rs` 里画，没和原版的位置逐个核对。
- Better Animal Models 的模型和贴图还编在程序里（`crates/client/data/mobs.bin`、`mobs.png`），搬成 `mods/betteranimalmodels` 时才真正拿走。
- 农夫琐事2 的鸡笼界面里画的鸡一直是 Better Animal Models 的模型。
- 没跑端到端和跑分。
- `packs:swap` 视图按玩家脚下固定偏移摆墙和牛，出生点有树就验不了牛的颜色；跑它要带 `--world-preset minecraft:flat`。原版地形上有一遍换回来时镜头歪了几度，原因没查到。
