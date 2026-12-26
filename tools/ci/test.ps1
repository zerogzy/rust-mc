# 全量测试的 cargo test 部分分两半跑（docs/review-and-testing.md「什么时候跑什么」）。用 PowerShell 7（pwsh）跑，在仓库任意目录都行。
#   -Ci     CI 上跑：下面清单以外的全部测试（单元、集成、示例、文档测试）。和 cargo test --workspace 的差别只有两处：
#           去掉清单里的；示例按测试编、跑一遍（默认只编不跑，现在唯一的示例 earth/probe 里没有测试）。
#   -Local  本机跑：只跑清单里的测试。它们要读本机的文件（原版客户端 jar、run/mods/ 里的模组 jar、本机资源库），
#           这些文件不进仓库，CI 上没有。
# 两半都过，再加上 cargo build --release --workspace 通过，才算全量测试通过。两半要在同一个提交上跑。
#
# 清单怎么维护：新写的测试要读本机文件的，同一个提交里加进清单。这类测试找不到文件时要直接失败，CI 变红就知道漏了。
# 现有的例外是找不到文件时直接返回、不报错的两条（bake_everything、reads_every_gun），在 CI 上跑等于空跑，所以也归本机。
# 清单里的名字在当前代码里找不到（改名、删掉）时脚本报错退出，免得本机那一半什么都没跑也算通过。
#
# 每条 cargo 命令都带 --workspace：按包分开跑（-p）会合并出不同的依赖特性，编出来的不是同一批程序。
# 代价是本机那一半为了跑几条单元测试，也要编出所有包的单元测试程序。
# 每步都带 --no-fail-fast，前面的测试程序失败也接着跑完，最后汇总；带 --locked，Cargo.lock 没提交时直接失败。

#Requires -Version 7
param([switch]$Ci, [switch]$Local)
$ErrorActionPreference = 'Stop'
# 测试程序输出 UTF-8；收进变量（列测试名）时按 UTF-8 解码，中文测试名才不乱码。
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()
if ($Ci -eq $Local) { throw '用法：tools/ci/test.ps1 -Ci 或 -Local（二选一）' }

