_mingw=$(ls -d "$(cygpath -u "$LOCALAPPDATA")"/Microsoft/WinGet/Packages/BrechtSanders.WinLibs*/mingw64/bin 2>/dev/null | head -1)
export PATH="$HOME/.cargo/bin:$_mingw:$PATH"
export CARGO_TARGET_DIR="$(cygpath -m "$USERPROFILE")/HindsightBuild/target"
