<# Installs a version of Hype: The Time Quest from its disc into Languages\<name>.
   Accepts a .zip, .iso or .img/.bin image, a drive or a folder with the disc's files. #>
param([string]$Source)
$ErrorActionPreference='Stop'
$g=Split-Path -Parent $MyInvocation.MyCommand.Path
$discs=Join-Path (Split-Path -Parent $g) 'disc'
if(-not $Source){ $Source=Read-Host 'Drag the disc image (.zip, .iso, .img, .bin) here or type a drive such as D:\ and press Enter' }
$Source=$Source.Trim().Trim('"')
if(-not (Test-Path -LiteralPath $Source)){ throw "Not found: $Source" }
$tmp=Join-Path $g ('Languages\_import_'+$PID); $mount=$null; $img=$null
New-Item -ItemType Directory -Force $tmp,$discs | Out-Null
function Find-Image($d){ Get-ChildItem $d -Recurse -File | Where-Object { $_.Extension -in '.iso','.img','.bin' -and $_.Length -gt 100MB } | Sort-Object { $_.Extension -ne '.iso' } | Select-Object -First 1 | ForEach-Object FullName }
Add-Type -TypeDefinition @"
using System.IO;
public static class RawDisc {
  // images with 2352-byte sectors carry 16 or 24 bytes before the 2048 bytes of data
  public static bool IsRaw(string p){ using(var f=File.OpenRead(p)){ var b=new byte[16]; f.Read(b,0,16); return b[0]==0 && b[1]==255 && b[10]==255 && b[11]==0; } }
  public static void ToIso(string p,string o){ using(var f=new BufferedStream(File.OpenRead(p),1<<20)) using(var w=new BufferedStream(File.Create(o),1<<20)){ var b=new byte[2352]; while(true){ int n=0,k; while(n<2352 && (k=f.Read(b,n,2352-n))>0) n+=k; if(n<2352) break; w.Write(b,b[15]==2?24:16,2048); } } }
}
"@
function New-Settings($lang,$dir){ @"
[SYSTEM]
Memory=255
MMX=1
Windows colors=34

[INSTALLED PRODUCTS]
Hype - The Time Quest

[Hype - The Time Quest]
PlayVideo=0
SoundStream=1
SoundOnHD=1
MaxRAMForAGP=AUTO
MipMapping=AUTO
LowGraphicMode=0
ChangeMapMusic=0
Complete=1
Language=$lang
Configuration=1
VolumeName=Hype
ExecutableType=3DFX
SrcDataPath=$dir\Gamedata\
Directory=$g\
ForceVideoMode=DXMedia

[OSD]
Valid=TRUE
"@ }
try {
  $item=Get-Item -LiteralPath $Source
  if($item.PSIsContainer){ $disc=$item.FullName }
  else {
    $img=$item.FullName
    if($item.Extension -eq '.zip'){ Write-Host 'Unpacking...'; & "$env:SystemRoot\System32\tar.exe" -xf $img -C $tmp; if($LASTEXITCODE){ throw 'The archive could not be unpacked.' }; $img=Find-Image $tmp; if(-not $img){ throw 'No disc image in this archive.' } }
    if([RawDisc]::IsRaw($img)){ Write-Host 'Converting the image...'; $o=Join-Path $tmp 'disc.iso'; [RawDisc]::ToIso($img,$o); if($img.StartsWith($tmp)){ Remove-Item -LiteralPath $img }; $img=$o }
    $d=Get-DiskImage $img; if(-not $d.Attached){ Mount-DiskImage -ImagePath $img -Access ReadOnly | Out-Null; $mount=$img; Start-Sleep 2 }
    $disc=(Get-DiskImage $img | Get-Volume).DriveLetter + ':\'
  }
  foreach($n in 'Gamedata','LangData','DLL'){ if(-not (Test-Path -LiteralPath (Join-Path $disc $n))){ throw "This does not look like a disc of the game: $n is missing in $disc" } }
  $names=@(Get-ChildItem (Join-Path $disc 'LangData') -Directory)
  foreach($l in $names){
    $dst=Join-Path $g "Languages\$($l.Name)"
    Write-Host "Installing $($l.Name)..."
    New-Item -ItemType Directory -Force "$dst\UbiSoft","$dst\Gamedata\SaveGame\HYPE","$dst\Gamedata\Videos" | Out-Null
    $keep=@(); if(Test-Path "$dst\Gamedata\Options\Current.cfg"){ $keep='/XF','Current.cfg' } # settings of an earlier installation stay
    robocopy (Join-Path $disc 'Gamedata') "$dst\Gamedata" /E /XD Videos @keep /A-:R /NFL /NDL /NJH /NJS /NP | Out-Null; if($LASTEXITCODE -ge 8){ throw 'Copying failed.' }
    robocopy $l.FullName "$dst\Gamedata" /E /A-:R /NFL /NDL /NJH /NJS /NP | Out-Null; if($LASTEXITCODE -ge 8){ throw 'Copying failed.' }
    robocopy (Join-Path $disc 'DLL') "$dst\DLL" /E /A-:R /NFL /NDL /NJH /NJS /NP | Out-Null; if($LASTEXITCODE -ge 8){ throw 'Copying failed.' }
    New-Settings $l.Name $dst | Set-Content -Encoding Default "$dst\UbiSoft\ubi.ini"
    $global:LASTEXITCODE=0; & "$g\convert_movies.ps1" -From (Join-Path $disc 'Gamedata\Videos') -To "$dst\Gamedata\Videos"
  }
  # the game asks for its disc at every start, so the launcher needs an image to mount
  if($img -and $names -and -not (Get-ChildItem $discs -Recurse -Filter *.iso)){
    $to=Join-Path $discs "$($names[0].Name).iso"; Write-Host "Keeping the disc image as $to..."
    if($mount){ Dismount-DiskImage -ImagePath $mount | Out-Null; $mount=$null }
    if($img.StartsWith($tmp)){ Move-Item -LiteralPath $img $to } else { Copy-Item -LiteralPath $img $to }
  }
  foreach($l in $names){ Write-Host "Done. Set Language=$($l.Name) in Hype_recomp.ini to play this version, or leave it at auto if it is the only one." }
} finally {
  if($mount){ Dismount-DiskImage -ImagePath $mount | Out-Null }
  if(Test-Path $tmp){ Remove-Item $tmp -Recurse -Force }
}
