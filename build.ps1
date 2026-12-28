<# Builds the game program and hype_modern.dll into game\.
   -RustOnly  builds only hype_modern.dll, after a change in recomp\modern. #>
param([switch]$RustOnly)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $MyInvocation.MyCommand.Path
$orig=Join-Path $root 'original\MaiDFXvr_bleu.exe'
function Need($cmd,$what){ if(-not (Get-Command $cmd -ErrorAction SilentlyContinue)){ throw "$what was not found. See 'What you need' in README.md." } }
function Run($title,[scriptblock]$do){ Write-Host "== $title"; $old=$ErrorActionPreference; $ErrorActionPreference='Continue'; & $do 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -and $_ -ne 'System.Management.Automation.RemoteException' } | Write-Host; $code=$LASTEXITCODE; $ErrorActionPreference=$old; if($code){ throw "Stopped: $title" } }

Need cargo 'Rust (cargo)'
if(-not $RustOnly){
  Need python 'Python'
  & python -c "import pefile, capstone"; if($LASTEXITCODE){ throw 'Python packages are missing. Run: python -m pip install -r requirements.txt' }
  if(-not (Test-Path $orig)){
    # the patch may still be in its archive
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    foreach($z in Get-ChildItem (Join-Path $root 'original') -Filter *.zip){
      $a=[IO.Compression.ZipFile]::OpenRead($z.FullName)
      try { $e=$a.Entries | Where-Object Name -eq 'MaiDFXvr_bleu.exe' | Select-Object -First 1; if($e){ [IO.Compression.ZipFileExtensions]::ExtractToFile($e,$orig); break } } finally { $a.Dispose() }
    }
  }
  Run 'Checking the tools' { python -u "$root\recomp\paths.py" }
  Run 'Finding the code in the original program' { python -u "$root\recomp\discover.py" | Select-String '^functions ' }
  Run 'Translating it to C and compiling' { python -u "$root\recomp\translate.py" }
  Run 'Linking Hype_recomp.exe' { python -u "$root\recomp\link.py" | Select-String '^linked|error|failed' }
  Copy-Item $orig (Join-Path $root 'game') -Force
}
Push-Location (Join-Path $root 'recomp\modern')
try { Run 'Building hype_modern.dll' { cargo build --release --locked } } finally { Pop-Location }
Copy-Item (Join-Path $root 'recomp\modern\target\i686-pc-windows-msvc\release\hype_modern.dll') (Join-Path $root 'game') -Force
Write-Host 'Done.'
if(-not (Test-Path (Join-Path $root 'game\Languages\*\Gamedata'))){ Write-Host "Next: run 'game\Add language.cmd' with your disc or disc image." }
