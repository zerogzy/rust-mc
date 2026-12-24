# mod-effects-particles

## Why

模组现在只能用引擎写死的那几十种状态效果，不能注册自己的；粒子也只有引擎写死的种类，命令放不了。处理器的命令里还缺延后执行、生成生物、爆炸、冻结，Spooky Foods 吃完后的这些分支因此没有移植。这是冲刺第二波的一项（`docs/冲刺.md`「第二波」的 `mod-effects-particles`）。

## What Changes

- 模组能注册状态效果（照 26.3 `MobEffect`）：类别、颜色、每刻回调、加上时的回调；图标和名字从模组 jar 读。
- 命令能给玩家和生物加效果、去效果，加的时候能关掉粒子、关掉图标（照 `MobEffectInstance` 的 `visible`、`showIcon`）。生物身上的效果随存档。
- 引擎补上原版的虚弱效果。
- 模组能注册粒子类型和它在客户端的样子（照 `ParticleType`、`RegisterParticleProvidersEvent`），定义文件和贴图从 jar 读；命令能放模组的粒子和原版的粒子。
- 新命令：延后若干刻执行、生成生物、爆炸、设冻结刻数。
- 试点 Spooky Foods：把吃完后没移植的分支照 jar 补上（点燃、延后的抗火、冻结、虚弱、爆炸、音爆粒子、生成生物）。

不做药水（`docs/总纲/内容取舍.md`）。其余没点名的见 design.md 的 Non-Goals。

## Capabilities

### New Capabilities

- `mod-effects`：状态效果的注册、加和去、每刻回调、开关、存档；延后执行、生成生物、爆炸、冻结四个命令；Spooky Foods 吃完后的其余分支。
- `mod-particles`：粒子类型的注册、定义和贴图的读取、客户端的样子、放粒子的命令。

### Modified Capabilities

没有。`docs/冲刺.md` 例外第 6 条不改已有能力的规格。`ls-spooky-foods` 的「吃完得到的药水效果」里有一句“药水效果以外的分支没有移植”，本变更以后不再成立；那条需求的场景都还成立（效果照字节码）。那句话等冲刺结束后再改，记进 `debt.md`。

## Impact

- `crates/sim`：新文件 `effect.rs`、`particle.rs`；`vitals.rs`（效果编号、开关、虚弱）、`mob/`（生物的效果、生成）、`hooks/mod.rs`（命令）、`level.rs`（延后队列、粒子事件）。
- `crates/client`：新文件 `particles.rs`（粒子的模拟和画法）、`play_effects.rs`（试玩视图）；`camera.rs`、`hooks.rs`、`fx.rs`、`gui/vitals.rs`、`save.rs`、`main.rs` 加必要的几行。
- `crates/modapi`、`crates/modtest`：导出、测试模组的内容。
- `mods/ls_spooky_foods`：吃完后的分支。
- 存档：玩家和生物的记录各多一个可以不写的字段，旧存档照常能读。
