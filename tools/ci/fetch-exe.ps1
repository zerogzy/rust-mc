# 取 CI 编好的 exe 到本机跑（截图自测、总验收、跑分），不用在本机编 release。用 PowerShell 7（pwsh）跑：
#
#   pwsh -NoProfile -File tools/ci/fetch-exe.ps1 -Commit (git rev-parse HEAD) [-Worktree <仓库目录>] [-WaitMinutes 45] [-Pdb]
#
#   -Commit       完整的 40 位哈希。这个提交要推到 GitHub 过，而且 ci.yml 里有「上传 exe」那一步
#   -Worktree     用哪个 worktree 的 run\ 和 shaders\vanilla\，默认是脚本所在的仓库
#   -WaitMinutes  CI 还没编完时最多等多久，0 是不等
#   -Pdb          连 pdb 一起取（崩溃时回溯里要行号才用得着，比 exe 还大）
#
# 只等 release 那个 job，不等测试：测试没过、没跑完时照样取，会说一声。全量测试过没过另外看。
#
# 取到 <Worktree>\target\ci-exe\<哈希前 12 位>\：
#   - 工作区里所有 bin 的 exe、engine.dll、标准库的 dll、全部模组的 dll（核对提交和 SHA256）；
#     模组的 dll 在 exe 旁边，--mods 找得到；要按目录装的，自己从这里复制到 <游戏目录>\mods\
#   - 这个提交的 shaders\、rules\ 和测试视图用的数据（从 git 里取，worktree 里没提交的改动不算）；
#   - shaders\vanilla\，从 worktree 复制（不进 git）。
# 客户端看到 exe 旁边有 shaders\、rules\ 就用旁边的（crates/client/src/paths.rs）；游戏目录默认是编译时的源码目录，CI 上的
# 那个本机没有，所以一定要带 --game-dir。net_acceptance 用环境变量 RMC_GAME_DIR。怎么跑，取完会打印出来。
# 已经取过的核对一遍接着用。目录用完自己删，CI 上只留 3 天。
#
# 退出码：0 是取好了，别的都是没取到（哈希不对、没推、没有运行、编译没过、没上传、过期、下载坏了、worktree 里缺文件）。

#Requires -Version 7
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Commit,
    [string]$Worktree = (Join-Path $PSScriptRoot '..\..'),
    [ValidateRange(0, 600)][int]$WaitMinutes = 45,
    [switch]$Pdb
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()
$repo = 'zerogzy/rust-mc'
$job = 'release'

function Stop-Fetch([string]$Why) {
    [Console]::Error.WriteLine("fetch-exe.ps1：$Why")
    exit 1
}
function Write-Status([string]$Text) { [Console]::Error.WriteLine("[$(Get-Date -Format HH:mm:ss)] $Text") }

# gh 偶尔连不上，试三次；还不行就报错，不当成"没有"
function Invoke-GhJson([string[]]$GhArgs) {
    for ($i = 1; ; $i++) {
        $o = & gh @GhArgs 2>&1
        if ($LASTEXITCODE -eq 0) { return ($o | Out-String | ConvertFrom-Json) }
        if ($i -ge 3) { Stop-Fetch "gh $($GhArgs -join ' ') 失败：$($o | Out-String)" }
        Start-Sleep -Seconds 5
    }
}

