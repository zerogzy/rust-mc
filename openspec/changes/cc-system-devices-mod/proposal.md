# 系统电脑搬成模组

## Why

系统高级电脑、系统口袋电脑（cc_sable_control 的 `cc_system_devices`，加它底下 CC: Tweaked 的那一部分）不是原版的东西，现在写死在引擎里：红石、存档、界面、拿在手上的画面、声音、联机的包里都有它的分支。用户 2026-12-26 定了搬进 `mods/`，默认不装。

## What Changes

- 新模组 `mods/cc_system_devices`：方块、口袋电脑、终端界面、手上的画面、声音、开着哪台、联机的消息；Lua 核心 `crates/computer` 整个挪到它的 `computer/`，不改。贴图、文字、配方由 `tools/电脑导出/导出.py` 写进模组自己的目录。
- 引擎里拿掉电脑：`tech/cc.rs`、`cc_jobs.rs`、`sync/cc.rs`、`home/cc.rs`、`cc_hand.rs`、包 `ClientboundOpenCc`、动作 `UiAct::Cc`。**BREAKING**：协议 45。
- 模组接口补这几样，名字照 26.3 和 NeoForge，CC 的捆绑线两边都没有，照 CC 自己的名字：
  - 方块：`is_signal_source`、`get_signal`、`get_direct_signal`、`get_bundled_signal`、`get_clone_item_stack`；方块实体 `copies_components`；
  - 客户端：像地图那样拿着的物品（`map_like`），模组自己解出来、边收边放的声音（`ClientActions::stream`）。
- 玩家看得到的变化：不装模组就没有这两样东西，旧存档里的变成空格、空气。装上以后有这几处和以前不一样：
  - 电脑的声音单人和联机都由服务端按块发，不再直接共用内存；
  - 界面开着时走远了、口袋电脑换下去了，由服务端关界面。

## Capabilities

### New Capabilities

- `cc-system-devices`：装上以后的电脑；代替 `net-computers`。
- `mod-map-like-items`：模组让物品像地图那样拿着画。
- `mod-sound-streams`：模组给一段解好的声音，引擎按位置放。
- `mod-block-hooks`：模组方块给红石、捆绑线，掉落和中键拿的那一个。

### Modified Capabilities

- `net-computers`：「CC 电脑」整条搬进 `cc-system-devices`（REMOVED），四个场景名字和意思不变。
- `integrated-server`：「只有权威一侧知道的反馈」里电脑的声音搬走，剩下的改名（REMOVED 加 ADDED）。
- `global-state`：画物品的那一条不再提口袋电脑。

## Impact

`crates/{sim,game,protocol,server,client,modapi,modlist,world,assets}`、`tools/{科技导出,方块导出,电脑导出}`；存档里电脑的文件还在 `<世界>/computercraft`，方块和物品的 id 带上了 `cc_system_devices:`，旧存档里的认不得。
