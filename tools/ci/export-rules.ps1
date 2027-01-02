#Requires -Version 7
param(
    [Parameter(Mandatory)][string]$Root,
    [Parameter(Mandatory)][string]$Commit,
    [Parameter(Mandatory)][string]$Destination
)
$ErrorActionPreference = 'Stop'

# 只读指定提交，不能把工作区里的玩家规则带进包。
if ($Commit -cnotmatch '^[0-9a-f]{40}$') { throw '需要完整提交号' }
$rules = Join-Path $Destination 'rules'
if (Test-Path -LiteralPath $rules) { throw "规则目录已存在：$rules" }
$source = 'mods/incontrol/rules'
$found = git -C $Root ls-tree -d --name-only $Commit -- $source
if ($LASTEXITCODE -ne 0) { throw "无法检查提交 $Commit" }
if (!$found) { $source = 'rules' }

# 从子树根导出，旧布局和新布局在包里都落到 rules/。
$dest = (New-Item -ItemType Directory -Path $rules -ErrorAction Stop).FullName
$zip = Join-Path $dest "$([guid]::NewGuid()).zip"
try {
    # 子树不含根 .gitattributes，避免 Windows 取包把 LF 转成 CRLF。
    git -C $Root -c core.autocrlf=false archive --format=zip -o $zip "${Commit}:$source"
    if ($LASTEXITCODE -ne 0) { throw "无法从提交 $Commit 提取 $source" }
    [IO.Compression.ZipFile]::ExtractToDirectory($zip, $dest)
} finally {
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
}