# 整个集成测试文件（crates/<包>/tests/<名字>.rs、mods/<包>/tests/<名字>.rs）。按名字算，各个包里同名的一起算。
$localTests = @(
    'scenario_mod_resources'  # assets、audio、modjar、modtest、sim、world：原版 jar 和 run/mods/ 里的窗户 jar
    'mod_asset_errors'        # assets：原版 jar
    'jar_resource_packs'      # assets：原版 jar（没选资源包时读出来的和官方的一样）
    'jar_far_roofs'           # assets：原版 jar（半砖、楼梯、玻璃在远景里的材质和网格）
    'jar_coverage'            # mcwwindows：窗户 jar 和原版 jar；ls_spooky_foods：Spooky Foods jar 和原版 jar；mcwfurnitures：家具 jar 和原版 jar
    'scenario_mcwwindows'     # mcwwindows：窗户 jar
    'scenario_mcwfurnitures'  # mcwfurnitures：家具 jar
    'jar_compat_bridge'       # jvmbridge：run/mods/ 里的 Macaw jar（含家具）
    'jar_compat_bridge_foods' # jvmbridge：Spooky Foods jar、原版 jar
    'jar_compat_bridge_furniture' # jvmbridge：家具 jar、原版 jar
    'jar_compat_bridge_waddles' # jvmbridge：run/mods/ 里的 Waddles jar（走桥和移植版逐项比）
    'jar_menu_texture'      # mcwfurnitures：家具 jar 里的界面贴图
    'jar_waddles'             # waddles：run/mods/ 里的 Waddles jar
    'jar_waddles_sounds'      # audio：Waddles jar 里的声音
    'jar_recipes_loot'        # sim：run/mods/ 里 8 个 Macaw 的 jar（桥、门、栅栏、灯、小径、屋顶、楼梯、活板门）
    'jar_vanilla_providers'   # sim：原版 jar 里的数值提供器、谓词
    'jar_factory_mechanics'   # sim：run/mods/ 里的 Factory Mechanics jar（只有数据包）
    'scenario_levelgen_noise'    # levelgen：原版 jar 里的噪声设置、密度函数
    'scenario_levelgen_biomes'   # levelgen：原版 jar 里的群系和路由
    'scenario_levelgen_surface'  # levelgen：原版 jar 里的地表规则
    'scenario_vanilla_terrain'  # world：原版 jar 里的世界生成数据、颜色图
    'scenario_chunk_wire_vanilla' # world：原版 jar 里的世界生成数据（不读 jar 的 scenario_chunk_wire 在 CI 上跑）
    'scenario_vanilla_biomes'   # sim：同上
    'scenario_vanilla_features'     # world：原版 jar 里的地形和地物
    'scenario_vanilla_features_far' # world：同上
    'scenario_vanilla_spawn'        # game：原版 jar 里的地形和地物
    'scenario_vanilla_structures'      # world：原版 jar 里的地形，加仓库里的结构测试包
    'scenario_vanilla_structures_save' # world：同上
    'scenario_commands_structure'      # sim：同上
    'scenario_commands_terrain'        # sim：原版 jar 里的地形、群系、兴趣点标签
    'scenario_commands_terrain_edit'   # sim：同上，加仓库里的结构测试包
    'jar_vanilla_structures'           # world：同上，和原版 26.3 导出的起点、方块逐格比
    'jar_levelgen_placement'    # levelgen：原版 jar 里的地物、放置配置、群系清单
    'jar_levelgen_features'      # levelgen：同上，加结构模板
    'jar_structure_templates' # structure：原版 jar 和数据包 Katters Structures v2.9.jar（找法见 crates/structure/tests/common/mod.rs）
    'jar_structure_jigsaw'    # structure：同上
    'jar_shaderpack_pilots'   # shaderpack：reference/参考光影 下的 Derivative、iterationT（也可以用环境变量 RMC_SHADERPACKS 指定）
)
# 写在 src 里的单元测试：测试名里含这些串的。
$localUnit = @(
    'scenario_mod_resources::'      # client：原版 jar 和 run/mods/ 里的窗户 jar
    'scenario_item_actions_pilots::' # client：hooks::load 扫 run/mods/，要窗户、家具 jar 里的语言文件
    'scenario_mcwwindows::'        # client：hooks::load 扫 run/mods/，要窗户 jar 里的语言文件
    'scenario_appleskin::'          # client：读 run/mods/ 里的 AppleSkin jar
    'scenario_ls_spooky_foods::'    # client：hooks::load 扫 run/mods/，要 Spooky Foods jar 里的模型、贴图和语言文件
    'scenario_mcwfurnitures::'      # client：hooks::load 扫 run/mods/，要家具 jar
    'scenario_mod_particles::jar'   # client：原版 jar 里的粒子定义和贴图（读 jar 的测试都以 jar 开头）
    'scenario_mod_fluids::jar_'     # client：原版 jar 里的水贴图
    'scenario_waddles::jar_'       # client：Waddles jar 里的企鹅贴图（读 jar 的测试都以 jar_ 开头）
    'scenario_world_generator::jar_' # client：原版 jar 里的世界生成数据（读 jar 的测试都以 jar_ 开头）
    'scenario_world_seed::jar_'     # client：原版 jar 里的世界生成数据，超出 32 位的种子（读 jar 的测试都以 jar_ 开头）
    'scenario_vanilla_features::jar_' # client：原版 jar 里的地形和地物（读 jar 的测试都以 jar_ 开头）
    'scenario_vanilla_spawn::jar_'    # client：同上
    'scenario_chat_commands::structures::jar_' # client：原版 jar 里的世界生成数据，停用数据包以后的结构
    'scenario_commands_terrain_save::' # client：原版 jar 里的地形和群系
    'chunk::tests::jar_'            # levelgen：原版 jar 里的世界生成数据（读 jar 的测试都以 jar_ 开头）
    'surface::tests::jar_'          # levelgen：同上
    'vanilla::tests::jar_'          # world：同上
    'bake::tests::bake_everything'  # assets：原版 jar；找不到时直接返回
    'tests::reads_every_gun'        # geo：本机 CraftSim 资源库里的 pointblank 资源；找不到时直接返回
)

