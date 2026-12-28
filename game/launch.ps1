$ErrorActionPreference='Stop'
$g=Split-Path -Parent $MyInvocation.MyCommand.Path
$discs=Join-Path (Split-Path -Parent $g) 'disc'
function Stop-With($m){ Add-Type -AssemblyName System.Windows.Forms; [void][Windows.Forms.MessageBox]::Show($m,'Hype: The Time Quest'); exit 1 }
if(-not (Test-Path (Join-Path $g 'Hype_recomp.exe'))){ Stop-With 'Hype_recomp.exe is missing. Run build.ps1 first; README.md explains how.' }
$have=@(Get-ChildItem (Join-Path $g 'Languages') -Directory -ErrorAction SilentlyContinue | Where-Object { Test-Path (Join-Path $_.FullName 'Gamedata') } | ForEach-Object Name | Sort-Object { $_ -ne 'English' },{ $_ })
if(-not $have){ Stop-With "The game's files are not installed yet. Run 'Add language.cmd' with your disc or disc image." }
$lang='auto'
foreach($l in Get-Content (Join-Path $g 'Hype_recomp.ini')){ if($l -match '^\s*Language\s*=\s*([^;]*)'){ $lang=$Matches[1].Trim() } }
if(-not $lang -or $lang -eq 'auto'){ $lang=$have[0] }
if($have -notcontains $lang){ Stop-With "The language '$lang' is not installed. Installed: $($have -join ', '). Run 'Add language.cmd' with a disc of that version, or change Language in Hype_recomp.ini." }
$dir=Join-Path $g "Languages\$lang"
# the game looks for its disc: any version will do
$iso=@("$discs\$lang.iso") + @(Get-ChildItem $discs -Recurse -Filter *.iso -ErrorAction SilentlyContinue | ForEach-Object FullName) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
$inserted=@(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=5' | Where-Object { $_.VolumeName -eq 'HYPE' }).Count -gt 0
if(-not $inserted -and -not $iso){ Stop-With "No disc of the game found: neither in a drive nor as an .iso image in $discs" }
# the folder may have been moved since the installation
$ini=Join-Path $dir 'UbiSoft\ubi.ini'
$t=Get-Content $ini | ForEach-Object { if($_ -match '^SrcDataPath='){ "SrcDataPath=$dir\Gamedata\" } elseif($_ -match '^Directory='){ "Directory=$g\" } else { $_ } }
$t | Set-Content -Encoding Default $ini
$mounted=$false
if(-not $inserted){ Mount-DiskImage -ImagePath $iso -Access ReadOnly | Out-Null; $mounted=$true; Start-Sleep 2 }
$env:__COMPAT_LAYER='RunAsInvoker'
try { Start-Process (Join-Path $g 'Hype_recomp.exe') -WorkingDirectory $dir -Wait } finally { if($mounted){ Dismount-DiskImage -ImagePath $iso | Out-Null } }
