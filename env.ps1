$env:CARGO_HOME = "$env:USERPROFILE\.cargo"
$env:RUSTUP_HOME = "$env:USERPROFILE\.rustup"
$mingwRoot = "C:\Users\abdullah\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64"
$mingw = "$mingwRoot\bin"
$cmake = Get-ChildItem "C:\Users\abdullah\AppData\Local\Microsoft\WinGet\Packages" -Recurse -Filter cmake.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty DirectoryName
$env:PATH = "$env:USERPROFILE\.cargo\bin;$mingw;$cmake;$env:PATH"
$env:CMAKE_GENERATOR = "MinGW Makefiles"
# Pin the C/C++ compiler to the same MinGW toolchain Rust links with, so
# CMake never picks up a different one (e.g. MSYS2) from the rest of PATH.
$env:CC = "$mingw\gcc.exe"
$env:CXX = "$mingw\g++.exe"
$env:LIBCLANG_PATH = "C:\Users\abdullah\AppData\Roaming\Python\Python314\site-packages\clang\native"
$env:BINDGEN_EXTRA_CLANG_ARGS = "--target=x86_64-w64-windows-gnu -isystem `"$mingwRoot\x86_64-w64-mingw32\include`" -isystem `"$mingwRoot\lib\gcc\x86_64-w64-mingw32\16.2.0\include`" -isystem `"$mingwRoot\include`""
