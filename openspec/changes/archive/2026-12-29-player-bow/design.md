# 设计

## D1 射箭走 `Cmd::edit_mobs`

松手时 `ItemBehaviour::release_using` 交出一条 `Cmd::edit_mobs`，里面同时拿得到物品栏、玩家、生物和世界：找箭、扣箭、射出去、弓掉耐久、放声音在一步里做完。客户端不预测射箭，箭等服务端发来，和扔鸡蛋一样。

## D2 找箭

次序写在 `PlayerItems::projectile`，拉弓时（`ItemUse::projectile`）和松手时问同一个函数。拉弓时要看物品栏，`mod_item_use_with` 多带一份；原来的 `mod_item_use` 不变，兼容桥不用改。原版按标签 `#arrows` 找，引擎只有一种箭，按名字找。

## D3 谁射的

`Arrow::owner` 可以是玩家的编号。打中生物时 `by` 是玩家，和近战一样算；伤害原因是新的 `Cause::PlayerArrow`：名字、耗饥饿和怪物的箭一样，不随难度变（原版 `arrow` 是 `when_caused_by_living_non_player`）。打中玩家的放进 `MobEvents::duel`，`Game` 照近战那条路（`rivals.rs`）扣血、写死亡消息；规则 `pvp` 抄进 `ForMobs`，关着时箭弹开。

## D4 捡箭

`Mobs::pick_arrows` 在每个人捡掉落物的那一步里调，范围和捡掉落物一样（`Player.aiStep` 用同一个范围）。箭立刻没了；原版还有东西飞向人的动画，引擎捡起箭时没有（debt.md）。

## D5 样子

贴图用 `ItemModel::look_using`，第一人称用 `on_render_hand`，第三人称用 `on_humanoid_setup_anim`，都是现成的接口。

骷髅和别的玩家拉了几刻不发给客户端，客户端看到「在用」的标志后自己数（原版 `LivingEntity.updatingUsingItem` 也是客户端自己数）。物品的模型按 `gui::using` 选，画别的活物手里的东西时由 `gui::held_by` 换成它的刻数。
