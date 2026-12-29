# 审查记录：player-bow

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/player_bow.rs`，client 是 `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 拉弓射箭 | 拉满 | mod `full_draw` |
| | 点一下就松 | mod `tap_does_nothing` |
| | 拉到一半 | mod `half_draw` |
| | 换了手里的东西 | mod `switching_slots_cancels` |
| 用哪支箭 | 没有箭 | mod `no_arrows_no_draw` |
| | 副手有箭 | mod `offhand_arrows_go_first` |
| | 创造模式 | mod `creative_needs_no_arrows` |
| 玩家的箭 | 打中僵尸 | mod `hits_a_zombie` |
| | 射死了掉东西 | mod `kills_count_as_the_players` |
| | 朝天上射 | mod `falls_back_on_the_archer` |
| 捡箭 | 捡回来 | mod `picks_the_arrow_up` |
| | 骷髅的箭 | mod `leaves_mob_arrows` |
| | 创造模式射的 | mod `creative_arrows_are_for_creative` |
| | 物品栏满了 | mod `full_inventory_leaves_it` |
| 拉弓的样子 | 三张贴图 | `client/bow.rs` 里的 `frames_change_at_13_and_18` |
| | 视野收窄 | mod `drawing_narrows_the_view` |
| | 别人看得见、骷髅的弓 | client `drawn_bows_show_on_others`；两臂举弓看下面的截图 |

规格之外多测的：打别的玩家、规则 `pvp` 关着打不伤（mod `hits_other_players`，sim `world_rules_table`）。

## 源码对照

对过 26.3 的 `BowItem.use`、`releaseUsing`、`Player.getProjectile`、`ProjectileWeaponItem.shoot`、`AbstractArrow.tryPickup`、`playerTouch`、`FirstPersonHandsAndItemsRenderer` 的 `BOW`、`HumanoidModel` 的 `BOW_AND_ARROW`。对不上的写在 `debt.md`。

原来打算记进 `debt.md` 的「骷髅、别人的弓不跟着拉」一眼就看得出，补上了。看连拍时发现拉弓视野不收窄，也补上了。
