#Requires -Version 7
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath "$PSScriptRoot/../../..").Path
$export = Join-Path $root 'tools/ci/export-rules.ps1'
$templates = 'mods/incontrol/rules'
$names = 'spawn', 'loot', 'breakevents', 'placeevents', 'leftclicks', 'rightclicks', 'effects'
$files = @($names | ForEach-Object { "$_.json" })

function Assert-RuleFiles($Directory, $Expected) {
    $actual = @(Get-ChildItem -LiteralPath $Directory -Force -Name)
    if (Compare-Object -CaseSensitive @($Expected.Keys) $actual) {
        throw "$Directory 文件清单不符：$actual"
    }
    foreach ($name in $Expected.Keys) {
        $path = Join-Path $Directory $name
        $bytes = [IO.File]::ReadAllBytes($path)
        if (($bytes -join ',') -cne ($Expected[$name] -join ',')) {
            throw "$path 字节不符"
        }
    }
}

function Invoke-FixtureGit {
    git -C $repo -c user.name=Test -c user.email=test@example.invalid `
        -c core.autocrlf=false -c commit.gpgSign=false -c core.hooksPath=disabled @args
    if ($LASTEXITCODE -ne 0) { throw "git $args 失败" }
}

# incontrol-rule-templates / 模板位置与取包 / 当前模板
$tracked = @(git -C $root ls-files -- rules $templates)
if ($LASTEXITCODE -ne 0) { throw 'git ls-files 失败' }
$paths = @($files | ForEach-Object { "$templates/$_" })
if (Compare-Object -CaseSensitive $paths $tracked) { throw "跟踪的模板不符：$tracked" }
$current = @{}
$legacy = @{}
foreach ($file in $files) {
    $current[$file] = [byte[]](0x5B, 0x5D, 0x0A)
    $legacy[$file] = [Text.Encoding]::UTF8.GetBytes("[`"$file`"]`n")
}
Assert-RuleFiles (Join-Path $root $templates) $current

if ($env:GIT_DIR -or $env:GIT_WORK_TREE -or $env:GIT_INDEX_FILE -or $env:GIT_OBJECT_DIRECTORY) {
    throw 'Git 环境变量会干扰临时仓库'
}
$target = Join-Path $root 'target'
[void][IO.Directory]::CreateDirectory($target)
if ((Get-Item -LiteralPath $target -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'target 不能是链接'
}
$target = (Resolve-Path -LiteralPath $target).Path
$leaf = "rmc-test-incontrol-$([guid]::NewGuid().ToString('N'))"
$temp = (New-Item -ItemType Directory -Path (Join-Path $target $leaf)).FullName
try {
    $repo = (New-Item -ItemType Directory -Path "$temp/repo").FullName
    Invoke-FixtureGit init --quiet
    [void][IO.Directory]::CreateDirectory("$repo/rules")
    foreach ($file in $files) { [IO.File]::WriteAllBytes("$repo/rules/$file", $legacy[$file]) }
    Invoke-FixtureGit add -f -- rules
    Invoke-FixtureGit commit --quiet -m legacy
    $oldCommit = Invoke-FixtureGit rev-parse HEAD

    [void][IO.Directory]::CreateDirectory("$repo/mods/incontrol")
    if ((Resolve-Path -LiteralPath "$repo/rules").Path -cne (Join-Path $target "$leaf/repo/rules")) { throw '源目录不符' }
    Move-Item -LiteralPath "$repo/rules" -Destination "$repo/$templates"
    foreach ($file in $files) { [IO.File]::WriteAllBytes("$repo/$templates/$file", $current[$file]) }
    Invoke-FixtureGit add -A -f -- rules $templates
    Invoke-FixtureGit commit --quiet -m current
    $newCommit = Invoke-FixtureGit rev-parse HEAD
    [IO.File]::WriteAllText("$repo/$templates/spawn.json", '[1]')
    [IO.File]::WriteAllText("$repo/$templates/local.json", '[2]')
    & $export -Root $repo -Commit $newCommit -Destination "$temp/current"
    Assert-RuleFiles "$temp/current/rules" $current

    # incontrol-rule-templates / 模板位置与取包 / 旧提交
    & $export -Root $repo -Commit $oldCommit -Destination "$temp/legacy"
    Assert-RuleFiles "$temp/legacy/rules" $legacy

    # incontrol-rule-templates / 模板位置与取包 / 已有规则
    [void][IO.Directory]::CreateDirectory("$temp/existing/rules")
    $custom = [Text.Encoding]::UTF8.GetBytes("[{`"用户`":true}]`r`n")
    [IO.File]::WriteAllBytes("$temp/existing/rules/spawn.json", $custom)
    $rejected = $false
    try { & $export -Root $repo -Commit $newCommit -Destination "$temp/existing" }
    catch {
        if ($_.Exception.Message -notmatch '规则目录已存在') { throw }
        $rejected = $true
    }
    if (!$rejected) { throw '已有规则目录时应拒绝提取' }
    Assert-RuleFiles "$temp/existing/rules" @{ 'spawn.json' = $custom }
} finally {
    $resolved = (Resolve-Path -LiteralPath $temp).Path
    if ($resolved -cne (Join-Path $target $leaf) -or $leaf -cnotmatch '^rmc-test-incontrol-[0-9a-f]{32}$' -or
        (Get-Item -LiteralPath $target, $resolved -Force | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint })) {
        throw "拒绝清理未经确认的目录：$resolved"
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
