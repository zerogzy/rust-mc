# 打印兼容清单 compat/verified.json 的一项（openspec 变更 launcher-support，design.md D8）。用 PowerShell 7 跑。
#
#   pwsh tools/compat/entry.ps1 <文件> <类别> <支持方式> <测试源文件> <测试函数>
#
# 编号和版本按文件的 sha512 从 Modrinth 查；查不到、或者 Modrinth 记的大小和 sha1 跟文件对不上，就报错退出，不按文件名猜。
# 只打印，不改清单：看过再贴进去。

#Requires -Version 7
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][ValidateSet('mod', 'datapack', 'resourcepack', 'shader')][string]$Kind,
    [Parameter(Mandatory)][ValidateSet('native', 'bridge', 'data')][string]$Support,
    [Parameter(Mandatory)][string]$TestFile,
    [Parameter(Mandatory)][string]$TestName
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()

$file = Get-Item -LiteralPath $Path
$sha512 = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA512).Hash.ToLowerInvariant()
$sha1 = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA1).Hash.ToLowerInvariant()

$api = 'https://api.modrinth.com/v2'
$ask = @{ UserAgent = 'compat-entry'; TimeoutSec = 20; MaximumRetryCount = 2; RetryIntervalSec = 2 }
$version = Invoke-RestMethod "$api/version_file/${sha512}?algorithm=sha512" @ask
$project = Invoke-RestMethod "$api/project/$($version.project_id)" @ask

$remote = @($version.files | Where-Object { $_.hashes.sha512 -eq $sha512 })
if ($remote.Count -ne 1) { throw "Modrinth 的版本 $($version.id) 里有 $($remote.Count) 个文件是这个 sha512，应该正好一个" }
if ($remote[0].size -ne $file.Length -or $remote[0].hashes.sha1 -ne $sha1) { throw "$($file.Name) 的大小或 sha1 和 Modrinth 记的不一样" }

$dir = @{ mod = 'mods'; datapack = 'datapacks'; resourcepack = 'resourcepacks'; shader = 'shaderpacks' }[$Kind]
# 世界的 datapacks 目录只收文件夹和 .zip；内容不变，只换后缀
$name = $Kind -eq 'datapack' ? [IO.Path]::ChangeExtension($remote[0].filename, '.zip') : $remote[0].filename

[ordered]@{
    kind     = $Kind
    name     = $project.title
    modrinth = [ordered]@{ project = $version.project_id; version = $version.id; number = $version.version_number }
    file     = [ordered]@{ name = $remote[0].filename; size = $file.Length; sha1 = $sha1; sha512 = $sha512 }
    install  = [ordered]@{ dir = $dir; name = $name }
    support  = $Support
    test     = [ordered]@{ file = $TestFile; name = $TestName }
} | ConvertTo-Json -Depth 4
