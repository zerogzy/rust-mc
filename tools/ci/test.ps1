# 全量测试的 cargo test 部分分两半跑（docs/review-and-testing.md「什么时候跑什么」）。用 PowerShell 7（pwsh）跑，在仓库任意目录都行。
#   -Ci     CI 上跑：下面清单以外的全部测试（单元、集成、示例、文档测试），包括只读原版客户端 jar 的，CI 先用
#           tools/ci/get-vanilla-jar.ps1 从 Mojang 官网下载那个 jar。和 cargo test --workspace 的差别只有两处：
#           去掉清单里的；示例按测试编、跑一遍（默认只编不跑，现在唯一的示例 earth/probe 里没有测试）。
#   -Local  本机跑：只跑清单里的测试。它们要读只有本机才有的文件（run/mods/ 里的模组 jar、数据包、光影包、本机资源库），
#           这些文件不进仓库，CI 上没有。
# 两半都过，再加上 cargo build --release --workspace 通过，才算全量测试通过。两半要在同一个提交上跑。
#
# 新写的测试归哪一半，看它打开什么文件，不看名字：
#   - 不读本机文件，或者只读原版客户端 jar（assets::find_jar、client 的 paths::jar）：不写进清单，CI 会跑。
#     找不到 jar 时要直接失败，不许返回了事，不然在 CI 上空跑也算通过。
#   - 要读模组 jar、数据包、光影包、本机资源库的（连间接的：hooks::load、paths::mods()、modtest::windows_jar）：
#     同一个提交里加进清单，写上所在的包。同时还读原版 jar 的也算这一类。漏了的话 CI 会变红。
# 现有的例外是找不到文件时直接返回、不报错的 reads_every_gun，在 CI 上跑等于空跑，所以也归本机。
# 清单里的名字、包和当前代码对不上（改名、删掉、别的包里也有同名的）时脚本报错退出，免得有测试两半都没跑。
#
# -Ci 的 cargo 命令都带 --workspace；-Local 只点名用得着的包（-p，见 Get-PackageArgs）：本机那一半的时间几乎全是编译。
# 每步都带 --no-fail-fast，前面的测试程序失败也接着跑完，最后汇总；带 --locked，Cargo.lock 没提交时直接失败。

#Requires -Version 7
param([switch]$Ci, [switch]$Local)
$ErrorActionPreference = 'Stop'
# 测试程序输出 UTF-8；收进变量（列测试名）时按 UTF-8 解码，中文测试名才不乱码。
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()
if ($Ci -eq $Local) { throw '用法：tools/ci/test.ps1 -Ci 或 -Local（二选一）' }

