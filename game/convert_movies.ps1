<# Makes copies of the game's movies that current Windows can play. The originals are Indeo 5 video from 1997, and Windows no longer has a decoder for it.
   Needs ffmpeg once, for converting; the game itself does not use it. The original files stay as they are. #>
param([string]$From,[string]$To)
$ErrorActionPreference='Stop'
$g=Split-Path -Parent $MyInvocation.MyCommand.Path
if(-not $From){ $From=Join-Path $g 'Gamedata\Videos' }
if(-not $To){ $To=$From }
$films=@(Get-ChildItem $From -Filter *.avi -ErrorAction SilentlyContinue)
if(-not $films){ Write-Host "No movies in $From"; exit 0 }
$ff=Get-Command ffmpeg -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
if(-not $ff -and (Test-Path "$g\ffmpeg.exe")){ $ff="$g\ffmpeg.exe" }
if(-not $ff){ Write-Host 'The movies were not installed: converting them needs ffmpeg (https://ffmpeg.org). Install it or put ffmpeg.exe next to this script, then run it again. The game works without them.'; exit 2 }
New-Item -ItemType Directory -Force $To | Out-Null
foreach($f in $films){
  $out=Join-Path $To ($f.BaseName+'.mp4'); $tmp=Join-Path $To ($f.BaseName+'.part.mp4')
  Write-Host "Converting $($f.Name)..."
  # The colour resolution is only 80x60, so enlarging here looks better than doing it while playing. Frames marked "same as before" are filled in by cfr.
  $a='-v','fatal','-y','-i',"`"$($f.FullName)`"",'-vf','scale=1280:960:flags=lanczos+accurate_rnd+full_chroma_int:out_color_matrix=bt709:out_range=tv,format=yuv420p','-fps_mode','cfr','-r','24',
     '-c:v','libx264','-preset','slow','-crf','17','-g','48','-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709','-color_range','tv','-c:a','aac','-b:a','256k','-movflags','+faststart',"`"$tmp`""
  $p=Start-Process $ff -ArgumentList $a -NoNewWindow -Wait -PassThru
  if($p.ExitCode -ne 0 -or -not (Test-Path $tmp) -or (Get-Item $tmp).Length -lt 100000){ Remove-Item $tmp -ErrorAction SilentlyContinue; Write-Host "  failed: $($f.Name)"; continue }
  Move-Item $tmp $out -Force
}
Write-Host 'Movies done.'
