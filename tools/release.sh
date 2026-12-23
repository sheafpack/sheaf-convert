#!/usr/bin/env bash
# Build Sheaf Converter for Linux and Windows (x86_64), on Linux:
#
#   tools/release.sh [--out DIR] [--no-windows]
#
# Writes DIR/sheaf-convert-<version>-linux-x86_64.tar.gz and
# DIR/sheaf-convert-<version>-windows-x86_64.zip (default DIR: dist/), each
# with its SHA-256. Both are a single program and its licences: nothing to
# install; unpack and run.
#
# Windows is cross-compiled with llvm-mingw (Apache-2.0 WITH LLVM-exception,
# https://github.com/mstorsjo/llvm-mingw) for x86_64-pc-windows-gnullvm;
# LLVM_MINGW names its folder (default: the newest ~/toolchains/llvm-mingw-*).
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
out=$here/dist windows=1
while [ $# -gt 0 ]; do
    case $1 in
        --out) out=$2; shift 2 ;;
        --no-windows) windows=; shift ;;
        -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
        *) echo "unknown option $1" >&2; exit 2 ;;
    esac
done
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)
mkdir -p "$out"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/sheaf-convert-release.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT

licences() {
    mkdir -p "$1/licenses"
    cp "$here"/LICENSE-MIT "$here"/LICENSE-APACHE "$here"/assets/fonts/*.txt "$1/licenses/"
    cp "$here/README.md" "$1/"
}

cd "$here"
cargo build --release --locked
name=sheaf-convert-$version-linux-x86_64
mkdir -p "$tmp/$name"
cp target/release/sheaf-convert "$tmp/$name/"
licences "$tmp/$name"
tar -C "$tmp" -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "wrote $out/$name.tar.gz ($(du -h "$out/$name.tar.gz" | cut -f1))"

if [ -n "$windows" ]; then
    mingw=${LLVM_MINGW:-$(ls -d "$HOME"/toolchains/llvm-mingw-* 2>/dev/null | sort -V | tail -1)}
    [ -x "$mingw/bin/x86_64-w64-mingw32-clang" ] || { echo "no llvm-mingw at '$mingw' (set LLVM_MINGW, or use --no-windows)" >&2; exit 2; }
    export PATH=$mingw/bin:$PATH
    target=x86_64-pc-windows-gnullvm
    export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang CXX_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang++
    export AR_x86_64_pc_windows_gnullvm=llvm-ar CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
    cargo build --release --locked --target $target
    name=sheaf-convert-$version-windows-x86_64
    mkdir -p "$tmp/$name"
    cp target/$target/release/sheaf-convert.exe "$tmp/$name/"
    licences "$tmp/$name"
    # only Windows' own DLLs: one program that runs where it is unpacked
    if llvm-objdump -p "$tmp/$name/sheaf-convert.exe" | grep -i "DLL Name" | grep -i -E "c\+\+|unwind|gcc|winpthread"; then
        echo "the program needs a DLL Windows doesn't have" >&2
        exit 1
    fi
    (cd "$tmp" && rm -f "$out/$name.zip" && python3 -I -c 'import sys, zipfile, os
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
    for root, _, files in os.walk(sys.argv[2]):
        for f in sorted(files):
            z.write(os.path.join(root, f))' "$out/$name.zip" "$name")
    (cd "$out" && sha256sum "$name.zip" > "$name.zip.sha256")
    echo "wrote $out/$name.zip ($(du -h "$out/$name.zip" | cut -f1))"
fi