$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (-not $cargo) { $cargo = Join-Path ($env:CARGO_HOME ?? (Join-Path $env:USERPROFILE '.cargo')) 'bin\cargo.exe' }
if (-not (Test-Path $cargo)) { throw "找不到 cargo（PATH 里没有，$cargo 也不存在）" }

$failed = [System.Collections.Generic.List[string]]::new()
function Invoke-Cargo([string]$Step, [string[]]$CargoArgs, [switch]$Must) {
    Write-Host "> cargo $($CargoArgs -join ' ')"
    & $cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) {
        if ($Must) { throw "$Step 失败（cargo 退出码 $LASTEXITCODE）" }
        $failed.Add("$Step（退出码 $LASTEXITCODE）")
    }
}

Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    $meta = & $cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata 失败' }
    $members = @($meta.workspace_members)
    $targets = @($meta.packages | Where-Object { $members -contains $_.id } | ForEach-Object {
            $pkg = $_.name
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

    $tests = @($targets | Where-Object { @($_.kind) -contains 'test' } | ForEach-Object { $_.name } | Sort-Object -Unique)
    $missing = @($localTests | Where-Object { $tests -notcontains $_ })
    if ($missing.Count) { throw "清单里的集成测试在当前代码里没有：$($missing -join '、')（改名或删掉了就同步改清单）" }

    # 单元测试的过滤串：先编出所有包的单元测试程序，列出测试名，每个过滤串至少要对上一个。
    Invoke-Cargo '列出单元测试' @('test', '--workspace', '--locked', '--lib', '--bins', '--', '--list') -Must |
        Tee-Object -Variable listing | Out-Null
    $names = @($listing | ForEach-Object { "$_" } | Where-Object { $_ -match ': test$' } | ForEach-Object { $_ -replace ': test$', '' })
    if (-not $names.Count) { throw '列不出单元测试名' }
    foreach ($u in $localUnit) {
        $n = @($names | Where-Object { $_.Contains($u) }).Count
        if (-not $n) { throw "清单里的单元测试过滤串 $u 一个测试都对不上（改名或删掉了就同步改清单）" }
        "清单 $u 对上 $n 个单元测试"
    }

    if ($Ci) {
        $skip = @(); foreach ($u in $localUnit) { $skip += @('--skip', $u) }
        Invoke-Cargo '单元测试' (@('test', '--workspace', '--locked', '--no-fail-fast', '--lib', '--bins', '--') + $skip)
        $sel = @('test', '--workspace', '--locked', '--no-fail-fast', '--examples')
        foreach ($n in $tests) { if ($localTests -notcontains $n) { $sel += @('--test', $n) } }
        Invoke-Cargo '集成测试和示例' $sel
        Invoke-Cargo '文档测试' @('test', '--workspace', '--locked', '--no-fail-fast', '--doc')
    } else {
        $sel = @('test', '--workspace', '--locked', '--no-fail-fast')
        foreach ($n in $localTests) { $sel += @('--test', $n) }
        Invoke-Cargo '集成测试（本机）' $sel
        Invoke-Cargo '单元测试（本机）' (@('test', '--workspace', '--locked', '--no-fail-fast', '--lib', '--bins', '--') + $localUnit)
    }
} finally {
    Pop-Location
}

if ($failed.Count) { throw "失败的步骤：$($failed -join '；')" }
'全部通过'
