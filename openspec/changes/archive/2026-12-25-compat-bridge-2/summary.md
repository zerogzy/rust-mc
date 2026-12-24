# compat-bridge-2 收尾说明

## 做了什么

走兼容桥的 NeoForge 26.3 模组 jar 现在能：监听事件（`NeoForge.EVENT_BUS` 和模组总线）；用 `Item` 子类重写的吃完、使用、右键方块和生物、提示文字；读 `ModConfigSpec` 配置。Spooky Foods 的原 jar 走桥，和移植版逐项一致。

`--mods` 里没写的移植模组，它的 jar 现在交给桥跑；不带 `--mods` 时和以前一样用移植版。

没做的：方块实体和菜单（家具 jar 缺 194 条，还带 Java 写的界面和实体）。其余欠账见 `debt.md`。

## 全量测试

- 提交 `ef25e21`：CI 运行 51649660672（release 编译、测试）通过；本机 `test.ps1 -Local` 219 过、0 失败。
- 没跑跑分，没跑展示清单。

## 视图

在 worktree 根目录跑，都不用环境变量和额外的特性。编译时要有 JDK 25（`run/java-home.txt`），否则编出来的客户端不带桥的 Java 那一半。公共参数：

```
target\release\client.exe --offscreen --preset 上次 --no-minimap --ui-test <视图> --out <png>
```

退出码 0、日志里"出错 0 处"算过。

| 视图 | 另加的参数 | `run/mods/` 里要的 jar | 看什么 |
|---|---|---|---|
| `bridge-play:eat`（新） | `--mods incontrol,mcwwindows,mcwfurnitures,appleskin,mousetweaks,waddles,carryon`（不能写 `ls_spooky_foods`） | `ls_spooky_foods-1.0.3-neoforge-26.3.jar`，加上面几个移植模组的 jar | 两样食物各剩 2 个，日志里饥饿值 13，右上角有抗火图标，手里是岩浆曲奇 |
| `bridge:show` | 无 | `mcw-trapdoors-1.1.5-mc26.3neoforge.jar`、`mcw-paths-1.1.1-mc26.3neoforge.jar` | 第一步的视图，本变更没改 |
| `bridge-play:trapdoor`、`bridge-play:path` | 无 | 同上 | 第一步的视图，本变更没改，没重跑 |

`bridge-play:eat` 的截图里三处看着像毛病、其实不是：

- 血有时只剩 4 颗半：灰烬苹果有三成概率给 7 秒中毒 II，扣 11 点。
- 饥饿条显示 8 格：AppleSkin 在预览手里的曲奇能补多少。
- 上下黑边：预设里开着 `cinematic`。
