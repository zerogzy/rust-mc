# 重新导出 crates/structure/tests/data/ 里的对照数据和 crates/structure/src/blocks.txt（方块表，Dump.java 按输出目录的 ../../src 写）（design.md D9）。要官方 26.3 jar 和 libraries、JDK 25、数据包 Katter's Structures 的 jar。
# 用法：pwsh tools/结构导出/导出.ps1 -Jdk <JDK 25 目录> -Datapack <数据包 jar> [-PackOnly]
# 全部约 7 分钟（大头是原版给老数据包的模板跑数据修复）；只改了测试包时带 -PackOnly，不到一分钟。
param([Parameter(Mandatory)][string]$Jdk, [Parameter(Mandatory)][string]$Datapack, [switch]$PackOnly, [string]$Minecraft = "$env:USERPROFILE\horizon-tools\minecraft-26.3")
$ErrorActionPreference = 'Stop'
$jar = Join-Path $Minecraft 'versions\26.3\26.3.jar'
foreach ($need in "$Jdk\bin\javac.exe", $jar, $Datapack) { if (-not (Test-Path $need)) { throw "找不到 $need" } }
$data = (Resolve-Path "$PSScriptRoot\..\..\crates\structure\tests\data").Path
$build = Join-Path $PSScriptRoot 'build'
New-Item -ItemType Directory -Force "$build\classes", "$build\detail", "$build\run" | Out-Null
python -I "$PSScriptRoot\make_pack.py" "$data\pack"
if ($LASTEXITCODE) { throw '生成测试包失败' }
$cp = (@($jar) + (Get-ChildItem "$Minecraft\libraries" -Recurse -Filter *.jar).FullName) -join ';'
& "$Jdk\bin\javac.exe" -encoding UTF-8 -nowarn -cp $cp -d "$build\classes" "$PSScriptRoot\Dump.java"
if ($LASTEXITCODE) { throw 'javac 失败' }
Push-Location "$build\run"
try {
    & "$Jdk\bin\java.exe" -Xmx3g '-Dstdout.encoding=UTF-8' -cp "$build\classes;$cp" Dump "$data\pack" (Resolve-Path $Datapack).Path $data "$build\detail" ($PackOnly ? 'pack' : 'all')
    if ($LASTEXITCODE) { throw '导出失败' }
} finally { Pop-Location }
