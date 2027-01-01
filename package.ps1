# Builds the mod and makes release\Retrace-<version>.zip. Installs nothing.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if ((Get-Content 'carte\Cargo.toml' -Raw) -notmatch '(?m)^version = "(\d+\.\d+\.\d+)"') { throw 'Version not found' }
$name = "Retrace-$($Matches[1])"
# Without this, the libraries' error messages hold the name of the Windows account.
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=."
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Build failed' }
foreach ($dll in 'retrace.dll', 'RetraceMap.dll') {
  $bytes = [IO.File]::ReadAllBytes("$PSScriptRoot\target\release\$dll")
  if ([Text.Encoding]::ASCII.GetString($bytes).Contains($env:USERNAME)) { throw "The account name is in $dll" }
}
$dir = "release\$name"
if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
New-Item -ItemType Directory -Force "$dir\mods", "$dir\plugins", "$dir\optional" | Out-Null
Copy-Item 'target\release\retrace.dll' "$dir\mods\Retrace.asi"
Copy-Item 'target\release\RetraceMap.dll' "$dir\plugins\RetraceMap.asi"
Copy-Item 'menu\ReglagesMods-retrace.en.ini' "$dir\optional\ReglagesMods.ini"
Copy-Item 'menu\NativeSettings-retrace.en.xml', 'menu\NativeSettings-retrace.xml' "$dir\optional"
Copy-Item 'README.md', 'LICENSE', 'LICENCES-TIERCES.md' $dir
# Not Compress-Archive: it writes paths with "\", which some tools do not unpack into folders.
if (Test-Path "release\$name.zip") { Remove-Item -Force "release\$name.zip" }
& "$env:SystemRoot\System32\tar.exe" -a -c -f "release\$name.zip" -C $dir mods plugins optional README.md LICENSE LICENCES-TIERCES.md
if ($LASTEXITCODE) { throw 'Zip failed' }
Get-FileHash "release\$name.zip" -Algorithm SHA256 | Select-Object Hash, Path | Format-List
