# 模组按 mods 文件夹装卸

## Why

移植好的模组现在都默认不装，要在命令行写 `--mods` 才有。用户要的是平常的用法：往 mods 文件夹里放一个文件就装上，删掉就没有（用户 2026-12-29 定："有原始jar就用原始jar，没有的就能小文件来开关"）。

## What Changes

- 不带 `--mods` 启动时看模组目录：有移植版的原 jar 在，就装它的移植版；jar 拿走，下次启动就没有。按 jar 里写的 modId 认，不管版本。
- 没有原 jar 的模组用开关文件：空文件 `<id>.rmcmod`。
- 目录是空的，启动就是原版，和现在一样。
- `--mods` 照旧能用，给了就只装它列的，不看目录里有什么。
- 少了依赖照旧不启动，报错写明是哪两个模组、要往目录里补哪个文件。
- 客户端和专用服务器走同一个函数，一起变。

## Capabilities

### Modified Capabilities

- `mod-loading`：不带 `--mods` 时装哪些由模组目录定；少了依赖时的报错。
- `compat-bridge`：目录里有移植版的 jar 不走桥。
- `dedicated-server`：不写 `--mods` 时看 `<目录>/mods`。

## Impact

- 代码：`crates/modload`（挑模组）、`crates/modlist`（jar 的 modId 和移植版 id 的对照）、`crates/modjar`（一个 jar 里的几个模组）、`crates/jvmbridge`。
- 模组目录里本来就放着 jar 的，不带 `--mods` 启动会多出这些模组。
