# CI 的 release job 编完以后跑：把工作区里所有可执行程序（cargo metadata 列的 bin，新加的自动算上）从 target\release 收进
# target\ci-artifact\exe\，pdb 收进 target\ci-artifact\pdb\，由 ci.yml 上传。取的时候用 tools/ci/fetch-exe.ps1。
# exe\ 里另有 commit.txt（完整哈希）和 sha256.txt（每行 <SHA256> <文件名>），取的时候核对。
# 只收 cargo 编出来的 bin，不收别的文件；少一个就报错退出。examples 不在里面（cargo build --workspace 不编它们）。

#Requires -Version 7
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$PSNativeCommandUseErrorActionPreference = $true

Push-Location (Join-Path $PSScriptRoot '..\..')
try {
    $meta = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    $bins = @($meta.packages | ForEach-Object { $_.targets } | Where-Object { @($_.kind) -contains 'bin' } | ForEach-Object { $_.name })
    if (-not $bins.Count) { throw 'cargo metadata 里一个 bin 都没有' }
    $same = @($bins | Group-Object | Where-Object Count -gt 1 | ForEach-Object Name)
    if ($same.Count) { throw "有重名的 bin，target\release 里只剩一个：$($same -join '、')" }

    # engine 不是工作区成员，metadata 里没有它
    $dlls = @(@($meta.packages | ForEach-Object { $_.targets } | Where-Object { @($_.kind) -contains 'dylib' } | ForEach-Object { $_.name }) + 'engine')
    if ($dlls.Count -lt 2) { throw 'cargo metadata 里一个模组的 dll 都没有' }
    $std = @(Get-ChildItem -LiteralPath (rustc --print target-libdir) -Filter 'std-*.dll')
    if ($std.Count -ne 1) { throw "工具链里的 std-*.dll 应有一个，有 $($std.Count) 个" }

    $release = Join-Path $meta.target_directory 'release'
    $to = Join-Path $meta.target_directory 'ci-artifact'
    if (Test-Path -LiteralPath $to) { throw "$to 已经在了，不往里混" }
    New-Item -ItemType Directory -Path "$to\exe", "$to\pdb" | Out-Null
    foreach ($b in $bins) {
        Copy-Item -LiteralPath "$release\$b.exe" -Destination "$to\exe"
        # 程序名里的 - 在 pdb 名字里是 _
        Copy-Item -LiteralPath "$release\$($b.Replace('-', '_')).pdb" -Destination "$to\pdb"
    }
    foreach ($d in $dlls) {
        Copy-Item -LiteralPath "$release\$d.dll" -Destination "$to\exe"
        Copy-Item -LiteralPath "$release\$d.pdb" -Destination "$to\pdb"
    }
    Copy-Item -LiteralPath $std[0].FullName -Destination "$to\exe"
    Set-Content -LiteralPath "$to\exe\commit.txt" -Value (git rev-parse HEAD)
    Get-ChildItem -LiteralPath "$to\exe" -File | Where-Object Extension -in '.exe', '.dll' | Sort-Object Name |
        ForEach-Object { "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash) $($_.Name)" } |
        Set-Content -LiteralPath "$to\exe\sha256.txt"
    Get-ChildItem -LiteralPath "$to\exe", "$to\pdb" -File | Format-Table Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
} finally {
    Pop-Location
}
