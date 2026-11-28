$mingw = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin" -ErrorAction SilentlyContinue | Select-Object -First 1
$env:Path = "$env:USERPROFILE\.cargo\bin;$($mingw.FullName);$env:Path"
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\HindsightBuild\target"
