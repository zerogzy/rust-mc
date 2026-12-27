# 设计：farmers-dislikes-mod

## Context

- 方块、物品、菜单、界面、附件、方块实体的模组接口都有了，照 `effortless`、`betteranimalsplus` 的写法搬。
- 难的是动物：`mob/farm.rs`、`mob/pest.rs` 一千四百行，是 `Mobs` 的方法，插在 `brain.rs` 的 `think` 中间，状态分两处：每只的 `Mob::care`，整个世界的 `Mobs::{pails, crumbs, homes, stores, cages, raided, scarers, crows}`。
- 原模组用 mixin 往原版的 Goal 里插。引擎的农场动物不跑 Goal，没有可插的地方。

## Goals / Non-Goals

- 目标：引擎里不留农夫琐事2 的代码、数据和开关；装上时玩起来和搬之前一样。
- 不做：不把农场动物改成跑 Goal；不补没移植的部分。

## Decisions

### D1 给原有动物加行为：`AnimalExt`

`Registrar::animal_ext(fn() -> Box<dyn AnimalExt>)`，每局世界建一份，状态放在它自己里面。引擎在固定的时机调它，拿到的 `Herd` 包着 `&mut Mobs` 和只读的世界，走路、找路、转头、叫、掉东西用的是引擎自带行为的那一套方法：

| 时机 | 引擎里的位置 | 农夫琐事2 用来 |
|---|---|---|
| `survey` | 每刻开头，拿得到只读的 `Level` 和掉落物 | 记下地上能吃的、附近的箱子、蜂箱 |
| `level_tick` | 每刻开头，动物走之前 | 老鼠出没、夜袭、打鸣、收拢羊群 |
| `tick` | 每只每刻 | 吃东西动作的倒计时、鸡下蛋 |
| `think(Start)` | 长大之后，别的都没开始 | 饿、掉膘、拉、拱松露 |
| `think(Fight)` | 醒来之后，逃跑之前 | 牛发火 |
| `think(Herd)` | 求偶之后 | 牧羊犬 |
| `think(Idle)` | 跟着大的之后，闲逛之前 | 找饲料、找窝、狐狸偷蛋 |
| `wary` | 判断怕不怕人 | 认生的躲多远 |
| `interact` | 牵绳之后，引擎的喂食之前 | 喂、挤奶、装笼子 |
| `born`、`grazed`、`bit`、`killed`、`hurt`、`lay`、`hatches` | 生下来、吃完草、咬人、打死、挨打、鸡到时候下蛋、扔的蛋落地 | 认人和一窝几只、长毛、牧羊犬护羊、蛋摆在地上、扔蛋不出鸡 |
| `hive`、`came_home`、`flower`、`pollinated` | 蜂巢轮到干活、蜜蜂回巢、挑花、采完 | 喂食器和糖浆、一朵花的蜜采光要等 |

没有模组登记时一个空表的判断，不多花时间。每只动物自己的账放附件，存档跟着附件走。

另一种做法是把 `think` 拆成一串可以插队的步骤，像 Goal 那样按优先级排：以后更通用，但原版动物的行为要整个重写重测，这次不做。

### D2 老鼠、麻雀、稻草人是模组的实体类型

三种用 `EntityClass::wild` 登记，`AnimalExt::think(Start)` 返回 true 时引擎后面的都不走，整个行为归模组。牛肚子下的桶也是一种实体（`milk_pail`），走生物的同步，联机不用单独的包。麻雀要飞，用引擎蜜蜂的那套飞法（`flag::FLY`）。

### D3 地上能吃的、附近的箱子

现在是 `game` 每隔几刻往 `Mobs` 里填。改成 `survey` 时模组自己隔几刻看一次 `Level` 里的方块实体和掉落物。吃掉地上的用 `Herd::eat_item`，翻箱子、改方块用 `Herd::edit` 交出去，和别的模组改世界一样。

### D4 方块、庄稼、桶

- 方块走 `BlockBehaviour`、`BlockEntityType`、`MenuType`，外形、掉落、配方、贴图在模组目录里。
- 骨粉不催到头、熟肥：`BonemealEvent`；长杂草：耕地随机刻的事件；收获多给：现有的 `BlockBroken`。
- 往地上放原版的桶、鸡蛋：现有的 `UseItemOn`，取消掉原来的。
- 堆肥桶出熟肥：`ComposterExtract`。饲料槽照原模组每 8 刻自己醒一次，从旁边的漏斗拿。

### D5 提示和说明

聊天栏提示（`Event::Note`、`Event::Tip`）去掉，模组用 `Cmd::Overlay`（显示在快捷栏上方）；"第一次"的提示记在玩家附件里。物品说明走 `ItemTooltip`，头顶的饥饿值走 `RenderLevelStage` 和 `SubmitCustomGeometry`。

## Risks / Trade-offs

- `AnimalExt` 的时机是照这一个模组的需要定的，别的模组用时可能不够 → 接口文档写明每个时机在哪，缺了再加。
- 调用时要把世界换成 `dyn View`，装着模组时动物想事情会慢一点 → 只在登记了的时候走。
- 屠宰工艺也给牛加行为，还在引擎里 → 不动，搬它的时候用同一个接口。
