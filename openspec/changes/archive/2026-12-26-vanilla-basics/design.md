# 设计：vanilla-basics

## D1 鞘翅

照 `LivingEntity.updateFallFlyingMovement`、`FireworkRocketEntity.tick`，次序是：附着的火箭各推一次，再算滑翔，乘阻力 (0.99, 0.98, 0.99)，移动一次，按水平速度的变化算撞墙伤害。原来分小步走、靠近没加载处平滑减速（`Player::ease`）都删掉；没加载的那一列照旧挡住人，等加载好再走，原版在客户端也是这样。

参照数由另写的独立脚本照原版公式算出，写进测试，不拿实现自己的输出当参照。

## D2 切模式

- 界面是 `Gui::modes`，和死亡界面、告示牌一样是内置界面，标识 `minecraft:gamemode_switcher`，模组的界面事件照常收到。
- 切换走 `/gamemode` 命令：权限、提示都现成。原版是单独的数据包（`ServerboundChangeGameModePacket`），联机时再换成动作，记在 `debt.md`。
- 上一个模式记在 `Player::previous_mode`，重生后保留，不进存档。
- F3 的松开不管当时谁在用输入都处理（照 `KeyboardHandler`）；按着它用过 F4 就不切帧率显示。
- 末影之眼不在游戏里，旁观那格直接画它的贴图。

## D3 设置

`Options::keys` 的键是枚举，去掉两个以后，旧设置里存过它们就整份读不了、退回默认设置。读的时候跳过认不得的键。

## D4 配方

`rules.py` 去掉顶替表后用同一个 26.3 jar 重新导出，和旧的逐条比过：只少了 17 条，别的内容和次序都没变。
