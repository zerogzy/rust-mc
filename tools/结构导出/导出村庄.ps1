# 在原版 26.3 的世界生成里只开 minecraft:villages，重新导出 mods/vanilla_extra/tests/data/villages-vanilla/ 里的村庄对照数据
# （Villages.java；openspec 变更 vanilla-extra-villages）。要官方 26.3 jar 和 libraries、JDK 25。
# 用法：pwsh tools/结构导出/导出村庄.ps1 -Jdk <JDK 25 目录> [-Out <输出目录>] [-Count]
#   -Out：写到别的目录（导两次比较用），不给就写进仓库。
#   -Count：不导出，只数附近的村庄里有多少个「模板片盖掉地物片」的区块、先写完模板片会不会不一样（十几分钟；结果写在 说明.md）。
param([Parameter(Mandatory)][string]$Jdk, [string]$Out, [switch]$Count, [string]$Minecraft = "$env:USERPROFILE\horizon-tools\minecraft-26.3")
$ErrorActionPreference = 'Stop'
$jar = Join-Path $Minecraft 'versions\26.3\26.3.jar'
foreach ($need in "$Jdk\bin\javac.exe", $jar) { if (-not (Test-Path $need)) { throw "找不到 $need" } }
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
# 下面换了当前目录再跑，相对的输出目录先换成绝对的
$target = $Count ? '-count' : $Out ? $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out) : (Join-Path $root 'mods\vanilla_extra\tests\data\villages-vanilla')
$work = Join-Path ([IO.Path]::GetTempPath()) "rmc-test-村庄对照-$PID"
New-Item -ItemType Directory -Force "$work\classes", "$work\run" | Out-Null
try {
    $cp = (@($jar) + (Get-ChildItem "$Minecraft\libraries" -Recurse -Filter *.jar).FullName) -join ';'
    & "$Jdk\bin\javac.exe" '-J-Duser.language=en' -encoding UTF-8 -nowarn -cp $cp -d "$work\classes" "$PSScriptRoot\..\地形导出\Gen.java" "$PSScriptRoot\..\地物导出\Region.java" "$PSScriptRoot\..\地物导出\Dump.java" "$PSScriptRoot\Terrain.java" "$PSScriptRoot\Villages.java"
    if ($LASTEXITCODE) { throw 'javac 失败' }
    Push-Location "$work\run"
    try {
        & "$Jdk\bin\java.exe" -Xmx4g '-Djava.util.concurrent.ForkJoinPool.common.parallelism=3' '-DMC_DEBUG_ENABLED=true' '-DMC_DEBUG_DISABLE_ORE_VEINS=true' '-Dstdout.encoding=UTF-8' '-Dstderr.encoding=UTF-8' `
            '--sun-misc-unsafe-memory-access=allow' -cp "$work\classes;$cp" Villages $target
        if ($LASTEXITCODE) { throw "导出失败（退出码 $LASTEXITCODE）" }
    } finally { Pop-Location }
} finally {
    Remove-Item $work -Recurse -Force
}
