# 在原版 26.3 的世界生成里开村庄、废弃营地、远古城市、沉船、埋藏的宝藏五个结构集，重新导出
# mods/vanilla_extra/tests/data/structures-vanilla/ 里的对照数据（Structures.java；openspec 变更 vanilla-structures）。
# 要官方 26.3 jar 和 libraries、JDK 25。
# 用法：pwsh tools/结构导出/导出结构.ps1 -Jdk <JDK 25 目录> [-Out <输出目录>]
#   -Out：写到别的目录（导两次比较用），不给就写进仓库。
param([Parameter(Mandatory)][string]$Jdk, [string]$Out, [string]$Minecraft = "$env:USERPROFILE\horizon-tools\minecraft-26.3")
$ErrorActionPreference = 'Stop'
$jar = Join-Path $Minecraft 'versions\26.3\26.3.jar'
foreach ($need in "$Jdk\bin\javac.exe", $jar) { if (-not (Test-Path $need)) { throw "找不到 $need" } }
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
# 下面换了当前目录再跑，相对的输出目录先换成绝对的
$target = $Out ? $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out) : (Join-Path $root 'mods\vanilla_extra\tests\data\structures-vanilla')
$work = Join-Path ([IO.Path]::GetTempPath()) "rmc-test-结构导出-$PID"
New-Item -ItemType Directory -Force "$work\classes", "$work\run" | Out-Null
try {
    $cp = (@($jar) + (Get-ChildItem "$Minecraft\libraries" -Recurse -Filter *.jar).FullName) -join ';'
    & "$Jdk\bin\javac.exe" '-J-Duser.language=en' -encoding UTF-8 -nowarn -cp $cp -d "$work\classes" "$PSScriptRoot\..\地形导出\Gen.java" "$PSScriptRoot\..\地物导出\Region.java" "$PSScriptRoot\..\地物导出\Dump.java" "$PSScriptRoot\Terrain.java" "$PSScriptRoot\Villages.java" "$PSScriptRoot\Structures.java"
    if ($LASTEXITCODE) { throw 'javac 失败' }
    Push-Location "$work\run"
    try {
        & "$Jdk\bin\java.exe" -Xmx4g '-Djava.util.concurrent.ForkJoinPool.common.parallelism=3' '-DMC_DEBUG_ENABLED=true' '-DMC_DEBUG_DISABLE_ORE_VEINS=true' '-Dstdout.encoding=UTF-8' '-Dstderr.encoding=UTF-8' `
            '--sun-misc-unsafe-memory-access=allow' -cp "$work\classes;$cp" Structures $target
        if ($LASTEXITCODE) { throw "导出失败（退出码 $LASTEXITCODE）" }
    } finally { Pop-Location }
} finally {
    Remove-Item $work -Recurse -Force
}
