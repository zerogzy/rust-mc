# 提案：better-animal-models-mod

## Why

用户 2026-12-26 定：不是原版 26.3 的东西搬出底层，做成模组。上一个变更 vanilla-animal-models 让默认的游戏画原版动物，但 Better Animal Models 的模型、贴图、动作还编在引擎里，只是不启用。

## What Changes

- 新模组 `mods/betteranimalmodels`：牛、猪、羊、鸡、狼、狐狸、猫的模型、贴图、动作搬进去，走 `modapi::client::entity` 的渲染器接口；默认不装，写进 `--mods` 才有。
- 引擎不再有这七种的 Better Animal Models 画法，一直登记原版的渲染器，模组登记的盖掉它。`betteranimalmodels` 从 `world::old` 去掉。
- 模型和姿势由 `tools/生物导出/导出.py` 从同一份 Java 来源生成成 `data/models.txt`；引擎的 `mobs.bin`、`mobs.png` 只剩 Better Animals Plus 和农夫琐事2 的。
- 鸡笼界面里的鸡用这时的渲染器画：默认是原版的鸡。
- 每层的零件上限从 39 个放到 255 个：这几个模型有 37～47 个零件，原版没有上限。
- 照原件改正两处：剪了毛的羊连羊毛零件一起不画；低头吃草是一下子低下去的，不是慢慢低。

## Capabilities

### New Capabilities

- `better-animal-models`：装上 Better Animal Models 时，七种动物换成它的模型。

### Modified Capabilities

- `entity-rendering`：零件上限放宽；「没有模组登记时原有生物的画法不变」说的是引擎内置的那份模型表，现在原版动物也走登记，换成「模组登记的不影响别的生物」。
- `vanilla-animal-models`：去掉「装上 Better Animal Models」，搬到 `better-animal-models`。

## Impact

`mods/betteranimalmodels`（新）、`crates/client/src/{mobs,modmobs,vanilla_mobs,packswap}.rs`、`crates/client/data/mobs.{bin,png}`、`crates/modapi`（`rgb`、`dye_color`、`mob_flag`、`Mat4`、`Vec3`）、`crates/modlist`、`crates/world/src/old.rs`、`tools/生物导出/导出.py`。存档不变。
