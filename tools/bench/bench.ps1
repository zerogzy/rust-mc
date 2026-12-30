# 两个 exe 交替跑分，输出能直接贴进 bench.md 的表（docs/review-and-testing.md「性能怎么判定」，踩坑记录里跑分的几条）。
# 用 PowerShell 7（pwsh）跑：
#
#   pwsh tools/bench/bench.ps1 -BaseExe <对照 exe> -BaseLabel <名字> -NewExe <改后 exe> -NewLabel <名字> [-Rounds 7] [-BaseArgs '<参数>'] [-NewArgs '<参数>'] ...
#
# 例子：
#   pwsh tools/bench/bench.ps1 -BaseExe ..\rust-mc-wt\main\target\release\bench_hooks.exe -BaseLabel 'main 868bf54' `
#        -NewExe target\release\bench_hooks.exe -NewLabel '分支 1234567' -BaseArgs none -NewArgs none
#   pwsh tools/bench/bench.ps1 -BaseExe ..\rust-mc-wt\main\target\release\client.exe -BaseLabel main `
#        -NewExe target\release\client.exe -NewLabel 分支 -NewArgs '--mods incontrol' -Seconds 10 -Rounds 3
#
# 认哪种基准看 exe 的文件名（两边要一样）：
#   bench_hooks.exe  sim 基准：-BaseArgs、-NewArgs 各点名一种情况（none、empty、ten；不给参数时 bench_hooks 起子进程跑，
#                    子进程不继承高优先级，所以不许）。读输出里 dig、explode、spawn、census、randtick 五项的 ns 数，
#                    多了、少了、有读不懂的行都报错。
#   client.exe       客户端：脚本自己加 --offscreen --bench <Seconds> --preset 上次 --out <临时文件>，读报告里的启动、进世界、
#                    平均帧、p99 帧时间、平均 GPU 时间；还读输出里的"分段 GPU ms"，两边负载不一样（某段中位数差 10% 以上
#                    且超过 0.05 ms）时照样输出表，但以退出码 2 结束，表里写明数字不能比。参数里有 --test-mouse 时
#                    另外比鼠标到提交的中位数和 p99、主线程每帧忙的时间（两边都要带）。
#   别的 exe 名字一律报错：不知道输出怎么读。
#
# 每一次运行：
#   0. 拿本机全局的锁 Global\rmc-bench（另一个 bench.ps1 在跑这一次就等它），这一次跑完就放。
#   1. 先等机器空下来（最多 -WaitMinutes 分钟，超时报错退出）：没有 cargo、rustc、bench_hooks、client 进程；没有可执行文件在
#      本仓库任何一个 worktree（git worktree list）、..\rust-mc-wt\ 下或路径里带 \rmc-test- 的进程（别的 worktree 直接跑的
#      测试程序、cgu1 + fat LTO 的临时 target）；3 秒内全机用掉的 CPU（GetSystemTimes）少于 -QuietCpuSeconds 秒。
#      用户开着游戏（client.exe）时也会一直等，到时间就报错退出，不结束任何进程。
#   2. 钉 P 核、高优先级跑：cmd /d /v:on /c start "" /affinity <掩码> /high /wait /b <exe> <参数> & exit !errorlevel!
#      （cmd /c start /wait 这个 cmd 进程的退出码总是 0，exe 的退出码在 ERRORLEVEL 里，后半句把它带出来）。掩码默认 FFF（逻辑核 0～11），只认本机的 i5-14600KF
#      （20 个逻辑核）；别的机器要用 -Affinity 明确给出 P 核的掩码。跑起来以后查一次子进程的亲和性和优先级，对不上就结束它
#      （按 PID，只结束自己启动的）并报错退出。
#   3. 退出码不是 0、超过 -RunTimeoutSeconds、输出里读不出数字，都报错退出。
#   4. 跑完立刻再按第 1 步查一次进程：查到了（跑的过程中开始的编译、测试程序），这一轮作废。跑的过程中后台平均占了几个核
#      （前后两次 GetSystemTimes 之差减去 exe 自己用的 CPU）逐轮记进输出，只记录、不作废：中途开始又中途结束的负载靠它看出来。
#
# 交替：每轮先跑哪边，看已有的有效轮里哪种顺序少（一样多先跑对照），作废补跑以后两种顺序也各占一半。跑完时查到别的负载的轮，和任何一项是这个 exe 各轮中位数 2 倍以上（量级翻倍）的轮，
# 整轮作废、补跑，一共最多补 -Rounds 轮，补完还不够就报错退出。作废的轮和原因在输出里列出来。
#
# 客户端的额外检查：两边的仓库根目录（-BaseRoot、-NewRoot；不给就按 <根>\target\release\client.exe 推，推不出来报错；
# 推得出来时给的要和推出来的一样）下 run\presets\上次.json 要有、内容要一样；shaders\vanilla\ 要有、各文件的 SHA256 要一样；
# run\mods\ 里的 jar（名字和 SHA256）要一样。每次运行后 上次.json 和 run\options.json 的修改时间不能变。输出里有
# "忽略未知参数"（参数拼错了，客户端照样跑）就报错。客户端的根目录是编译时的源码目录，不是 exe 放在哪（踩坑记录「用
# worktree 编的 main 客户端」），用 worktree 编的要先把这几样复制过去。
# CI 编的（tools/ci/fetch-exe.ps1 取到 <根>\target\ci-exe\<哈希>\ 的，旁边有 shaders\、rules\）：根目录也推得出来，
# shaders\vanilla\ 查 exe 旁边的那份，脚本自己加 --game-dir <根>\run。
# 两种基准都在跑完后再算一次两个 exe 的 SHA256，跑的过程中被重新编译过就不出结论。
#
# -World <模板世界的目录>（只有客户端能用）：要量的东西得先摆好时用（一片旗帜、一个村庄）。目录名要以 rmc-test- 开头、里面有
# world.json。跑分照旧不读写谁的存档：每一次运行之前都从模板新复制一份到这一边的 run\saves\rmc-test-<进程号>-bench\，脚本自己
# 加 --world 指它，所以哪次运行都看不到上一次存下的东西；跑完（包括报错退出）删掉。模板本身不改，跑完再算一次内容，变了就不出结论。
# 参数里照旧不许自己写 --world。
#
# 输出：进度写到标准错误，最后的 Markdown 写到标准输出；给了 -Out 就同时写进那个文件（文件不能已经存在）。
# Markdown 里的路径写成相对主工作区上一级目录的（rust-mc\target\...、rust-mc-wt\main\target\...），系统临时目录写成 %TEMP%\，
# 贴进 bench.md 推到公开仓库时不带本机的用户目录。
# 拿不准的输入（参数缺了、路径不存在、两个 exe 一样、参数里有 cmd 的特殊字符、读不出数字……）一律非 0 退出。

