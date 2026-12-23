# 全量测试的 cargo test 部分分两半跑（docs/review-and-testing.md「什么时候跑什么」）。用 PowerShell 7（pwsh）跑，在仓库任意目录都行。
#   -Ci     CI 上跑：下面清单以外的全部测试（单元、集成、示例、文档测试），等于 cargo test --workspace 去掉清单里的。
#   -Local  本机跑：只跑清单里的测试。它们要读本机的原版客户端 jar 或 run/mods/ 里的模组 jar，这些 jar 不进仓库，CI 上没有。
# 两半都过，再加上 cargo build --release --workspace 通过，才算全量测试通过。
#
# 清单漏了的后果：要本机 jar 的测试在 CI 上找不到 jar 会直接失败（这类测试一律不静默跳过），CI 变红，把它加进清单。
# 清单里的名字在当前代码里没有时（比如那个测试还在别的分支上）只打印一行提示，照常往下跑。
#
# 两半都只用一条 --workspace 的 cargo 命令编测试：按包分开跑（-p）会合并出不同的依赖特性，编出来的不是同一批程序。

param([switch]$Ci, [switch]$Local)
$ErrorActionPreference = 'Stop'
if ($Ci -eq $Local) { throw '用法：tools/ci/test.ps1 -Ci 或 -Local（二选一）' }

# 整个集成测试文件（crates/<包>/tests/<名字>.rs）。按名字排除，各个包里同名的一起算。
$localTests = @(
    'scenario_mod_resources'  # assets、audio、modjar、modtest、sim、world：原版 jar 和 run/mods/ 里的窗户 jar
    'mod_asset_errors'        # assets：原版 jar
)
# 写在 src 里的单元测试：测试名里含这些串的。
$localUnit = @(
    'scenario_mod_resources::'      # client：原版 jar 和 run/mods/ 里的窗户 jar
    'bake::tests::bake_everything'  # assets：原版 jar。找不到 jar 时它直接返回，在 CI 上跑等于空跑，所以归本机
)

function Invoke-Cargo([string[]]$CargoArgs) {
    "> cargo $($CargoArgs -join ' ')"
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo $($CargoArgs -join ' ') 失败，退出码 $LASTEXITCODE" }
}

Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    $meta = cargo metadata --format-version 1 --no-deps | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata 失败' }
    $members = @($meta.workspace_members)
    $tests = @($meta.packages | Where-Object { $members -contains $_.id } | ForEach-Object { $_.targets } |
            Where-Object { $_.kind -contains 'test' } | ForEach-Object { $_.name } | Sort-Object -Unique)
    foreach ($n in $localTests) {
        if ($tests -notcontains $n) { "提示：清单里的集成测试 $n 在当前代码里没有" }
    }

    if ($Ci) {
        $cmd = @('test', '--workspace', '--lib', '--bins', '--examples')
        foreach ($n in $tests) { if ($localTests -notcontains $n) { $cmd += @('--test', $n) } }
        $cmd += '--'
        foreach ($u in $localUnit) { $cmd += @('--skip', $u) }
        Invoke-Cargo $cmd
        Invoke-Cargo @('test', '--workspace', '--doc')
    } else {
        $have = @($localTests | Where-Object { $tests -contains $_ })
        if ($have.Count) {
            $cmd = @('test', '--workspace')
            foreach ($n in $have) { $cmd += @('--test', $n) }
            Invoke-Cargo $cmd
        }
        Invoke-Cargo (@('test', '--workspace', '--lib', '--bins', '--') + $localUnit)
    }
} finally {
    Pop-Location
}
