# 把测试数据包 crates/world/tests/data/structures-pack 放进原版 26.3 的世界生成里跑，重新导出
# crates/world/tests/data/structures-vanilla/ 里的对照数据（Terrain.java；openspec 变更 terrain-structures）。
# 要官方 26.3 jar 和 libraries、JDK 25。约一两分钟。
# 用法：pwsh tools/结构导出/导出对照.ps1 -Jdk <JDK 25 目录> [-Raw]
#   -Raw：不去掉写坏的文件，直接把原包给原版（用来看原版怎么报错；不写数据）。
# 原版加载注册表时有一个文件读不了就整个失败，所以平时给它的是去掉 ws:broken 两个文件的临时副本（%TEMP%\rmc-test-结构对照-*，用完删）。
param([Parameter(Mandatory)][string]$Jdk, [switch]$Raw, [string]$Minecraft = "$env:USERPROFILE\horizon-tools\minecraft-26.3")
$ErrorActionPreference = 'Stop'
$jar = Join-Path $Minecraft 'versions\26.3\26.3.jar'
foreach ($need in "$Jdk\bin\javac.exe", $jar) { if (-not (Test-Path $need)) { throw "找不到 $need" } }
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$pack = Join-Path $root 'crates\world\tests\data\structures-pack'
$out = Join-Path $root 'crates\world\tests\data\structures-vanilla'
$broken = 'data\ws\worldgen\structure\broken.json', 'data\ws\worldgen\structure_set\broken.json'
foreach ($need in @($pack) + ($broken | ForEach-Object { Join-Path $pack $_ })) { if (-not (Test-Path $need)) { throw "找不到 $need" } }
$work = Join-Path ([IO.Path]::GetTempPath()) "rmc-test-结构对照-$PID"
New-Item -ItemType Directory -Force "$work\classes", "$work\run" | Out-Null
try {
    $given = $pack
    if (-not $Raw) {
        $given = "$work\pack"
        Copy-Item $pack $given -Recurse
        foreach ($f in $broken) { Remove-Item (Join-Path $given $f) }
    }
    $cp = (@($jar) + (Get-ChildItem "$Minecraft\libraries" -Recurse -Filter *.jar).FullName) -join ';'
    & "$Jdk\bin\javac.exe" '-J-Duser.language=en' -encoding UTF-8 -nowarn -cp $cp -d "$work\classes" "$PSScriptRoot\..\地形导出\Gen.java" "$PSScriptRoot\..\地物导出\Region.java" "$PSScriptRoot\..\地物导出\Dump.java" "$PSScriptRoot\Terrain.java"
    if ($LASTEXITCODE) { throw 'javac 失败' }
    $target = $Raw ? "$work\out" : $out
    Push-Location "$work\run"
    try {
        & "$Jdk\bin\java.exe" -Xmx4g '-Djava.util.concurrent.ForkJoinPool.common.parallelism=3' '-DMC_DEBUG_ENABLED=true' '-DMC_DEBUG_DISABLE_ORE_VEINS=true' '-Dstdout.encoding=UTF-8' '-Dstderr.encoding=UTF-8' `
            '--sun-misc-unsafe-memory-access=allow' -cp "$work\classes;$cp" Terrain $given $target
        if ($LASTEXITCODE) { throw "导出失败（退出码 $LASTEXITCODE）" }
    } finally { Pop-Location }
} finally {
    Remove-Item $work -Recurse -Force
}
