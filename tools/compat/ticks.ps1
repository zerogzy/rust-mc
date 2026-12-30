# 真的客户端里，走桥的模组每刻的事件收到几次（compat-bridge-players / 同一个进程里跟着服务端的客户端 / 真的单人世界）。
#
#   pwsh tools/compat/ticks.ps1 -Exe <client.exe 所在目录> -Game <目录> -Jar <rmc_test_events.jar> -Mode single|dedicated -Out <目录>
#
# -Game 是当模板的游戏目录：java-home.txt、presets/上次.json。复制一份到临时目录里跑，不动原来的。
# -Jar 是 jvmbridge 编测试时打的，在 cargo 的 OUT_DIR 里。
# 自己编的 client.exe（不是 CI 给的）动态链接 std，跑之前把 `rustc --print target-libdir` 加进 PATH，不然一声不响就退出。
# 单人走默认选项（服务端在自己的线程上）；专用服务器再起一个 server.exe，客户端连进去，两边都装这个模组。
# 从进了世界以后的某一刻起数 40 刻：server.post 每刻正好一次、都在服务端线程组里，两次之间 server.pre、level.pre、level.post 各一次。
# 对得上退出码 0；对不上、进不了世界、没等到都是 1。只结束自己起的进程。
param(
    [Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Game, [Parameter(Mandatory)][string]$Jar,
    [ValidateSet('single', 'dedicated')][string]$Mode = 'single', [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
$need = 40
$client = Join-Path $Exe 'client.exe'; $server = Join-Path $Exe 'server.exe'
foreach ($p in @($client, $Game, $Jar) + $(if ($Mode -eq 'dedicated') { $server })) { if (-not (Test-Path $p)) { "没有 $p"; exit 1 } }
$running = @()
New-Item -ItemType Directory -Force $Out | Out-Null
$work = Join-Path $env:TEMP "rmc-test-ticks-$PID"
foreach ($side in 'client', 'server') {
    Copy-Item -Recurse $Game (Join-Path $work $side)
    $mods = Join-Path $work "$side\mods"
    if (Test-Path $mods) { Remove-Item -Recurse -Force $mods }
    New-Item -ItemType Directory -Force $mods | Out-Null
    Copy-Item $Jar $mods
}

# 在 .NET 自己的读线程上收：Register-ObjectEvent 的脚本块要等这边空下来才跑，先后也会乱
Add-Type -TypeDefinition @'
public static class RmcTake {
    public static void From(System.Diagnostics.Process p, System.Collections.Concurrent.ConcurrentQueue<string> to) {
        System.Diagnostics.DataReceivedEventHandler take = (s, e) => { if (e.Data != null) to.Enqueue(e.Data); };
        p.OutputDataReceived += take;
        p.ErrorDataReceived += take;
    }
}
'@

function Start-Game([string]$File, [string[]]$Arguments, [string]$Name) {
    $i = [Diagnostics.ProcessStartInfo]::new($File)
    $Arguments | ForEach-Object { $i.ArgumentList.Add($_) }
    $i.WorkingDirectory = $work
    $i.RedirectStandardInput = $i.RedirectStandardOutput = $i.RedirectStandardError = $true
    $i.StandardOutputEncoding = $i.StandardErrorEncoding = $i.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $i.UseShellExecute = $false
    $g = [Diagnostics.Process]::new(); $g.StartInfo = $i
    $lines = [Collections.Concurrent.ConcurrentQueue[string]]::new()
    [RmcTake]::From($g, $lines)
    [void]$g.Start(); $g.BeginOutputReadLine(); $g.BeginErrorReadLine()
    [pscustomobject]@{ P = $g; Lines = $lines; Name = $Name }
}

# 从第 $From 行起等一行
function Wait-Line($G, [string]$Pattern, [int]$From = 0, [int]$Seconds = 60) {
    $end = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $end) {
        $all = $G.Lines.ToArray()
        for ($k = $From; $k -lt $all.Count; $k++) { if ($all[$k] -match $Pattern) { return $all[$k] } }
        if ($G.P.HasExited) { break }
        Start-Sleep -Milliseconds 50
    }
    throw "$($G.Name) 没等到 $Pattern"
}

# 给测试视图一条命令，返回它答的
function Ask($G, [string]$Line) {
    $n = $G.Lines.Count
    $G.P.StandardInput.WriteLine($Line); $G.P.StandardInput.Flush()
    $r = (Wait-Line $G '^@@\{' $n 20).Substring(2) | ConvertFrom-Json
    if ($r.error) { throw "$Line：$($r.error)" }
    $r
}

# 一边的日志从第 $From 行起，头一个完整的刻开始数 $need 刻；返回对不上的地方，空的就是都对
function Get-Wrong($G, [int]$From) {
    $wrong = @(); $first = $null; $seen = @{}; $done = 0
    $all = $G.Lines.ToArray()
    for ($k = $From; $k -lt $all.Count -and $done -lt $need; $k++) {
        if ($all[$k] -match '@@ tick (server\.pre|level\.pre|level\.post)$') { $seen[$Matches[1]]++; continue }
        if ($all[$k] -notmatch '@@ tick server\.post (\d+) (\w+)') { continue }
        $tick = [int]$Matches[1]
        if ($Matches[2] -ne 'true') { $wrong += "第 $tick 刻不在服务端线程组里" }
        if ($null -eq $first) { $first = $tick; $seen = @{}; continue }
        $done++
        if ($tick -ne $first + $done) { $wrong += "第 $done 次 server.post 是第 $tick 刻，应是第 $($first + $done) 刻" }
        foreach ($e in 'server.pre', 'level.pre', 'level.post') { if ($seen[$e] -ne 1) { $wrong += "第 $tick 刻的 $e 有 $([int]$seen[$e]) 次" } }
        $seen = @{}
    }
    if ($done -lt $need) { $wrong += "只数到 $done 刻" }
    else { Write-Host "$($G.Name)：第 $($first + 1)～$($first + $need) 刻，server.post $done 次，对不上的 $($wrong.Count) 处" }
    $wrong
}

$bad = $false
try {
    $common = @('--offscreen', '--size', '640x360', '--view', '4', '--lod', '0', '--preset', '上次', '--game-dir', (Join-Path $work 'client'))
    if ($Mode -eq 'dedicated') {
        "server-ip=127.0.0.1`nserver-port=0`nrmc-websocket-port=0`nwhite-list=false`nonline-mode=false`nlevel-type=minecraft:flat`nview-distance=4`nspawn-protection=0`n" |
            Set-Content -NoNewline (Join-Path $work 'server\server.properties')
        $s = Start-Game $server @((Join-Path $work 'server')) '服务器进程'; $running += $s
        $port = [regex]::Match((Wait-Line $s 'QUIC 听 '), 'QUIC 听 [^，]*:(\d+)').Groups[1].Value
        $c = Start-Game $client ($common + @('--ui-test', 'accept:Bob')) '客户端进程'; $running += $c
        $end = (Get-Date).AddSeconds(60)
        do { Start-Sleep -Milliseconds 300; $st = Ask $c 'state 0 63 0' } until ($st.page -match 'title' -or (Get-Date) -gt $end)
        [void](Ask $c "join quic://127.0.0.1:$port")
    } else {
        # 测试视图平常不把服务端放到自己的线程上，这里要和平常玩一样
        $c = Start-Game $client ($common + @('--server-thread', '--ui-test', 'accept:solo')) '客户端进程'; $running += $c
    }
    $end = (Get-Date).AddSeconds(60)
    do { Start-Sleep -Milliseconds 300; $st = Ask $c 'state 0 63 0' } until (($st.in_world -and $st.here -and $st.link -in 'joined') -or (Get-Date) -gt $end)
    if (-not $st.in_world) { throw '60 秒没有进世界' }
    # 走世界的那一边数；连着专用服务器的客户端一次也不该收到
    $judge = if ($Mode -eq 'dedicated') { $s } else { $c }
    $from = $judge.Lines.Count
    # 多等两刻，头一个可能不完整。20 秒还不够就照数到的报
    $end = (Get-Date).AddSeconds(20)
    do { Start-Sleep -Milliseconds 50 } until ((@($judge.Lines.ToArray() | Select-Object -Skip $from) -match '@@ tick server\.post').Count -ge $need + 2 -or (Get-Date) -gt $end)
    $wrong = @(Get-Wrong $judge $from)
    if ($Mode -eq 'dedicated') {
        $extra = @($c.Lines.ToArray() -match '@@ tick (server|level)').Count
        Write-Host "客户端进程：服务端、世界的每刻事件 $extra 次"
        if ($extra) { $wrong += "客户端进程收到了 $extra 次" }
    }
    $wrong; $bad = $wrong.Count -gt 0
    $c.P.StandardInput.WriteLine('quit')
} catch { "出错：$_"; $bad = $true } finally {
    Start-Sleep 1
    foreach ($g in $running) {
        if (-not $g.P.HasExited -and $g.Name -eq '服务器进程') { $g.P.StandardInput.WriteLine('stop'); [void]$g.P.WaitForExit(10000) }
        if (-not $g.P.HasExited) { [void]$g.P.WaitForExit(5000) }
        if (-not $g.P.HasExited) { $g.P.Kill() }
        $g.Lines.ToArray() | Set-Content (Join-Path $Out "$Mode-$($g.Name).log")
    }
    for ($k = 0; $k -lt 20 -and (Test-Path $work); $k++) { try { Remove-Item -Recurse -Force $work -ErrorAction Stop } catch { Start-Sleep -Milliseconds 500 } }
    if (Test-Path $work) { "没删掉 $work"; $bad = $true }
}
if ($bad) { exit 1 }
