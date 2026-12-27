# 设计

## D1 GeckoLib 模型

`modapi::client::geo_model`：`r.register_geo_model(id, GeoSource { model, animation, texture })`，三个都是模组自己资源里的路径。`GeoModels::get(id)` 给出 `geo::Model`、`geo::AnimSet`（纯数据，模组自己算骨头），`WorldGraphics::geo_model(id, bones, shown, light)` 画。客户端把登记过的接到 `guns/look.rs` 的 `Look`，用到才读，贴图后台解码。

## D2 护甲

- `ItemProps::armor(ArmorProps { slot, defense, toughness, knockback, sound })`，照 26.3 `ArmorMaterial.humanoidProperties`：能穿进哪格、右键换上、放进盔甲格都看它。`game::gear::guard` 把盔甲格里的加起来。
- WarBorn 的防爆倍率走受伤前事件（`LivingIncomingDamageEvent`，爆炸乘倍率）。防弹、防护等级引擎里本来就没有地方用，只留在提示文字里。爆炸倍率原来在减护甲以后乘；挪到受伤前会改变结果，所以放在扣血前事件里乘，次序还是护甲、倍率、抗性提升，乘法可交换。
- `EquipmentChange`（`LivingEquipmentChangeEvent`）：盔甲格换了另一种东西时触发，带哪一格、原来和现在的。进世界 20 刻以内不出声由模组自己数。
- 画法：`r.register_worn_layer(id, f)`，人和盔甲架都调，给根变换、六个部件的姿势、四个盔甲格、额外格子里露出来的、是不是盔甲架。

## D3 视野和整屏效果

- `ComputeFov`（`ViewportEvent.ComputeFov`）：每帧算视野时触发，能改。
- `r.register_screen_effect(id, wgsl, pick)`：一段整屏计算着色器；`pick` 每帧问开不开、第几种（0 不开）。没有装的不编译。没开内置光影、也没有光影包时照样要跑。

## D4 望远镜

`ItemProps::use_animation(Spyglass)`：按住右键一直举着，走路慢，姿势照原版；松开或换了东西放下。拉近由模组在 `ComputeFov` 里做，举着时的整屏效果由模组在 `pick` 里选。

## D5 开关

O、L 是模组的按键，发模组消息；服务端改头上、背上那件的附带数据第 0 位。客户端先改自己这份，和搬之前一样立刻有反应。
