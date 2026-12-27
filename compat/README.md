# 兼容清单

`verified.json` 列出 rust-mc 验证过兼容的文件，启动器的下载页只显示这里有的。字段的意思见规格 `verified-content`。

只收整个能用的文件。只移植了一部分的模组标 `bridge`，整个 jar 走兼容桥，例如 Macaw's Furniture：移植版只有 96 个柜台。

## 加一项

1. 写一个读这个确切文件的本机测试，登记进 `tools/ci/test.ps1`。jar 和光影包不进仓库。
2. 跑 `pwsh tools/compat/entry.ps1 <文件> <类别> <支持方式> <测试源文件> <测试函数>`，把打印出来的一项贴进 `verified.json`。它按文件的 sha512 从 Modrinth 查编号，查不到就报错。
   - 类别：`mod`、`datapack`、`resourcepack`、`shader`。
   - 支持方式：`native` 有 Rust 移植版，贴进去以后还要补上 `"mod"`：它在 `crates/modlist` 里的 id，启动器用它写 `--mods`；`bridge` 走兼容桥（要 Java 25），`data` 只有数据。
3. 跑 `cargo test -p modtest --test scenario -- verified_content::` 和 `cargo test -p modtest --test integration -- jar_verified_files::`。

启动器启动时从 `main` 上取这个文件，取不到时用编译时带的那份。