# 合成一个程序的集成测试（crates/<包>/tests/<程序>/main.rs，mods/<包>/ 下同样）里归本机的模块：
# 程序名 → 模块名（文件名）→ 有这个模块的包（几个包里有同名的模块就都写上）。
$localModules = [ordered]@{
    'scenario' = [ordered]@{
        'mod_resources' = 'assets', 'audio', 'modjar', 'modtest', 'world' # 窗户 jar，有的还读原版 jar（sim 的单独成程序，在下面）
        'mcwwindows' = 'mcwwindows'                 # 窗户 jar
        'mcwfurnitures' = 'mcwfurnitures'           # 家具 jar
    }
    'integration' = [ordered]@{
        'jar_coverage' = 'mcwwindows', 'ls_spooky_foods', 'mcwfurnitures' # 各自的模组 jar 和原版 jar
        'jar_compat_bridge' = 'jvmbridge'           # run/mods/ 里的 Macaw jar（含家具）
        'jar_compat_bridge_foods' = 'jvmbridge'     # Spooky Foods jar、原版 jar
        'jar_compat_bridge_furniture' = 'jvmbridge' # 家具 jar、原版 jar
        'jar_compat_bridge_waddles' = 'jvmbridge'   # run/mods/ 里的 Waddles jar（走桥和移植版逐项比）
        'jar_waddles' = 'waddles'                   # run/mods/ 里的 Waddles jar
        'jar_waddles_sounds' = 'audio'              # Waddles jar 里的声音
        'jar_structure_templates' = 'structure'     # 原版 jar 和数据包 Katters Structures v2.9.jar（找法见 crates/structure/tests/common/mod.rs）
        'jar_structure_jigsaw' = 'structure'        # 同上
        'jar_shaderpack_pilots' = 'shaderpack'      # reference/参考光影 下的 Derivative、iterationT（也可以用环境变量 RMC_SHADERPACKS 指定）
        'jar_shaderpack_verified' = 'shaderpack'    # BSL、Complementary 两个光影包（找法见 crates/shaderpack/tests/integration/jar_shaderpack_verified.rs）
        'jar_carryon' = 'carryon'                   # Carry On jar 和原版 jar（找法见 mods/carryon/tests/integration/jar_carryon.rs）
        'jar_mousetweaks' = 'mousetweaks'           # Mouse Tweaks jar（找法见 mods/mousetweaks/tests/integration/jar_mousetweaks.rs）
        'jar_verified_files' = 'modtest'            # 兼容清单 compat/verified.json 里的全部文件（找法见 crates/modtest/tests/integration/jar_verified_files.rs）
    }
    'integration_mods' = [ordered]@{
        'jar_factory_mechanics' = 'sim'             # run/mods/ 里的 Factory Mechanics jar（只有数据包）
    }
}
# 单独成一个程序的集成测试（crates/<包>/tests/<名字>.rs，mods/<包>/ 下同样）里归本机的，整个程序都在本机跑：名字 → 有它的包。
$localTests = [ordered]@{
    'scenario_mod_resources' = 'sim'     # 窗户 jar
    'jar_recipes_loot' = 'sim'           # run/mods/ 里 8 个 Macaw 的 jar（桥、门、栅栏、灯、小径、屋顶、楼梯、活板门）
    'jar_menu_texture' = 'mcwfurnitures' # 家具 jar 里的界面贴图
}
# 写在 src 里的单元测试：包 → 测试名里含这些串的。
$localUnit = [ordered]@{
    'client' = @(
        'scenario_mod_resources::'       # 原版 jar 和 run/mods/ 里的窗户 jar
        'scenario_item_actions_pilots::' # hooks::load 扫 run/mods/，要窗户、家具 jar 里的语言文件
        'scenario_mcwwindows::'          # hooks::load 扫 run/mods/，要窗户 jar 里的语言文件
        'scenario_appleskin::'           # 读 run/mods/ 里的 AppleSkin jar
        'scenario_ls_spooky_foods::'     # hooks::load 扫 run/mods/，要 Spooky Foods jar 里的模型、贴图和语言文件
        'scenario_mcwfurnitures::'       # hooks::load 扫 run/mods/，要家具 jar
        'scenario_waddles::jar_'         # Waddles jar 里的企鹅贴图（读 jar 的测试都以 jar_ 开头）
    )
    'geo' = @(
        'tests::reads_every_gun'         # 本机 CraftSim 资源库里的 pointblank 资源；找不到时直接返回
    )
}

$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (-not $cargo) { $cargo = Join-Path ($env:CARGO_HOME ?? (Join-Path $env:USERPROFILE '.cargo')) 'bin\cargo.exe' }
if (-not (Test-Path $cargo)) { throw "找不到 cargo（PATH 里没有，$cargo 也不存在）" }
$rustc = Join-Path (Split-Path -Parent $cargo) 'rustc.exe'