#Requires -Version 7
# CmdletBinding：拼错的参数名（-Roundz）直接报错，不被默默吞掉。
[CmdletBinding()]
param(
    [string]$BaseExe,
    [string]$BaseLabel,
    [string]$NewExe,
    [string]$NewLabel,
    [int]$Rounds = 7,
    [string]$BaseArgs = '',
    [string]$NewArgs = '',
    [double]$Seconds = 10,
    [string]$BaseRoot,
    [string]$NewRoot,
    [string]$World,
    [string]$Affinity,
    [double]$WaitMinutes = 30,
    # 3 秒内全机忙的 CPU 秒（GetSystemTimes，含中断、DPC 和读不到的系统进程）。2026-12-24 本机没有编译、测试时连采 10 次是
    # 5.1～23.1（开着编辑器、启动器等）；默认 10 约等于后台占 3 个核。编译、测试程序另有按进程的检查，不靠这个数。
    [double]$QuietCpuSeconds = 10,
    [int]$RunTimeoutSeconds = 900,
    [string]$Out
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()

function Stop-Usage([string]$Why) {
    [Console]::Error.WriteLine("bench.ps1：$Why")
    [Console]::Error.WriteLine('用法见 tools/bench/bench.ps1 开头的注释。')
    exit 1
}
# 进度写到标准错误：标准输出只放最后的 Markdown，重定向（> x.md）或被别的程序抓输出时不混在一起
function Write-Status([string]$Text) { [Console]::Error.WriteLine($Text) }

# 本机全局的锁：两个 bench.ps1（比如两个会话）同时跑时，一次只让一个跑 exe，免得两边在同一组核上互相抢。
# 每次运行（等机器空下来、跑、跑完再查）期间拿着，跑完就放，两边的运行交错进行。开头算 SHA256、查 WMI，结尾重算 SHA256，
# 也会占核和磁盘，同样拿着锁做，不和另一个脚本正在跑的 exe 重叠。
$benchMutex = [Threading.Mutex]::new($false, 'Global\rmc-bench')
function Enter-BenchLock {
    $deadline = (Get-Date).AddMinutes($WaitMinutes)
    $said = $false
    while ($true) {
        try {
            if ($benchMutex.WaitOne(15000)) { return }
        } catch {
            # 上一个拿锁的进程没放锁就结束了：锁归我。别的异常照样往外抛。
            if ($_.Exception.GetBaseException() -is [Threading.AbandonedMutexException]) { return }
            throw
        }
        if ((Get-Date) -gt $deadline) { [Console]::Error.WriteLine("bench.ps1：等了 $WaitMinutes 分钟，另一个 bench.ps1 还拿着锁（Global\rmc-bench），不跑了。"); exit 1 }
        if (-not $said) { Write-Status '  等另一个 bench.ps1 跑完这一次'; $said = $true }
    }
}
function Exit-BenchLock { $benchMutex.ReleaseMutex() }

# ---------- 检查输入 ----------
foreach ($pair in @(@('BaseExe', $BaseExe), @('BaseLabel', $BaseLabel), @('NewExe', $NewExe), @('NewLabel', $NewLabel))) {
    if ([string]::IsNullOrWhiteSpace($pair[1])) { Stop-Usage "缺少 -$($pair[0])" }
}
if ($BaseLabel -eq $NewLabel) { Stop-Usage "-BaseLabel 和 -NewLabel 一样（$BaseLabel），表里分不出谁是谁" }
foreach ($l in @($BaseLabel, $NewLabel)) { if ($l -match '[|`\r\n]') { Stop-Usage "名字 $l 里有 | 、反引号或换行，贴进 Markdown 表会乱" } }
if ($Rounds -lt 3 -or $Rounds -gt 50) { Stop-Usage "-Rounds 要在 3～50 之间（现在是 $Rounds）；3 轮以下没有中位数可言" }
if ($Seconds -lt 1 -or $Seconds -gt 600) { Stop-Usage "-Seconds 要在 1～600 之间（现在是 $Seconds）" }
if ($WaitMinutes -le 0) { Stop-Usage '-WaitMinutes 要大于 0' }
if ($QuietCpuSeconds -le 0) { Stop-Usage '-QuietCpuSeconds 要大于 0' }
if ($RunTimeoutSeconds -lt 10) { Stop-Usage '-RunTimeoutSeconds 至少 10' }

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
function Resolve-Exe([string]$Which, [string]$PathText) {
    $p = if ([IO.Path]::IsPathRooted($PathText)) { $PathText } else { Join-Path (Get-Location).Path $PathText }
    if (-not (Test-Path -LiteralPath $p -PathType Leaf)) { Stop-Usage "-$Which 指的文件不存在：$p" }
    $full = (Get-Item -LiteralPath $p).FullName
    if ($full -notmatch '\.exe$') { Stop-Usage "-$Which 不是 .exe：$full" }
    if ($full -match '["%!^&|<>]') { Stop-Usage "-$Which 的路径里有 cmd 的特殊字符（`" % ! ^ & | < >），没法安全地交给 cmd start：$full" }
    $full
}
$baseExeFull = Resolve-Exe 'BaseExe' $BaseExe
$newExeFull = Resolve-Exe 'NewExe' $NewExe
if ($baseExeFull -eq $newExeFull) { Stop-Usage "两边是同一个文件：$baseExeFull" }
$exeName = [IO.Path]::GetFileName($baseExeFull).ToLowerInvariant()
if ([IO.Path]::GetFileName($newExeFull).ToLowerInvariant() -ne $exeName) {
    Stop-Usage "两个 exe 的文件名不一样（$([IO.Path]::GetFileName($baseExeFull)) 和 $([IO.Path]::GetFileName($newExeFull))），不是同一个基准"
}
$kind = switch ($exeName) { 'bench_hooks.exe' { 'sim' } 'client.exe' { 'client' } default { $null } }
if (-not $kind) { Stop-Usage "不认识的基准 $exeName：只认 bench_hooks.exe（sim）和 client.exe（客户端），别的不知道输出怎么读" }
# bench_hooks 每种情况打印的项（crates/bench_hooks/src/main.rs 的 main 末尾），顺序照它
$simItems = @('dig', 'explode', 'spawn', 'census', 'randtick', 'hit', 'hurt')
# 从这里到客户端的检查结束，算 SHA256、查 WMI、编 GetSystemTimes 的声明，都吃 CPU，拿着锁做。中途报错退出时 finally 放锁：
# 在常开的 pwsh 里用 .\bench.ps1 跑时，exit 只结束脚本、不结束进程，不放锁就一直占着。
Enter-BenchLock
try {
# 全机 CPU 忙的时间（所有核的内核 + 用户 − 空闲，秒）。用 GetSystemTimes，不按进程加总：按进程加总时，
# 采样中途退出的进程会把它的全部累计时间从差值里减掉，忙的机器也能算成 0。
Add-Type -Namespace RmcBench -Name Kernel32 -MemberDefinition @'
[DllImport("kernel32.dll", SetLastError = true)]
public static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
'@
$baseHash = (Get-FileHash -LiteralPath $baseExeFull -Algorithm SHA256).Hash
$newHash = (Get-FileHash -LiteralPath $newExeFull -Algorithm SHA256).Hash
if ($baseHash -eq $newHash) { Stop-Usage "两个 exe 内容一模一样（SHA256 $($baseHash.Substring(0, 12))），比不出东西" }

function Split-Args([string]$Which, [string]$Text) {
    if ($Text -match '["''%!^&|<>`]') { Stop-Usage "-$Which 里有引号或 cmd 的特殊字符（`" ' % ! ^ & | < > 反引号）：$Text" }
    $a = @($Text -split '\s+' | Where-Object { $_ -ne '' })
    if ($kind -eq 'sim') {
        # 不给参数时 bench_hooks 起三个子进程各跑一种，子进程不继承 start /high 的高优先级：所以一定要点名一种。
        if ($a.Count -ne 1) { Stop-Usage "-$Which：bench_hooks 要正好一个参数（none、empty、ten；三种都要就分三次跑脚本），现在是「$Text」" }
        if ($a[0] -notin 'none', 'empty', 'ten') { Stop-Usage "-$Which：bench_hooks 不认识 $($a[0])（none、empty、ten）" }
    } else {
        foreach ($x in $a) {
            if ($x -in '--preset', '--out', '--bench', '--offscreen') { Stop-Usage "-$Which 里不要写 $x：脚本自己加，两边要一样" }
            if ($x -eq '--world') { Stop-Usage "-$Which 里不要写 --world：跑分不读写存档；要在摆好的世界里跑，用 -World 给模板" }
            if ($worldGiven -and $x -eq '--world-preset') { Stop-Usage "-$Which 里有 --world-preset，又给了 -World：不知道照哪个" }
        }
        # 远景默认是关的（以前默认 16 + 7 级）：没写就补上，两边负载才一样，也能和以前的数字比
        if ('--view' -notin $a) { $a += '--view', '16' }
        if ('--lod' -notin $a) { $a += '--lod', '7' }
    }
    , $a
}
$worldGiven = $PSBoundParameters.ContainsKey('World')   # 给了空串也算给了，下面报错，不当成没写
$baseArgList = Split-Args 'BaseArgs' $BaseArgs
$newArgList = Split-Args 'NewArgs' $NewArgs

# 模板世界：只查，复制在每次运行之前（Copy-World）
$templateFull = $null
if ($worldGiven) {
    if ($kind -ne 'client') { Stop-Usage '-World 只有客户端能用，bench_hooks 不开存档' }
    if ([string]::IsNullOrWhiteSpace($World)) { Stop-Usage '-World 是空的：要给模板世界的目录' }
    $w = if ([IO.Path]::IsPathRooted($World)) { $World } else { Join-Path (Get-Location).Path $World }
    if (-not (Test-Path -LiteralPath $w -PathType Container)) { Stop-Usage "-World 指的目录不存在：$w" }
    $templateFull = (Get-Item -LiteralPath $w).FullName.TrimEnd('\')
    # 名字的规矩挡住把用户的存档当模板
    if ((Split-Path $templateFull -Leaf) -cnotmatch '^rmc-test-[A-Za-z0-9_-]+$') { Stop-Usage "-World 的目录名要以 rmc-test- 开头，后面只有字母、数字、- 和 _（只认测试世界）：$templateFull" }
    if (-not (Test-Path -LiteralPath (Join-Path $templateFull 'world.json') -PathType Leaf)) { Stop-Usage "-World 的目录里没有 world.json，不是一个世界：$templateFull" }
    if (@(Get-Item -LiteralPath $templateFull -Force) + @(Get-ChildItem -LiteralPath $templateFull -Recurse -Force) | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint }) { Stop-Usage "-World 的目录是链接或里面有链接，复制出来可能还连着别处：$templateFull" }
}

if ($Out) {
    $outFull = if ([IO.Path]::IsPathRooted($Out)) { $Out } else { Join-Path (Get-Location).Path $Out }
    if (Test-Path -LiteralPath $outFull) { Stop-Usage "-Out 的文件已经存在，不覆盖：$outFull" }
    if (-not (Test-Path -LiteralPath (Split-Path $outFull -Parent) -PathType Container)) { Stop-Usage "-Out 的目录不存在：$outFull" }
}

# 亲和性掩码
$cpu = @(Get-CimInstance Win32_Processor)
$cpuName = ($cpu | ForEach-Object { $_.Name.Trim() }) -join ' + '
$logical = ($cpu | Measure-Object NumberOfLogicalProcessors -Sum).Sum
if ($Affinity) {
    if ($Affinity -notmatch '^(0x)?[0-9A-Fa-f]{1,16}$') { Stop-Usage "-Affinity 要是十六进制掩码（比如 FFF），现在是 $Affinity" }
    $mask = [Convert]::ToUInt64(($Affinity -replace '^0x', ''), 16)
    if ($mask -eq 0) { Stop-Usage '-Affinity 不能是 0' }
    if ($logical -lt 64 -and $mask -ge ([uint64]1 -shl $logical)) { Stop-Usage "-Affinity $Affinity 超出了本机的 $logical 个逻辑核" }
} elseif ($cpuName -match 'i5-14600KF' -and $logical -eq 20) {
    $mask = [uint64]0xFFF
} else {
    Stop-Usage "本机是 $cpuName（$logical 个逻辑核），不知道哪些是 P 核：用 -Affinity 给出 P 核的十六进制掩码"
}
$maskHex = $mask.ToString('X')

# 客户端：根目录、预设、模组、原版天空贴图
$presetInfo = $null
if ($kind -eq 'client') {
    function Resolve-Root([string]$Which, [string]$Given, [string]$Exe) {
        # 按 <根>\target\release\client.exe 推；推得出时给的根目录要和它一样（给错了，下面的检查就查到别的目录去了）
        $d = Split-Path $Exe -Parent
        $guess = if ((Split-Path $d -Leaf) -eq 'release' -and (Split-Path (Split-Path $d -Parent) -Leaf) -eq 'target') { Split-Path (Split-Path $d -Parent) -Parent }
        elseif ($d -match '^(.+)\\target\\ci-exe\\[^\\]+$') { $Matches[1] } else { $null }
        if ($Given) {
            if (-not (Test-Path -LiteralPath $Given -PathType Container)) { Stop-Usage "-$Which 不是目录：$Given" }
            $r = (Get-Item -LiteralPath $Given).FullName.TrimEnd('\')
            if ($guess -and $r -ne $guess) { Stop-Usage "-$Which 给的是 $r，可 $Exe 在 $guess\target\ 下：它的根目录应该是 $guess" }
        } elseif ($guess) {
            $r = $guess
        } else {
            Stop-Usage "推不出 $Exe 是哪个源码目录编的（不在 <根>\target\release\ 下）：用 -$Which 给出编它的仓库根目录"
        }
        if (-not (Test-Path -LiteralPath (Join-Path $r 'crates\client\Cargo.toml'))) { Stop-Usage "$r 不像仓库根目录（没有 crates\client\Cargo.toml）" }
        $r
    }
    # 一个目录下全部文件的"相对路径:SHA256"，按路径排序；目录不存在时是空串
    function Get-DirDigest([string]$Dir, [string]$Filter) {
        if (-not (Test-Path -LiteralPath $Dir -PathType Container)) { return '' }
        @(Get-ChildItem -LiteralPath $Dir -Recurse -File -Filter $Filter | Sort-Object FullName | ForEach-Object {
                $_.FullName.Substring($Dir.Length).TrimStart('\') + ':' + (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.Substring(0, 12)
            }) -join ';'
    }
    $baseRootFull = Resolve-Root 'BaseRoot' $BaseRoot $baseExeFull
    $newRootFull = Resolve-Root 'NewRoot' $NewRoot $newExeFull
    # exe 旁边有 shaders\、rules\ 时客户端用旁边的（crates/client/src/paths.rs）；CI 编的，编译时的源码目录本机没有，游戏目录要点名。
    # 返回放 shaders\ 的目录
    function Use-Beside([string]$Which, [string]$Exe, [string]$Root, [ref]$List) {
        $d = Split-Path $Exe -Parent
        $beside = (Test-Path -LiteralPath "$d\shaders" -PathType Container) -and (Test-Path -LiteralPath "$d\rules" -PathType Container)
        if (-not $beside) {
            if ($d -match '\\target\\ci-exe\\') { Stop-Usage "$Exe 旁边没有 shaders\、rules\：用 tools/ci/fetch-exe.ps1 重新取" }
            return $Root
        }
        if ('--game-dir' -in $List.Value) { Stop-Usage "-$Which 里不要写 --game-dir：脚本自己加，指 $Root\run" }
        if ($Root -match '["%!^&|<>]') { Stop-Usage "根目录的路径里有 cmd 的特殊字符：$Root" }
        $List.Value += '--game-dir', (Join-Path $Root 'run')
        $d
    }
    $baseData = Use-Beside 'BaseArgs' $baseExeFull $baseRootFull ([ref]$baseArgList)
    $newData = Use-Beside 'NewArgs' $newExeFull $newRootFull ([ref]$newArgList)
    $presetInfo = [ordered]@{}   # 每次运行后都查修改时间：上次.json 和 options.json（客户端带 --bench 时不该写它们）
    $hashes = @{}
    foreach ($side in @(@('对照', $baseRootFull, $baseData), @('改后', $newRootFull, $newData))) {
        $r = $side[1]
        $pf = Join-Path $r 'run\presets\上次.json'
        if (-not (Test-Path -LiteralPath $pf -PathType Leaf)) { Stop-Usage "$($side[0]) 的 $pf 不存在：先从主工作区复制过去（只复制）" }
        $sv = Join-Path $side[2] 'shaders\vanilla'
        if (-not (Test-Path -LiteralPath $sv -PathType Container)) { Stop-Usage "$($side[0]) 的 $sv\ 不存在：先从主工作区复制过去" }
        $presetInfo[$pf] = (Get-Item -LiteralPath $pf).LastWriteTimeUtc
        $of = Join-Path $r 'run\options.json'
        $presetInfo[$of] = if (Test-Path -LiteralPath $of) { (Get-Item -LiteralPath $of).LastWriteTimeUtc } else { $null }
        $hashes[$side[0]] = (Get-FileHash -LiteralPath $pf -Algorithm SHA256).Hash
        $hashes["$($side[0])vanilla"] = Get-DirDigest $sv '*'
        $hashes["$($side[0])mods"] = Get-DirDigest (Join-Path $r 'run\mods') '*.jar'
    }
    if ($hashes['对照'] -ne $hashes['改后']) { Stop-Usage '两边的 run\presets\上次.json 内容不一样，光影负载不同，数字没法比' }
    if ($hashes['对照vanilla'] -ne $hashes['改后vanilla']) { Stop-Usage '两边的 shaders\vanilla\ 内容不一样（文件或 SHA256 不同）' }
    if ($hashes['对照mods'] -ne $hashes['改后mods']) { Stop-Usage "两边 run\mods\ 里的 jar 不一样（对照：$($hashes['对照mods'])；改后：$($hashes['改后mods'])）" }
    $presetHash = $hashes['对照'].Substring(0, 12)
    if ($templateFull) {
        $templateDigest = Get-DirDigest $templateFull '*'
        $worldCopy = "rmc-test-$PID-bench"
        foreach ($r in $baseRootFull, $newRootFull) {
            $c = Join-Path $r "run\saves\$worldCopy"
            if (Test-Path -LiteralPath $c) { Stop-Usage "$c 已经有了，不知道是谁的，不覆盖" }
        }
        $baseArgList += '--world', $worldCopy
        $newArgList += '--world', $worldCopy
    }
}
} finally {
    Exit-BenchLock
}
function Test-UserFiles {
    if (-not $presetInfo) { return }
    foreach ($f in $presetInfo.Keys) {
        $now = if (Test-Path -LiteralPath $f) { (Get-Item -LiteralPath $f).LastWriteTimeUtc } else { $null }
        if ($now -ne $presetInfo[$f]) { [Console]::Error.WriteLine("bench.ps1：跑完一次以后 $f 的修改时间变了（客户端写了用户的文件），不跑了，查原因"); exit 1 }
    }
}

# ---------- 模板世界 ----------
# 删掉这一边的副本（名字里有本进程的号，开头查过原来没有）
function Remove-World([string]$Root) {
    $c = Join-Path $Root "run\saves\$worldCopy"
    if (Test-Path -LiteralPath $c) { Remove-Item -LiteralPath $c -Recurse -Force -Confirm:$false }
}
# 换一份新的副本：上一次运行可能存过东西
function Copy-World([string]$Root) {
    Remove-World $Root
    $saves = Join-Path $Root 'run\saves'
    New-Item -ItemType Directory -Force -Path $saves | Out-Null
    Copy-Item -LiteralPath $templateFull -Destination (Join-Path $saves $worldCopy) -Recurse -Force
}

# ---------- 等机器空下来 ----------
$worktrees = @(& git -C $repo worktree list --porcelain | Where-Object { $_ -like 'worktree *' } | ForEach-Object { $wt = $_.Substring(9).Replace('/', '\'); [IO.Path]::GetFullPath($wt) })
if ($LASTEXITCODE -ne 0 -or -not $worktrees.Count) { Stop-Usage "列不出 $repo 的 worktree（git worktree list 失败）" }
$watchDirs = @($worktrees + [IO.Path]::GetFullPath((Join-Path $worktrees[0] '..\rust-mc-wt')) | Sort-Object -Unique | ForEach-Object { $_.TrimEnd('\') + '\' })
# 输出里的路径：主工作区上一级目录下的写相对路径，系统临时目录下的写 %TEMP%\，别的照原样
$shownBase = [IO.Path]::GetFullPath((Join-Path $worktrees[0] '..')).TrimEnd('\') + '\'
$shownTemp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\') + '\'
function Format-ShownPath([string]$Path) {
    if ($Path.StartsWith($shownTemp, [StringComparison]::OrdinalIgnoreCase)) { return '%TEMP%\' + $Path.Substring($shownTemp.Length) }
    if ($Path.StartsWith($shownBase, [StringComparison]::OrdinalIgnoreCase)) { return $Path.Substring($shownBase.Length) }
    $Path
}

function Get-Blockers {
    $found = [Collections.Generic.List[string]]::new()
    foreach ($proc in Get-Process) {
        if ($proc.Id -eq $PID) { continue }
        $hit = $proc.ProcessName -in 'cargo', 'rustc', 'bench_hooks', 'client'
        $exePath = $proc.Path
        if (-not $hit -and $exePath) {
            if ($exePath -match '\\rmc-test-') { $hit = $true }
            foreach ($dir in $watchDirs) { if ($exePath.StartsWith($dir, [StringComparison]::OrdinalIgnoreCase)) { $hit = $true; break } }
        }
        if ($hit) { $found.Add("$($proc.ProcessName)($($proc.Id))") }
    }
    , $found.ToArray()
}
# GetSystemTimes 的声明在开头拿锁那段里
function Get-BusyCpuSeconds {
    $idle = 0L; $kernel = 0L; $user = 0L
    if (-not [RmcBench.Kernel32]::GetSystemTimes([ref]$idle, [ref]$kernel, [ref]$user)) { throw 'GetSystemTimes 失败' }
    ($kernel + $user - $idle) / 1e7
}
# 返回跑之前那 3 秒全机用掉的 CPU 秒（记进输出）
function Wait-Quiet {
    $deadline = (Get-Date).AddMinutes($WaitMinutes)
    $last = ''
    while ($true) {
        $b = Get-Blockers
        if (-not $b.Count) {
            $c0 = Get-BusyCpuSeconds; Start-Sleep -Seconds 3; $c1 = Get-BusyCpuSeconds
            $busy = $c1 - $c0
            $b = Get-Blockers
            if (-not $b.Count -and $busy -lt $QuietCpuSeconds) { return $busy }
            $why = if ($b.Count) { "有进程：$($b -join ' ')" } else { "3 秒内全机用了 $([math]::Round($busy, 1)) 秒 CPU（要少于 $QuietCpuSeconds）" }
        } else {
            $why = "有进程：$($b -join ' ')"
        }
        if ((Get-Date) -gt $deadline) {
            [Console]::Error.WriteLine("bench.ps1：等了 $WaitMinutes 分钟机器还没空下来（$why），不跑了。")
            exit 1
        }
        if ($why -ne $last) { Write-Status "  等机器空下来：$why"; $last = $why }
        Start-Sleep -Seconds 15
    }
}

# ---------- 跑一次 ----------
$tmpDir = Join-Path ([IO.Path]::GetTempPath()) "rmc-test-$PID-bench"
if ($tmpDir -match '["%!^&|<>\s]') { Stop-Usage "系统临时目录的路径里有空格或 cmd 的特殊字符，报告路径没法交给 cmd start：$tmpDir" }
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

# cmd（$Parent）起的子进程。只看父进程号不够：父进程号会被复用，别的会话里父进程早已退出的进程，父进程号可能正好等于
# 我的 cmd，所以还要求它不早于 cmd 启动。读不到启动时间的（别的用户、受保护的进程）不算。
function Get-MyChildren([Diagnostics.Process]$Parent, [string]$Name) {
    $since = $Parent.StartTime
    $all = if ($Name) { Get-Process -Name $Name -ErrorAction SilentlyContinue } else { Get-Process }
    @($all | Where-Object {
            $ok = $false
            try { $ok = $_.Parent -and $_.Parent.Id -eq $Parent.Id -and $_.StartTime -ge $since } catch { }
            $ok
        })
}

function Invoke-Once([string]$Exe, [string[]]$ExeArgs, [string]$Root, [int]$Index) {
    $a = @($ExeArgs)
    $report = $null
    if ($kind -eq 'client') {
        $report = Join-Path $tmpDir "run-$Index.json"
        $a += @('--offscreen', '--bench', "$Seconds", '--preset', '上次', '--out', $report)
    }
    $quoted = @($a | ForEach-Object { if ($_ -match '\s') { "`"$_`"" } else { $_ } }) -join ' '
    $cmdLine = "/d /v:on /c start `"`" /affinity $maskHex /high /wait /b `"$Exe`" $quoted & exit !errorlevel!"
    $psi = [Diagnostics.ProcessStartInfo]::new((Join-Path $env:SystemRoot 'System32\cmd.exe'), $cmdLine)
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $psi.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    $psi.WorkingDirectory = if ($Root) { $Root } else { Split-Path $Exe -Parent }
    # 跑的过程中后台占了几个核：前后两次全机忙的 CPU 之差，减去 exe 自己用的，按运行时长折算。只记进输出，不拿来作废
    # （本机不编译时后台就在 1.7～7.7 个核之间跳，编译、测试程序靠跑完再查进程）。没找到 exe 进程时不知道它自己用了多少，记成空。
    $busy0 = Get-BusyCpuSeconds
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $p = [Diagnostics.Process]::Start($psi)
    $child = $null
    try {
        $so = $p.StandardOutput.ReadToEndAsync()
        $se = $p.StandardError.ReadToEndAsync()
        # 查子进程的亲和性和优先级（跑得太快、查不到时记下来，不算错）。cmd 只起这一个子进程：按父进程、启动时间、名字找，
        # 路径读得到时还要和 $Exe 一样。
        $checked = $false
        $until = (Get-Date).AddSeconds(5)
        $exeBase = [IO.Path]::GetFileNameWithoutExtension($Exe)
        while (-not $p.HasExited -and (Get-Date) -lt $until) {
            $c = @(Get-MyChildren $p $exeBase | Where-Object { -not $_.Path -or $_.Path -eq $Exe })
            if ($c.Count) {
                $child = $c[0]
                # 读到过"优先级已是 High、亲和性还是全部核"，可能是 start 建进程时设了优先级、建出来以后才设亲和性，读早了。
                # 对不上就每 50 毫秒重读，1 秒内对上了才算查过；一直对不上才报错；读到一半它退出了，算没查到。
                $rereadUntil = (Get-Date).AddSeconds(1)
                while ($true) {
                    $aff = $null
                    $pri = $null
                    try {
                        $null = $child.Handle   # 拿住句柄：exe 退出以后还要读它用掉的 CPU
                        $child.Refresh()
                        $aff = [uint64]$child.ProcessorAffinity.ToInt64()
                        $pri = "$($child.PriorityClass)"
                    } catch {
                        # 读的时候它刚好退出了：当作没查到。别的原因读不出来，照样报错。
                        if (-not $child.HasExited) { throw }
                    }
                    if ($null -eq $aff) { break }
                    if ($aff -eq $mask -and $pri -eq 'High') { $checked = $true; break }
                    if ((Get-Date) -gt $rereadUntil) {
                        [Console]::Error.WriteLine("bench.ps1：子进程的亲和性是 $($aff.ToString('X'))、优先级是 $pri，1 秒内一直不是 $maskHex、High，钉核没生效，不跑了。")
                        exit 1   # finally 里结束它
                    }
                    $script:rereads++
                    Start-Sleep -Milliseconds 50
                }
                break
            }
            Start-Sleep -Milliseconds 100
        }
        if (-not $p.WaitForExit($RunTimeoutSeconds * 1000)) {
            [Console]::Error.WriteLine("bench.ps1：$Exe 跑了 $RunTimeoutSeconds 秒还没结束，结束它（按 PID），不跑了。")
            exit 1   # finally 里结束它
        }
        $p.WaitForExit()
        $busy1 = Get-BusyCpuSeconds
        $secs = $clock.Elapsed.TotalSeconds
        $bgCores = $null
        if ($child -and $secs -gt 0) {
            try {
                # 写 0.0 不写 0：PowerShell 遇到 Max(0, 小数) 会选 Max(int, int)，把结果四舍五入成整数
                $bgCores = [math]::Max(0.0, ($busy1 - $busy0 - $child.TotalProcessorTime.TotalSeconds) / $secs)
            } catch {
                # 读不到 exe 用掉的 CPU（句柄没拿住、没有权限）：记成空。别的异常照样抛。
                $e = $_.Exception.GetBaseException()
                if ($e -isnot [InvalidOperationException] -and $e -isnot [ComponentModel.Win32Exception]) { throw }
            }
        }
        # exe 退出以后输出管道应该马上关；它起的孙进程还拿着管道时会一直读不完，有上限
        if (-not $so.Wait(30000) -or -not $se.Wait(30000)) {
            [Console]::Error.WriteLine("bench.ps1：$Exe 退出 30 秒后输出还没读完（它起的进程还拿着输出管道？），不跑了。")
            exit 1
        }
    } finally {
        # 不管怎么离开（报错、超时、钉核没生效、Ctrl+C），自己启动的进程都按 PID 结束：先找 cmd 的子进程，再结束 cmd
        if (-not $p.HasExited) {
            $kids = @(Get-MyChildren $p $null)
            if ($child) { $kids += $child }
            foreach ($k in $kids) { if (-not $k.HasExited) { Stop-Process -Id $k.Id -Force -ErrorAction SilentlyContinue } }
            Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
        } elseif ($child -and -not $child.HasExited) {
            Stop-Process -Id $child.Id -Force -ErrorAction SilentlyContinue
        }
    }
    $stdout = $so.Result
    $stderr = $se.Result
    if ($p.ExitCode -ne 0) {
        [Console]::Error.WriteLine("bench.ps1：$(@($Exe) + @($a) -join ' ') 退出码 $($p.ExitCode)。输出的最后几行：")
        ($stdout + "`n" + $stderr) -split "`r?`n" | Where-Object { $_ } | Select-Object -Last 15 | ForEach-Object { [Console]::Error.WriteLine("  $_") }
        exit 1
    }
    # 客户端遇到不认识的参数只打印一句"忽略未知参数"照样跑（crates/client/src/main.rs 的 parse_args）：拼错的参数会让两边跑成一样的
    if ($kind -eq 'client') {
        $ignored = @(($stdout + "`n" + $stderr) -split "`r?`n" | Where-Object { $_ -match '忽略未知参数' })
        if ($ignored.Count) { [Console]::Error.WriteLine("bench.ps1：客户端没认出参数：$($ignored -join '；')"); exit 1 }
    }
    $m = [ordered]@{}
    $stages = [ordered]@{}
    if ($kind -eq 'sim') {
        # 输出要正好是"== 情况 =="加上 simItems 这几项，每项一行；多了、少了、有读不懂的行都报错（bench_hooks 改了输出就要改这里）。
        $case = $null
        $seen = @()
        foreach ($line in $stdout -split "`r?`n") {
            if (-not $line.Trim()) { continue }
            if ($line -match '^== (\S+) ==$') {
                if ($case) { [Console]::Error.WriteLine("bench.ps1：输出里有不止一种情况（$case 之后又有 $($Matches[1])）"); exit 1 }
                $case = $Matches[1]; continue
            }
            if ($line -match '^(\w+)\s+([0-9]+(?:\.[0-9]+)?) (ns/\S+)') {
                if (-not $case) { [Console]::Error.WriteLine("bench.ps1：输出里 $($Matches[1]) 前面没有 == 情况 == 的行，读不懂：$line"); exit 1 }
                if ($simItems -notcontains $Matches[1] -or $seen -contains $Matches[1]) { [Console]::Error.WriteLine("bench.ps1：输出里的 $($Matches[1]) 不认识或重复了：$line"); exit 1 }
                $seen += $Matches[1]
                $m["$case $($Matches[1])（$($Matches[3])）"] = [double]$Matches[2]
                continue
            }
            [Console]::Error.WriteLine("bench.ps1：读不懂 bench_hooks 输出的这一行：$line"); exit 1
        }
        if ($m.Count -and $seen.Count -ne $simItems.Count) { [Console]::Error.WriteLine("bench.ps1：输出里只有 $($seen -join '、')，要有 $($simItems -join '、')"); exit 1 }
        if ($m.Count -and $case -ne $ExeArgs[0]) { [Console]::Error.WriteLine("bench.ps1：参数是 $($ExeArgs[0])，输出里的情况却是 $case"); exit 1 }
    } else {
        if (-not (Test-Path -LiteralPath $report)) { [Console]::Error.WriteLine("bench.ps1：客户端退出码 0，但没写出报告 $report"); exit 1 }
        $j = Get-Content -LiteralPath $report -Raw -Encoding utf8 | ConvertFrom-Json
        Remove-Item -LiteralPath $report -Force
        foreach ($f in @(@('启动到第一帧（startup_ms）', { $j.startup_ms }), @('进世界（enter_ms）', { $j.enter_ms }), @('平均帧（ms）', { $j.summary.frame.avg }), @('p99 帧时间（ms）', { $j.summary.frame.p99 }), @('平均 GPU（ms）', { $j.summary.gpu.avg }))) {
            $v = & $f[1]
            if ($null -eq $v -or "$v" -notmatch '^[0-9.eE+-]+$') { [Console]::Error.WriteLine("bench.ps1：报告里读不出 $($f[0])"); exit 1 }
            $m[$f[0]] = [double]$v
        }
        # 带了 --test-mouse：另比输入延迟和主线程忙的时间（render-thread design.md D9）
        if (" $($ExeArgs -join ' ') " -like '* --test-mouse *') {
            $l = if ($j.PSObject.Properties['latency']) { $j.latency } else { $null }
            if (-not $l -or $l.input.samples -lt 100) { [Console]::Error.WriteLine('bench.ps1：带了 --test-mouse，报告里却没有够数的鼠标延迟（latency.input 至少 100 帧）'); exit 1 }
            $m['鼠标到提交中位数（ms）'] = [double]$l.input.p50
            $m['鼠标到提交 p99（ms）'] = [double]$l.input.p99
            $m['主线程每帧忙（ms）'] = [double]$l.main_busy.avg
        }
        $gpuName = "$($j.gpu)，驱动 $($j.driver)"
        $line = @($stdout -split "`r?`n" | Where-Object { $_ -like '分段 GPU ms：*' })
        if ($line.Count -ne 1) { [Console]::Error.WriteLine("bench.ps1：输出里找到 $($line.Count) 行「分段 GPU ms」（要正好 1 行）"); exit 1 }
        foreach ($seg in ($line[0].Substring(10) -split ' \| ')) {
            if ($seg -notmatch '^(.+) ([0-9.]+)$') { [Console]::Error.WriteLine("bench.ps1：读不懂分段 GPU ms 的这一段：$seg"); exit 1 }
            $stages[$Matches[1]] = [double]$Matches[2]
        }
        $script:gpuName = $gpuName
    }
    if (-not $m.Count) {
        [Console]::Error.WriteLine("bench.ps1：$Exe 的输出里读不出数字。输出的最后几行：")
        $stdout -split "`r?`n" | Where-Object { $_ } | Select-Object -Last 15 | ForEach-Object { [Console]::Error.WriteLine("  $_") }
        exit 1
    }
    [pscustomobject]@{ Metrics = $m; Stages = $stages; Checked = $checked; BgCores = $bgCores }
}

# ---------- 统计 ----------
function Get-Median([double[]]$Xs) {
    $s = @($Xs | Sort-Object)
    $n = $s.Count
    if ($n % 2) { $s[($n - 1) / 2] } else { ($s[$n / 2 - 1] + $s[$n / 2]) / 2 }
}
$decimals = @{}
function Format-Num([string]$Key, [double]$X) {
    $d = if ($decimals.ContainsKey($Key)) { $decimals[$Key] } else { 1 }
    $X.ToString("F$d", [Globalization.CultureInfo]::InvariantCulture)
}
function Format-Pct([double]$X) {
    $s = [math]::Abs($X).ToString('F1', [Globalization.CultureInfo]::InvariantCulture)
    if ($X -gt 0.05) { "+$s%" } elseif ($X -lt -0.05) { "−$s%" } else { "$s%" }
}

# ---------- 主循环 ----------
$sides = @(
    [pscustomobject]@{ Name = 'base'; Label = $BaseLabel; Exe = $baseExeFull; Args = $baseArgList; Root = $(if ($kind -eq 'client') { $baseRootFull } else { $null }) }
    [pscustomobject]@{ Name = 'new'; Label = $NewLabel; Exe = $newExeFull; Args = $newArgList; Root = $(if ($kind -eq 'client') { $newRootFull } else { $null }) }
)
$results = [Collections.Generic.List[object]]::new()   # 每轮：@{ Round; base; new; Disturbed }
$gpuName = ''
$unchecked = 0
$rereads = 0   # 亲和性一开始读到不对、重读的次数
$quietMax = 0.0   # 各次运行之前那 3 秒全机用掉的 CPU 秒，最大的一次
$started = Get-Date
$maxTotal = 2 * $Rounds
$index = 0
try {
    while ($true) {
        # 跑的过程中出现了别的负载（跑完立刻查到的）的轮作废；剩下的轮里，量级翻倍的也作废：用这些轮算各 exe 各项的中位数
        $calm = @($results | Where-Object { -not $_.Disturbed })
        $bad = @()
        if ($calm.Count) {
            $keys = @($calm[0].base.Metrics.Keys)
            foreach ($r in $calm) {
                foreach ($sn in 'base', 'new') {
                    foreach ($k in $keys) {
                        $med = Get-Median @($calm | ForEach-Object { $_.$sn.Metrics[$k] })
                        if ($med -gt 0 -and $r.$sn.Metrics[$k] -ge 2 * $med) { $bad += $r.Round; break }
                    }
                    if ($bad -contains $r.Round) { break }
                }
            }
        }
        $disturbed = @($results | Where-Object { $_.Disturbed })
        $good = @($calm | Where-Object { $bad -notcontains $_.Round })
        if ($good.Count -ge $Rounds) { break }
        if ($results.Count -ge $maxTotal) {
            [Console]::Error.WriteLine("bench.ps1：跑了 $($results.Count) 轮，量级翻倍作废 $($bad.Count) 轮、跑的过程中有别的负载作废 $($disturbed.Count) 轮，有效的不到 $Rounds 轮，机器不安静，不出结论。")
            exit 1
        }
        $round = $results.Count + 1
        # 先跑哪边：有效的轮里哪种顺序少就先跑哪边（一样多先跑对照），作废补跑以后两种顺序照样各占一半
        $baseFirstCount = @($good | Where-Object { $_.BaseFirst }).Count
        $baseFirst = $baseFirstCount -le ($good.Count - $baseFirstCount)
        $order = if ($baseFirst) { @($sides[0], $sides[1]) } else { @($sides[1], $sides[0]) }
        $row = @{ Round = $round; Disturbed = ''; BaseFirst = $baseFirst }
        foreach ($s in $order) {
            Enter-BenchLock
            try {
                if ($templateFull) { Copy-World $s.Root }   # 在等机器空下来之前，复制占的磁盘和 CPU 不算进这一次
                $q = Wait-Quiet
                if ($q -gt $quietMax) { $quietMax = $q }
                $index++
                Write-Status "第 $round 轮：$($s.Label) …"
                $r = Invoke-Once $s.Exe $s.Args $s.Root $index
                # 跑完立刻再查一次：跑的过程中开始的编译、测试程序，跑之前的检查看不到
                $after = Get-Blockers
                if ($after.Count) {
                    $row.Disturbed += "$($s.Label) 跑完时有 $($after -join ' ')；"
                    Write-Status "  跑完时有别的负载（$($after -join ' ')），这一轮作废、补跑"
                }
            } finally {
                Exit-BenchLock
            }
            Test-UserFiles
            if (-not $r.Checked) { $unchecked++ }
            $row[$s.Name] = $r
            Write-Status ('  ' + (@($r.Metrics.Keys | ForEach-Object { "$_ $($r.Metrics[$_])" }) -join '；'))
        }
        $bk = @($row.base.Metrics.Keys) -join '|'
        $nk = @($row.new.Metrics.Keys) -join '|'
        if ($bk -ne $nk) { [Console]::Error.WriteLine("bench.ps1：两边测出的项目不一样（对照：$bk；改后：$nk），参数对不上？"); exit 1 }
        if ($results.Count -and $bk -ne (@($results[0].base.Metrics.Keys) -join '|')) { [Console]::Error.WriteLine('bench.ps1：这一轮测出的项目和第 1 轮不一样'); exit 1 }
        $results.Add([pscustomobject]$row)
    }
} finally {
    Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    if ($templateFull) {
        foreach ($s in $sides) {
            try { Remove-World $s.Root } catch { Write-Status "bench.ps1：删不掉 $(Join-Path $s.Root "run\saves\$worldCopy")，要手工删：$($_.Exception.Message)" }
        }
    }
}
if ($unchecked -eq 2 * $results.Count) {
    [Console]::Error.WriteLine("bench.ps1：$($results.Count * 2) 次运行一次都没查到子进程的亲和性，确认不了钉核生效，不出结论。")
    exit 1
}

# 跑的过程中 exe 被重新编过（表里的 SHA256 是开头算的），数字就不知道是哪个 exe 的。重算 SHA256、查 WMI 拿着锁做。
Enter-BenchLock
try {
    foreach ($pair in @(@($baseExeFull, $baseHash), @($newExeFull, $newHash))) {
        if (-not (Test-Path -LiteralPath $pair[0]) -or (Get-FileHash -LiteralPath $pair[0] -Algorithm SHA256).Hash -ne $pair[1]) {
            [Console]::Error.WriteLine("bench.ps1：跑的过程中 $($pair[0]) 变了（被重新编译或删掉），数字不知道是哪个 exe 的，不出结论")
            exit 1
        }
    }
    if ($templateFull -and (Get-DirDigest $templateFull '*') -ne $templateDigest) {
        [Console]::Error.WriteLine("bench.ps1：跑的过程中模板世界 $templateFull 变了，各次运行的世界不一样，不出结论")
        exit 1
    }
    $os = (Get-CimInstance Win32_OperatingSystem)
} finally {
    Exit-BenchLock
}

# 小数位：sim 照 bench_hooks 打印的位数（census 1 位，其余 0 位）；客户端启动、进世界 1 位，帧时间 4 位
foreach ($k in $good[0].base.Metrics.Keys) {
    $decimals[$k] = if ($kind -eq 'sim') { if ($k -like '* census*') { 1 } else { 0 } } elseif ($k -like '*_ms*') { 1 } else { 4 }
}

# ---------- 输出 ----------
$md = [Collections.Generic.List[string]]::new()
$fmtArgs = { param($s) if ($kind -eq 'client') { (@($s.Args) + @('--offscreen', '--bench', "$Seconds", '--preset', '上次', '--out', '<临时文件>') | ForEach-Object { Format-ShownPath $_ }) -join ' ' } else { @($s.Args) -join ' ' } }
$md.Add("### $NewLabel 对 $BaseLabel（$($good.Count) 轮交替，$($started.ToString('yyyy-MM-dd HH:mm'))）")
$md.Add('')
$md.Add("- 机器：$cpuName，$logical 个逻辑核$(if ($gpuName) { "，$gpuName" })，$($os.Caption) $($os.Version)。")
$md.Add("- 命令：``cmd /c start `"`" /affinity $maskHex /high /wait /b <exe> <参数>``（钉逻辑核掩码 $maskHex、高优先级），由 ``tools/bench/bench.ps1`` 跑。两边交替，有效的轮里先跑对照 $(@($good | Where-Object { $_.BaseFirst }).Count) 轮、先跑改后 $(@($good | Where-Object { -not $_.BaseFirst }).Count) 轮；每次跑之前等到没有 cargo、rustc、bench_hooks、client 和别的 worktree 下的进程，且 3 秒内全机 CPU 少于 $QuietCpuSeconds 秒（实测各次最多 $($quietMax.ToString('F1', [Globalization.CultureInfo]::InvariantCulture)) 秒）；跑完立刻再查一次进程。")
foreach ($s in $sides) {
    $h = if ($s.Name -eq 'base') { $baseHash } else { $newHash }
    $role = if ($s.Name -eq 'base') { '对照' } else { '改后' }
    $mtime = (Get-Item -LiteralPath $s.Exe).LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')
    $argText = & $fmtArgs $s
    if (-not $argText) { $argText = '（无）' }
    $rootText = if ($s.Root) { '，根目录 `' + (Format-ShownPath $s.Root) + '`' } else { '' }
    $md.Add(('- {0} `{1}`：`{2}`（修改时间 {3}，SHA256 `{4}`），参数 `{5}`{6}。' -f $role, $s.Label, (Format-ShownPath $s.Exe), $mtime, $h.Substring(0, 12), $argText, $rootText))
}
if ($kind -eq 'client') { $md.Add("- 两边 ``run\presets\上次.json`` 内容一样（SHA256 ``$presetHash``），``shaders\vanilla\``、``run\mods\`` 的文件一样；每次运行后 ``上次.json``、``run\options.json`` 的修改时间都没变。") }
if ($templateFull) {
    $digestHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($templateDigest))).Substring(0, 12)
    $md.Add("- 在模板世界 ``$(Split-Path $templateFull -Leaf)`` 里跑（内容的 SHA256 ``$digestHash``）：每次运行之前两边都从它新复制一份，看不到上一次存下的东西；跑完副本删掉了，模板没变。")
}
if ($disturbed.Count) { $md.Add("- 作废的轮（跑完时有别的负载）：$(@($disturbed | ForEach-Object { "第 $($_.Round) 轮（$($_.Disturbed.TrimEnd('；'))）" }) -join '、')，已补跑，不进下表。") }
if ($bad.Count) { $md.Add("- 作废的轮（某一项是这个 exe 中位数的 2 倍以上）：第 $($bad -join '、') 轮，已补跑，不进下表。") }
$runs = 2 * $results.Count
if ($unchecked) { $md.Add("- $runs 次运行里有 $unchecked 次结束得太快，没查到子进程的亲和性和优先级；查到的 $($runs - $unchecked) 次都是 $maskHex、High。") }
else { $md.Add("- 每次运行都查过子进程的亲和性和优先级，是 $maskHex、High。") }
if ($rereads) { $md.Add("- 有 $rereads 次刚读到的亲和性还不是 $maskHex（进程刚建出来、start 还没设上），隔 50 毫秒重读后对上了。") }
$fmtBg = { param($v) if ($null -eq $v) { '?' } else { ([double]$v).ToString('F1', [Globalization.CultureInfo]::InvariantCulture) } }
$bgBase = @($good | ForEach-Object { & $fmtBg $_.base.BgCores }) -join ' '
$bgNew = @($good | ForEach-Object { & $fmtBg $_.new.BgCores }) -join ' '
$md.Add("- 跑的过程中后台平均占的核数（全机忙的 CPU 减去 exe 自己用的，按运行时长折算；? 是没找到 exe 进程、算不出；只记录，不拿来作废）：$BaseLabel $bgBase；$NewLabel $bgNew。")
$md.Add('')
$md.Add("| 项 | $BaseLabel 各轮 | 中位数 | $NewLabel 各轮 | 中位数 | 中位数差 | 逐轮配对差 | 改后更慢的轮 |")
$md.Add('|---|---|---|---|---|---|---|---|')
foreach ($k in $good[0].base.Metrics.Keys) {
    $bv = @($good | ForEach-Object { [double]$_.base.Metrics[$k] })
    $nv = @($good | ForEach-Object { [double]$_.new.Metrics[$k] })
    $bm = Get-Median $bv
    $nm = Get-Median $nv
    $pairs = @(for ($i = 0; $i -lt $good.Count; $i++) { if ($bv[$i] -ne 0) { ($nv[$i] - $bv[$i]) / $bv[$i] * 100 } else { 0 } })
    $slower = @(for ($i = 0; $i -lt $good.Count; $i++) { if ($nv[$i] -gt $bv[$i]) { 1 } }).Count
    $diff = if ($bm -ne 0) { Format-Pct (($nm - $bm) / $bm * 100) } else { '—' }
    $md.Add("| $k | $(($bv | ForEach-Object { Format-Num $k $_ }) -join ' ') | $(Format-Num $k $bm) | $(($nv | ForEach-Object { Format-Num $k $_ }) -join ' ') | $(Format-Num $k $nm) | $diff | $(($pairs | ForEach-Object { Format-Pct $_ }) -join ' ') | $slower/$($good.Count) |")
}
$md.Add('')
$md.Add('数字越大越慢。"逐轮配对差"是同一轮里改后比对照（改后 − 对照）/ 对照；"改后更慢的轮"是改后数字更大的轮数。')

$loadDiffers = $false
if ($kind -eq 'client') {
    $names = @($good[0].base.Stages.Keys)
    $md.Add('')
    $md.Add('分段 GPU ms（各轮中位数，用来确认两边负载一样）：')
    $md.Add('')
    $md.Add("| 段 | $BaseLabel | $NewLabel |")
    $md.Add('|---|---|---|')
    foreach ($n in $names) {
        $bs = Get-Median @($good | ForEach-Object { [double]$_.base.Stages[$n] })
        $ns = Get-Median @($good | ForEach-Object { if ($_.new.Stages.Contains($n)) { [double]$_.new.Stages[$n] } else { [double]::NaN } })
        if ([double]::IsNaN($ns) -or ([math]::Abs($ns - $bs) -gt 0.05 -and [math]::Abs($ns - $bs) -gt 0.1 * [math]::Max($bs, $ns))) { $loadDiffers = $true }
        $md.Add("| $n | $($bs.ToString('F2', [Globalization.CultureInfo]::InvariantCulture)) | $($ns.ToString('F2', [Globalization.CultureInfo]::InvariantCulture)) |")
    }
    if (@($good[0].new.Stages.Keys) -join '|' -ne ($names -join '|')) { $loadDiffers = $true }
    if ($loadDiffers) {
        $md.Add('')
        $md.Add('**两边分段 GPU ms 不一样（某段差 10% 以上且超过 0.05 ms），画面负载不同，上面的数字不能比。**')
    }
}

$text = $md -join "`n"
if ($Out) { [IO.File]::WriteAllText($outFull, $text + "`n", [Text.UTF8Encoding]::new($false)) }
$text
if ($loadDiffers) { exit 2 }
