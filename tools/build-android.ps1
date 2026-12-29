param([string]$Sdk=$env:ANDROID_HOME, [string]$NdkVersion='29.0.13113456', [string]$Output='')
$ErrorActionPreference='Stop'
$repository=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if (-not $Output) { $Output=Join-Path $repository 'apps/android/app/build/generated/rust/jniLibs' }
if (-not $Sdk) { $Sdk=$env:ANDROID_SDK_ROOT }
if (-not $Sdk) { throw 'Set ANDROID_HOME or pass -Sdk with the Android SDK path.' }
$artifacts=Join-Path $repository 'target'
$platform=if($IsWindows){'windows-x86_64'}elseif($IsMacOS){'darwin-x86_64'}else{'linux-x86_64'}
$suffix=if($IsWindows){'.exe'}else{''}
$bin=Join-Path $Sdk "ndk/$NdkVersion/toolchains/llvm/prebuilt/$platform/bin"
$targets=@{
    'arm64-v8a'='aarch64-linux-android'
    'armeabi-v7a'='armv7-linux-androideabi'
    'x86'='i686-linux-android'
    'x86_64'='x86_64-linux-android'
}
foreach($abi in $targets.Keys){
    $target=$targets[$abi]
    $id=$target.Replace('-','_')
    $clang=Join-Path $bin "clang$suffix"
    $triple=$target.Replace('armv7-','armv7a-')+'26'
    [Environment]::SetEnvironmentVariable("CC_$id",$clang)
    [Environment]::SetEnvironmentVariable("CFLAGS_$id","--target=$triple")
    [Environment]::SetEnvironmentVariable("AR_$id",(Join-Path $bin "llvm-ar$suffix"))
    [Environment]::SetEnvironmentVariable("CARGO_TARGET_$($id.ToUpperInvariant())_LINKER",$clang)
    [Environment]::SetEnvironmentVariable("CARGO_TARGET_$($id.ToUpperInvariant())_RUSTFLAGS","-C link-arg=--target=$triple")
    cargo build --manifest-path (Join-Path $repository "Cargo.toml") --target-dir $artifacts --locked --release --target $target -p ricochet_jni
    if($LASTEXITCODE -ne 0){throw "Failed to build $target"}
    $dest=Join-Path $Output $abi
    [void](New-Item -ItemType Directory -Force -Path $dest)
    $path=Join-Path $dest 'libricochet_jni.so'
    Copy-Item -LiteralPath (Join-Path $artifacts "$target/release/libricochet_jni.so") -Destination $path -Force
    if((Get-Item -LiteralPath $path).Length -eq 0){throw "Empty JNI library for $abi"}
}
