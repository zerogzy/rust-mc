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
| | 视野收窄 | mod `drawing_narrows_the_view`，client `the_drawing_client_knows_it` |
| | 别人看得见、骷髅的弓 | client `drawn_bows_show_on_others`；两臂举弓看下面的截图 |

规格之外多测的：打别的玩家、规则 `pvp` 关着打不伤（mod `hits_other_players`，sim `world_rules_table`）。

## 源码对照

对过 26.3 的 `BowItem.use`、`releaseUsing`、`Player.getProjectile`、`ProjectileWeaponItem.shoot`、`AbstractArrow.tryPickup`、`playerTouch`、`FirstPersonHandsAndItemsRenderer` 的 `BOW`、`HumanoidModel` 的 `BOW_AND_ARROW`。对不上的写在 `debt.md`。

原来打算记进 `debt.md` 的「骷髅、别人的弓不跟着拉」一眼就看得出，补上了。看连拍时发现拉弓视野不收窄，也补上了。

## 截图

CI 编的 release 客户端，默认选项，`--preset 上次`。单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。
第一遍拍的是 `4e7d36006`，看出两处不对：拉弓视野不收窄（预测的那份没抄回「在拉弓」），`/item` 给生物戴的头盔看不见。修好后在 `d6ce5dac5` 上把下面全部重拍；细看的是拉弓、骷髅、射中三段，其余几段的代码没变，以第一遍看的为准。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 第一人称拉弓 | 13 | 弓举到眼前，弦分三段往后拉，箭跟着；视野收窄：远处的东西离准星从 129 像素到 157 像素，1.22 倍，正好是 0.85 倍视角 |
| 箭飞出去 | 8 | 沿弧线飞，扎进地里不动 |
| 第三人称背面、正面 | 8、8 | 两臂举平，头对着准星 |
| 射中僵尸（白天，戴皮帽） | 10 | 箭到了才变红、往后退，箭数减一，弓的耐久条出来 |
| 捡箭 | 10 | 走近了箭飞过来，15 变 16 |
| 别人拉弓的侧面、正面（只有服务器） | 14、8 | 看得见他拉、松手以后放下 |
| 骷髅射箭（戴铁头盔） | 16 | 看见人才举弓，腿在走，身子对着人，箭到了掉 3 点血、镜头歪一下 |

## 变异检查

去掉 `predict/blocks.rs` 里抄回 `drawing_bow` 的那一处，`the_drawing_client_knows_it` 失败；恢复后通过。

## 全局量名单

画别人、骷髅手里的弓要知道他拉了多久，经 `gui::held_by` 放在本线程的 `HOLDER` 里，画完这一样就还原。它符合 `global_state` 名单里「本线程一次调用里用，不带到下一次」那一类，照规矩登记进去。
