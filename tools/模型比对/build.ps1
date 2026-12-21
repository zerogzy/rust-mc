# Builds modelref.jar (reference dump mod for the original 1.21.1 client). ASCII only.
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$rw = (Get-ChildItem (Join-Path $env:USERPROFILE 'Desktop') -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'mc-rewrite\projects\neoforge\build\classes\java\main') } | Select-Object -First 1).FullName
$jdk = 'C:\Program Files\Eclipse Adoptium\jdk-21.0.11.10-hotspot\bin'
$classes = Join-Path $rw 'mc-rewrite\projects\neoforge\build\classes\java\main'
$libdir = Get-ChildItem $rw -Directory | ForEach-Object { Join-Path $_.FullName '.minecraft\libraries' } | Where-Object { Test-Path $_ } | Select-Object -First 1
$libs = Get-ChildItem $libdir -Recurse -Filter *.jar | ForEach-Object { $_.FullName }
$mods = Get-ChildItem $here -Recurse -Filter *.jar | Where-Object { ($_.Directory.Name -eq 'mods' -or $_.Directory.Name -eq 'libs') -and $_.Directory.Parent.Name -ne 'build' } | ForEach-Object { $_.FullName }
$out = Join-Path $here 'build'
Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $out 'classes') | Out-Null
$cp = (@($classes) + $libs + $mods) -join ';'
$argfile = Join-Path $out 'javac.args'
$src = Get-ChildItem (Join-Path $here 'src') -Recurse -Filter *.java | ForEach-Object { '"' + ($_.FullName -replace '\\', '/') + '"' }
@('-encoding', 'UTF-8', '--release', '21', '-nowarn', '-d', ('"' + ((Join-Path $out 'classes') -replace '\\', '/') + '"'), '-cp', ('"' + ($cp -replace '\\', '/') + '"')) + $src | Set-Content $argfile -Encoding utf8
& (Join-Path $jdk 'javac.exe') "@$argfile"
if ($LASTEXITCODE -ne 0) { throw 'javac failed' }
Copy-Item (Join-Path $here 'resources\*') (Join-Path $out 'classes') -Recurse -Force
& (Join-Path $jdk 'jar.exe') --create --file (Join-Path $out 'modelref.jar') -C (Join-Path $out 'classes') .
if ($LASTEXITCODE -ne 0) { throw 'jar failed' }
Write-Output ('built ' + (Join-Path $out 'modelref.jar'))