# ---------- 输入 ----------
if ($Commit -cnotmatch '^[0-9a-f]{40}$') { Stop-Fetch "-Commit 要是完整的 40 位小写哈希（git rev-parse HEAD），现在是「$Commit」" }
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { Stop-Fetch '没有 gh（GitHub CLI）' }
if (-not (Test-Path -LiteralPath (Join-Path $Worktree 'crates\client\Cargo.toml'))) { Stop-Fetch "-Worktree 不是这个仓库的根目录：$Worktree" }
$root = (Get-Item -LiteralPath $Worktree).FullName.TrimEnd('\')
git -C $root cat-file -e "$Commit^{commit}" 2>$null
if ($LASTEXITCODE -ne 0) { Stop-Fetch "本机仓库里没有提交 $Commit（要取别人的，先 git fetch）" }
if (-not (Test-Path -LiteralPath "$root\run" -PathType Container)) { Stop-Fetch "没有 $root\run：先从主工作区复制要用的运行文件" }
if (-not (Get-ChildItem -LiteralPath "$root\shaders\vanilla" -File -ErrorAction SilentlyContinue)) {
    Stop-Fetch "$root\shaders\vanilla\ 没有或是空的：先从主工作区复制过去（只复制）"
}

$dir = Join-Path $root "target\ci-exe\$($Commit.Substring(0, 12))"

# 目录里的 exe 是不是这个提交的、一个不多一个不少、没坏
function Get-Damage([string]$At) {
    if (-not (Test-Path -LiteralPath "$At\commit.txt") -or -not (Test-Path -LiteralPath "$At\sha256.txt")) { return '缺 commit.txt 或 sha256.txt' }
    $is = "$(Get-Content -LiteralPath "$At\commit.txt" -TotalCount 1)".Trim()
    if ($is -ne $Commit) { return "里面写的提交是 $is" }
    $want = @(Get-Content -LiteralPath "$At\sha256.txt" | Where-Object { $_ } | Sort-Object)
    if (-not $want.Count) { return 'sha256.txt 是空的' }
    $have = @(Get-ChildItem -LiteralPath $At -File | Where-Object Extension -in '.exe', '.dll' | ForEach-Object { "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash) $($_.Name)" } | Sort-Object)
    if (($want -join "`n") -ne ($have -join "`n")) { return 'exe、dll 和 sha256.txt 对不上' }
    ''
}

# ---------- 找 CI 上传的 ----------
# 一个提交可能有几次运行（推了两个分支、重跑）。哪一次有上传的就用哪一次，几次都是同一份代码。
function Find-Artifact([string]$Name) {
    $deadline = (Get-Date).AddMinutes($WaitMinutes)
    # 刚推完约一分钟才查得到运行
    $appear = (Get-Date).AddMinutes([math]::Min(5, $WaitMinutes))
    $said = ''
    while ($true) {
        $runs = @(Invoke-GhJson @('run', 'list', '-R', $repo, '--workflow', 'ci.yml', '--commit', $Commit, '--json', 'databaseId,headBranch,status,conclusion'))
        $why = [Collections.Generic.List[string]]::new()
        $busy = $false
        foreach ($r in $runs) {
            $id = $r.databaseId
            $found = @((Invoke-GhJson @('api', "repos/$repo/actions/runs/$id/artifacts?per_page=100")).artifacts | Where-Object { $_.name -eq $Name })
            $good = @($found | Where-Object { -not $_.expired })
            if ($good.Count) { return [pscustomobject]@{ Run = $r; File = $good[0] } }
            if ($found.Count) { $why.Add("运行 $id（$($r.headBranch)）上传的已经过期"); continue }
            $jobs = @((Invoke-GhJson @('run', 'view', "$id", '-R', $repo, '--json', 'jobs')).jobs | Where-Object { $_.name -eq $job })
            if ($r.status -ne 'completed' -and (-not $jobs.Count -or $jobs[0].status -ne 'completed')) {
                $busy = $true
                $why.Add("运行 $id（$($r.headBranch)）的 $job 还没编完")
            } elseif (-not $jobs.Count -or $jobs[0].conclusion -ne 'success') {
                $why.Add("运行 $id（$($r.headBranch)）的 $job 没过：$(if ($jobs.Count) { $jobs[0].conclusion } else { $r.conclusion })")
            } else {
                $why.Add("运行 $id（$($r.headBranch)）编过了，但没有上传 $Name（那个提交的 ci.yml 里没有这一步、是 -mut-ci 分支，或者上传失败）")
            }
        }
        if (-not $runs.Count) {
            $why.Add('这个提交在 GitHub 上没有 CI 运行（没推，或者分支名不在 ci.yml 的触发范围里）')
            $busy = (Get-Date) -lt $appear
        }
        $text = $why -join '；'
        if (-not $busy) { Stop-Fetch $text }
        if ((Get-Date) -ge $deadline) { Stop-Fetch "等了 $WaitMinutes 分钟：$text" }
        if ($text -ne $said) { Write-Status "等着：$text"; $said = $text }
        Start-Sleep -Seconds 30
    }
}

# 上传的 zip 的下载地址：GitHub 用一次跳转给出，带签名，几分钟就过期。令牌只发给 api.github.com，不跟着跳转走
function Get-SignedUrl([long]$Id) {
    $token = gh auth token
    if ($LASTEXITCODE -ne 0) { Stop-Fetch 'gh 没有登录（gh auth login）' }
    $h = [Net.Http.HttpClientHandler]::new()
    $h.AllowAutoRedirect = $false
    $c = [Net.Http.HttpClient]::new($h)
    try {
        $q = [Net.Http.HttpRequestMessage]::new('Get', "https://api.github.com/repos/$repo/actions/artifacts/$Id/zip")
        $q.Headers.Authorization = [Net.Http.Headers.AuthenticationHeaderValue]::new('Bearer', $token)
        $q.Headers.UserAgent.ParseAdd('fetch-exe')
        $a = $c.SendAsync($q).GetAwaiter().GetResult()
        if (-not $a.Headers.Location) { throw "没有给下载地址（HTTP $([int]$a.StatusCode)）" }
        $a.Headers.Location.AbsoluteUri
    } finally { $c.Dispose() }
}

# 分块同时下。每条连接只有 0.3～0.4 MB/s（2026-12-28 实测），gh run download 只用一条，两百多 MB 要 11 分钟
function Save-Zip($File, [string]$Zip) {
    $size = [long]$File.size_in_bytes
    $chunk = 8MB
    $todo = @(for ($at = 0L; $at -lt $size; $at += $chunk) { [pscustomobject]@{ At = $at; Len = [math]::Min($chunk, $size - $at); Path = "$Zip.$at" } })
    $all = $todo
    for ($try = 1; $todo.Count; $try++) {
        if ($try -gt 5) { Stop-Fetch "下载了五遍还缺 $($todo.Count) 块" }
        $url = Get-SignedUrl $File.id
        $todo | ForEach-Object -ThrottleLimit 16 -Parallel {
            curl.exe -s -f --connect-timeout 20 --max-time 240 -r "$($_.At)-$($_.At + $_.Len - 1)" -o $_.Path $using:url
        }
        $todo = @($todo | Where-Object { -not (Test-Path -LiteralPath $_.Path) -or (Get-Item -LiteralPath $_.Path).Length -ne $_.Len })
    }
    $o = [IO.File]::Create($Zip)
    try {
        foreach ($p in $all) {
            $i = [IO.File]::OpenRead($p.Path)
            try { $i.CopyTo($o) } finally { $i.Dispose() }
            Remove-Item -LiteralPath $p.Path
        }
    } finally { $o.Dispose() }
    $is = 'sha256:' + (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($is -ne $File.digest) { Stop-Fetch "下载的 zip 坏了：是 $is，GitHub 上是 $($File.digest)" }
}

function Save-Artifact([string]$Name, [string]$To) {
    $found = Find-Artifact $Name
    $run = $found.Run
    Write-Status "从运行 $($run.databaseId)（$($run.headBranch)）下载 $Name"
    if ($run.status -ne 'completed') { Write-Status '注意：这次运行的测试还没跑完' }
    elseif ($run.conclusion -ne 'success') { Write-Status "注意：这次运行的结论是 $($run.conclusion)，测试那一半没过" }
    $t = Get-Date
    $zip = Join-Path $To 'artifact.zip'
    Save-Zip $found.File $zip
    Expand-Archive -LiteralPath $zip -DestinationPath $To
    Remove-Item -LiteralPath $zip
    $mb = (Get-ChildItem -LiteralPath $To -File | Measure-Object Length -Sum).Sum / 1MB
    Write-Status ('下载完，解开后 {0:F0} MB，{1:F0} 秒' -f $mb, ((Get-Date) - $t).TotalSeconds)
}

# ---------- 取、摆好 ----------
$part = "$dir.part-$PID"
try {
    if (Test-Path -LiteralPath $dir) {
        $bad = Get-Damage $dir
        if ($bad) { Stop-Fetch "$dir 已经在了，但是$bad；看一眼里面，不要了就删掉再取" }
        Write-Status "已经取过，核对无误，接着用 $dir"
    } else {
        New-Item -ItemType Directory -Path $part | Out-Null
        Save-Artifact "exe-$Commit" $part
        $bad = Get-Damage $part
        if ($bad) { Stop-Fetch "下载的不对：$bad" }

        # 测试视图用的数据照仓库里的路径摆（paths::test_data），旧提交里没有的就不带
        $data = @('crates/client/testdata', 'crates/shaderpack/tests/data', 'crates/world/tests/data/structures-pack')
        $data = @($data | Where-Object { git -C $root ls-tree --name-only $Commit -- $_ })
        $zip = "$part\data.zip"
        git -C $root archive --format=zip -o $zip $Commit -- shaders @data
        if ($LASTEXITCODE -ne 0) { Stop-Fetch "从提交 $Commit 里取着色器和测试数据失败" }
        Expand-Archive -LiteralPath $zip -DestinationPath $part
        Remove-Item -LiteralPath $zip
        & "$PSScriptRoot/export-rules.ps1" -Root $root -Commit $Commit -Destination $part
        Copy-Item -LiteralPath "$root\shaders\vanilla" -Destination "$part\shaders\vanilla" -Recurse
        # 都齐了才换成正式的名字，半途失败不会留下看着能用的目录
        Move-Item -LiteralPath $part -Destination $dir
    }
    if ($Pdb -and -not (Test-Path -LiteralPath "$dir\client.pdb")) {
        New-Item -ItemType Directory -Path $part | Out-Null
        Save-Artifact "pdb-$Commit" $part
        Move-Item -Path "$part\*.pdb" -Destination $dir
    }
} finally {
    if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Recurse -Force }
}

@"
提交 $Commit 的 exe 在 $dir
怎么跑（PowerShell；跑之前照旧拿 e2e.lock）：
  截图自测：& '$dir\client.exe' --game-dir '$root\run' --offscreen --preset 上次 --ui-test <视图> --out <图片>
  总验收：  `$env:RMC_GAME_DIR = '$root\run'; & '$dir\net_acceptance.exe' quic
  客户端跑分：pwsh tools/bench/bench.ps1 -NewExe '$dir\client.exe' …（认得这个目录，自己带 --game-dir）
  服务器：  & '$dir\server.exe' <服务器目录>
  别的（crowd_bench、bench_worldgen、bench_hooks、server_bench……）直接跑；phys_bench 要加 --out <目录>
"@