$failed = [System.Collections.Generic.List[string]]::new()
function Invoke-Cargo([string]$Step, [string[]]$CargoArgs, [switch]$Must) {
    Write-Host "> cargo $($CargoArgs -join ' ')"
    & $cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) {
        if ($Must) { throw "$Step 失败（cargo 退出码 $LASTEXITCODE）" }
        $failed.Add("$Step（退出码 $LASTEXITCODE）")
    }
}
# 拼 -Local 的 -p 参数：有本机测试的包，加上 $featurePkgs。
# cargo 按这次点名的包合并依赖的特性。只点有测试的包，几步各合并出一份，serde 这类底层库和依赖它们的全部 crate 每步都要重编。
# $featurePkgs 是要到那些特性的包，每步都带上，合并出来就和 --workspace 一样，几步共用一份。漏了只会编得慢，不影响结果；
# 核对办法：RUSTC_BOOTSTRAP=1 cargo test <参数> --unit-graph -Z unstable-options，和 --workspace 的比 features。
$featurePkgs = 'account_server', 'bench_hooks', 'client', 'modtest', 'server', 'shaderpack'
function Get-PackageArgs([string[]]$Packages) { foreach ($n in ($Packages + $featurePkgs | Sort-Object -Unique)) { '-p'; $n } }
# 编出选中的测试程序，逐个列出测试名：每个测试一条，带包名（pkg）和测试名（name）。
function Get-Tests([string]$Step, [string[]]$Select) {
    $built = Invoke-Cargo $Step (@('test', '--locked') + $Select + @('--no-run', '--message-format', 'json-render-diagnostics')) -Must
    $artifacts = @($built | Where-Object { "$_".StartsWith('{"reason":"compiler-artifact"') } | ForEach-Object { $_ | ConvertFrom-Json })
    # 有的程序连着 engine.dll 和标准库的 dll，不经过 cargo 直接跑时要自己把它们的目录放进 PATH。
    $dirs = @(& $rustc --print target-libdir)
    if ($LASTEXITCODE -ne 0) { throw 'rustc --print target-libdir 失败' }
    $dirs += @($artifacts | Where-Object { @($_.target.kind) -contains 'dylib' } | ForEach-Object { $_.filenames } |
            Where-Object { $_.EndsWith('.dll') } | ForEach-Object { Split-Path -Parent $_ } | Sort-Object -Unique)
    $oldPath = $env:PATH
    try {
        $env:PATH = ($dirs + $oldPath) -join ';'
        foreach ($a in $artifacts) {
            if (-not $a.executable -or -not $a.profile.test) { continue }
            $owner = $pkgName[$a.package_id]
            if (-not $owner) { throw "工作区里没有这个包：$($a.package_id)" }
            $list = & $a.executable --list
            if ($LASTEXITCODE -ne 0) { throw "列不出 $($a.executable) 的测试（退出码 $LASTEXITCODE）" }
            foreach ($t in $list) { if ("$t" -match '^(.+): test$') { [pscustomobject]@{ pkg = $owner; name = $Matches[1] } } }
        }
    } finally {
        $env:PATH = $oldPath
    }
}
# 清单里写的包要和实际有它的包一样。
function Assert-Packages([string]$What, [string[]]$Listed, [string[]]$Actual) {
    if (-not $Actual) { throw "清单里的 $What 在当前代码里没有（改名、删掉或挪了地方就同步改清单）" }
    $Actual = @($Actual | Sort-Object -Unique)
    if (Compare-Object ($Listed | Sort-Object -Unique) $Actual) {
        throw "清单里 $What 写的包是 $($Listed -join '、')，实际有它的是 $($Actual -join '、')（把清单写全）"
    }
}

Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    # 导出器的场景只用 Python 标准库和临时数据，不读开发机资源库。
    if ($Ci) {
        $tests = @(Get-ChildItem 'mods/*/tools/test_*.py' -File | Select-Object -ExpandProperty FullName)
        foreach ($script in @('mods/test_export_tools.py') + $tests) {
            & python -I -B -X utf8 $script
            if ($LASTEXITCODE -ne 0) { $failed.Add("导出测试 $script（退出码 $LASTEXITCODE）") }
        }
    }
    $meta = & $cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata 失败' }
    $members = @($meta.workspace_members)
    $pkgName = @{}
    $targets = @($meta.packages | Where-Object { $members -contains $_.id } | ForEach-Object {
            $pkg = $_.name
            $pkgName[$_.id] = $pkg
            $_.targets | ForEach-Object { $_ | Add-Member -NotePropertyName pkg -NotePropertyValue $pkg -PassThru }
        })

    # 选测试的方式（--lib、--bins、--test 名字）只在下面这些都不成立时才和 cargo test --workspace 一样，成立了就报错，改脚本。
    foreach ($t in $targets) {
        $kinds = @($t.kind)
        if ($t.'required-features' -and @($t.'required-features').Count) {
            throw "$($t.pkg) 的 $($t.name) 设了 required-features：用 --test 点名会报错，默认却会跳过，要改 tools/ci/test.ps1"
        }
        if (($kinds -contains 'bench') -and $t.test) {
            throw "$($t.pkg) 的 bench $($t.name) 设了 test = true：cargo test 默认会跑它，脚本没跑，要改 tools/ci/test.ps1"
        }
        if (-not $t.test -and ($kinds | Where-Object { $_ -in 'lib', 'rlib', 'proc-macro', 'bin', 'test' })) {
            throw "$($t.pkg) 的 $($t.name) 设了 test = false：点名选目标时它也会跑，默认却不跑，要改 tools/ci/test.ps1"
        }
    }

    if ($Ci) {
        & pwsh -NoProfile -File mods/incontrol/tests/test_templates.ps1
        if ($LASTEXITCODE -ne 0) { $failed.Add("InControl 模板测试（退出码 $LASTEXITCODE）") }
    }

    # 集成测试程序分两种：tests/<程序>/main.rs 合成的，按模块分两半；tests/<名字>.rs 单独的，整个归一半。
    $testTargets = @($targets | Where-Object { @($_.kind) -contains 'test' })
    $isMerged = { $_.src_path -match '[\\/]main\.rs$' }
    $mergedTargets = @($testTargets | Where-Object $isMerged)
    $aloneTargets = @($testTargets | Where-Object { -not (& $isMerged) })
    $merged = @($mergedTargets | ForEach-Object { $_.name } | Sort-Object -Unique)
    $alone = @($aloneTargets | ForEach-Object { $_.name } | Sort-Object -Unique)
    $both = @($merged | Where-Object { $alone -contains $_ })
    if ($both.Count) { throw "$($both -join '、') 在有的包里是合成的程序、在有的包里是单独的：--test 按名字选，分不开，改个名字" }
    foreach ($n in $localTests.Keys) {
        Assert-Packages "单独的集成测试程序 $n" $localTests[$n] @($aloneTargets | Where-Object { $_.name -eq $n } | ForEach-Object { $_.pkg })
    }
    # 编译之前先按文件核对：-Local 只编清单里的包，别的包里新加了同名的模块，光看编出来的程序看不到。
    foreach ($p in $localModules.Keys) {
        if (-not $localModules[$p].Count) { throw "清单里 $p 下面一个模块都没有：不带过滤串会把整个程序都跑了" }
        foreach ($m in $localModules[$p].Keys) {
            Assert-Packages "$p 的模块 $m" $localModules[$p][$m] @($mergedTargets |
                    Where-Object { $_.name -eq $p -and (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $_.src_path) "$m.rs")) } |
                    ForEach-Object { $_.pkg })
        }
    }

    # 过滤是子串匹配，所以列出测试名核对。-Ci 列整个工作区的，-Local 只列清单里那些包的。
    # 合成的程序按"模块名::"过滤：每个模块在它的每个包里都对得上测试，而且对上的都在这个模块里。
    foreach ($p in $localModules.Keys) {
        $scope = @(if ($Ci) { '--workspace' } else { Get-PackageArgs @($localModules[$p].Values | ForEach-Object { $_ }) })
        $tests = @(Get-Tests "列出 $p 的测试" ($scope + @('--test', $p)))
        foreach ($m in $localModules[$p].Keys) {
            $hit = @($tests | Where-Object { $_.name.Contains("${m}::") })
            $stray = @($hit | Where-Object { -not $_.name.StartsWith("${m}::") } | ForEach-Object { $_.name })
            if ($stray.Count) { throw "清单里 $p 的模块 $m 还会对上别的模块的测试：$($stray -join '、')（改个不互相包含的名字）" }
            Assert-Packages "$p 的模块 $m 的测试" $localModules[$p][$m] @($hit | ForEach-Object { $_.pkg })
            "清单 ${p} 的 ${m} 对上 $($hit.Count) 个测试"
        }
    }
    # 单元测试：每个过滤串都对得上测试，而且只对上清单里写的那个包的。
    $scope = @(if ($Ci) { '--workspace' } else { Get-PackageArgs $localUnit.Keys })
    $tests = @(Get-Tests '列出单元测试' ($scope + @('--lib', '--bins')))
    foreach ($n in $localUnit.Keys) {
        foreach ($u in $localUnit[$n]) {
            $hit = @($tests | Where-Object { $_.name.Contains($u) })
            Assert-Packages "单元测试过滤串 $u" $n @($hit | ForEach-Object { $_.pkg })
            "清单 $n 的 $u 对上 $($hit.Count) 个单元测试"
        }
    }
    $unitFilters = @($localUnit.Values | ForEach-Object { $_ })

    if ($Ci) {
        & python -I -B -X utf8 'tools/模型比对/test_resource_audit.py'
        if ($LASTEXITCODE -ne 0) { $failed.Add("资源审查测试（退出码 $LASTEXITCODE）") }
        # 读原版 jar 的单元测试大多要现场生成地形，很占 CPU，放在别的跑完以后单独跑一遍，不和看每刻做多少事的测试
        # （比如 scenario_gen_delta::一直在改）抢。程序是同一份，不多编；两遍的过滤串一样，合起来不多不少。
        $jarUnit = @('::jar_', 'scenario_commands_terrain_save::', 'scenario_mod_particles::jar')
        foreach ($u in $jarUnit) {
            if (-not @($tests | Where-Object { $_.name.Contains($u) }).Count) { throw "单独跑的单元测试过滤串 $u 一个测试都对不上（改名了就同步改）" }
        }
        $unit = @('test', '--workspace', '--locked', '--no-fail-fast', '--lib', '--bins', '--')
        $skip = @(); foreach ($u in $unitFilters) { $skip += @('--skip', $u) }
        $skipJar = @(); foreach ($u in $jarUnit) { $skipJar += @('--skip', $u) }
        Invoke-Cargo '单元测试' ($unit + $skip + $skipJar)
        Invoke-Cargo '单元测试（读原版 jar 的）' ($unit + $skip + $jarUnit)
        foreach ($p in $merged) {
            $skip = @(); if ($localModules.Contains($p)) { foreach ($m in $localModules[$p].Keys) { $skip += @('--skip', "${m}::") } }
            Invoke-Cargo "集成测试 $p" (@('test', '--workspace', '--locked', '--no-fail-fast', '--test', $p, '--') + $skip)
        }
        $sel = @('test', '--workspace', '--locked', '--no-fail-fast', '--examples')
        foreach ($n in $alone) { if (-not $localTests.Contains($n)) { $sel += @('--test', $n) } }
        Invoke-Cargo '单独的集成测试和示例' $sel
        Invoke-Cargo '文档测试' @('test', '--workspace', '--locked', '--no-fail-fast', '--doc')
    } else {
        foreach ($p in $localModules.Keys) {
            $pk = Get-PackageArgs @($localModules[$p].Values | ForEach-Object { $_ })
            $only = @($localModules[$p].Keys | ForEach-Object { "${_}::" })
            Invoke-Cargo "集成测试 $p（本机）" (@('test', '--locked', '--no-fail-fast') + $pk + @('--test', $p, '--') + $only)
        }
        $sel = @('test', '--locked', '--no-fail-fast') + (Get-PackageArgs @($localTests.Values | ForEach-Object { $_ }))
        foreach ($n in $localTests.Keys) { $sel += @('--test', $n) }
        Invoke-Cargo '单独的集成测试（本机）' $sel
        Invoke-Cargo '单元测试（本机）' (@('test', '--locked', '--no-fail-fast') + (Get-PackageArgs $localUnit.Keys) + @('--lib', '--bins', '--') + $unitFilters)
    }
} finally {
    Pop-Location
}

if ($failed.Count) { throw "失败的步骤：$($failed -join '；')" }
'全部通过'
