# CI 的 test job 用：从 Mojang 官网下载原版 26.3 客户端 jar，放到 assets::find_jar 找的第一个位置。
# 每次运行都现下，不放进 Actions 缓存（公开仓库的缓存别人读得到），也不上传成附件；机器用完就销毁。
# 校验：版本清单给出版本 json 的 sha1，版本 json 给出 jar 的 sha1 和大小，逐级核对；jar 的 sha1 还要等于下面写死的那个，
# 官方换了文件时这里先失败（测试的期望值是照这一份 jar 导出的）。对不上、下载不了都报错退出，不跳过。
# 目标位置已经有文件时不覆盖：校验值对就直接用，不对就报错。

#Requires -Version 7
[CmdletBinding()]
param(
    [string]$Version = '26.3',
    # 官方 26.3 客户端 jar 的 sha1
    [string]$Sha1 = 'e877b6a07acd633fb3bb475002175cec036e7b87'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$ProgressPreference = 'SilentlyContinue'

$dest = Join-Path $env:USERPROFILE "horizon-tools\minecraft-$Version\versions\$Version\$Version.jar"

function Assert-Sha1([string]$File, [string]$Want, [string]$What) {
    $got = (Get-FileHash -LiteralPath $File -Algorithm SHA1).Hash
    if ($got -ne $Want) { throw "$What 的 sha1 不对：应是 $Want，实际是 $($got.ToLower())" }
}
function Get-Official([string]$Url, [string]$To) {
    # 只从 Mojang 的服务器下
    $u = [uri]$Url
    if ($u.Scheme -ne 'https' -or -not $u.Host.EndsWith('.mojang.com')) { throw "不是 Mojang 官网的地址：$Url" }
    Write-Host "下载 $Url"
    # 连接断了、卡住不动也算失败，一共试 3 次
    for ($i = 1; ; $i++) {
        try {
            Invoke-WebRequest -Uri $u -OutFile $To -ConnectionTimeoutSeconds 30 -OperationTimeoutSeconds 60
            return
        } catch {
            if ($i -ge 3) { throw }
            Write-Host "第 $i 次没下成，5 秒后再试：$($_.Exception.Message)"
            Start-Sleep -Seconds 5
        }
    }
}

if (Test-Path -LiteralPath $dest) {
    Assert-Sha1 $dest $Sha1 "已有的 $dest"
    "已经有了，校验值对：$dest"
    return
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) "rmc-test-vanilla-jar-$PID"
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Get-Official 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json' "$tmp\manifest.json"
    $entry = @((Get-Content -LiteralPath "$tmp\manifest.json" -Raw | ConvertFrom-Json).versions | Where-Object id -eq $Version)
    if ($entry.Count -ne 1) { throw "官方版本清单里 $Version 有 $($entry.Count) 条" }

    Get-Official $entry[0].url "$tmp\version.json"
    Assert-Sha1 "$tmp\version.json" $entry[0].sha1 '版本 json'
    $client = (Get-Content -LiteralPath "$tmp\version.json" -Raw | ConvertFrom-Json).downloads.client
    if ($client.sha1 -ne $Sha1) { throw "官方给的 jar 校验值是 $($client.sha1)，和写死的 $Sha1 不一样：官方换了文件，或者写死的值错了" }

    Get-Official $client.url "$tmp\client.jar"
    $size = (Get-Item -LiteralPath "$tmp\client.jar").Length
    if ($size -ne $client.size) { throw "jar 的大小不对：应是 $($client.size)，实际是 $size" }
    Assert-Sha1 "$tmp\client.jar" $Sha1 'jar'

    New-Item -ItemType Directory -Path (Split-Path -Parent $dest) -Force | Out-Null
    Move-Item -LiteralPath "$tmp\client.jar" -Destination $dest
    "下好了，大小和 sha1 都对（$size 字节，$Sha1）：$dest"
} finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force
}
