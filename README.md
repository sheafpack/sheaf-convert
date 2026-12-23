# Sheaf Converter

A small window for turning books, Bibles, commentaries and dictionaries you already have into [Sheaf](https://github.com/sheafpack/Sheaf) files (`.sheaf`), to read in [Barley](https://barleybible.org) or any other Sheaf reader.

One program for Linux and Windows: nothing to install. Unpack it and run `sheaf-convert` (or `sheaf-convert.exe`).

## What it converts

| Source | How to add it |
|---|---|
| **EPUB books** | `.epub` files. Books locked with DRM (copy protection) are refused. |
| **SWORD modules**: Bibles, commentaries, dictionaries | A module's `.zip` (as CrossWire gives it), a folder holding `mods.d`, or "Add my SWORD library" when Xiphos, BibleTime or another SWORD program keeps one on this computer. Encrypted (locked) modules are refused. |
| **USFM Bibles** | A folder of `.usfm` or `.sfm` files, or a `.zip` of them (eBible.org's USFM downloads). |
| **ThML commentaries** | CCEL's `.xml` files. Pick all of a commentary's volumes together. |

Add files with the buttons, by dropping them on the window, by typing a path, or by giving them on the command line (`sheaf-convert book.epub`). A folder of EPUBs adds each one.

## Licences

Nothing is converted until you say what licence it has. You can choose:

- **As the module states:** offered only when a SWORD module states a plain licence, such as Public Domain or a Creative Commons licence.
- **Public domain:** free of copyright, so anyone may use and share it.
- **My own copy, for my own reading:** for a book or module you may read but not share. The file records `LicenseRef-personal-copy` and allows display only.
- **Another licence:** its [SPDX identifier](https://spdx.org/licenses/), and what it allows (sharing, changes, commercial use, study assistants reading it).

A note on why the licence applies is kept with the file. Converting never changes a text's licence: permission given to CrossWire or a publisher isn't permission for you to share it.

## What happens

Each item is written under a temporary name (`NAME.converting`) beside its final file. The file is opened as readers open it and validated, and only then given its name. A conversion that fails leaves nothing behind. Click **What was converted** to see what was linked or left out: Bible references that couldn't be read for certain, images, notes with nothing to attach to.

In Barley, open the new file with **Library › Add my own file…**.

## Building

Requires Rust 1.88 or later. On Linux, the window needs the usual desktop libraries (Wayland or X11, and Vulkan or OpenGL drivers). File dialogs use the desktop's portal (`xdg-desktop-portal`); without one, type the path instead.

```sh
cargo build --release                         # target/release/sheaf-convert
cargo build --release --no-default-features   # without SWORD modules
tools/release.sh                              # dist/: the Linux tar.gz and the Windows zip
```

`tools/release.sh` cross-compiles the Windows program with [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) (`x86_64-pc-windows-gnullvm`). The result is one `.exe` that uses only Windows' own DLLs (Windows 10 or later). The Linux program needs glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36 or newer).

If the graphics driver can't draw one way, the program restarts itself and tries the next: on Windows DirectX 12, then Vulkan, then OpenGL; on Linux Vulkan, then OpenGL. `WGPU_BACKEND=gl` (or `vulkan`, `dx12`) chooses one.

The importers are the Sheaf repository's own (`sheaf-import-epub`, `-usfm`, `-commentary`, pinned by commit), plus the separate [sheaf-import-sword](https://github.com/sheafpack/sheaf-import-sword). Move them together, so there is one copy of `sheaf-core`.

## Checks

```sh
cargo test --release
cargo clippy --all-targets                    # also with --no-default-features
cargo deny --all-features check licenses
```

The tests make small EPUB and USFM sources themselves, and drive the window headless (`tests/ui.rs`). With `SHEAF_TEST_DATA` naming a folder that holds CrossWire's `sword-en/ASV/ASV.zip`, `sword-dict/Easton/Easton.zip`, `sword-comm/MHCC/x` (MHCC.zip unpacked) and CCEL's `ccel-henry/mhc1.xml`, they also convert those real modules.

Screenshots after UI changes (rendered with wgpu; a software Vulkan such as lavapipe will do):

```sh
SHOT_DIR=/tmp/shots cargo test --release --test shots -- --ignored
```

## Licence

MIT OR Apache-2.0, at your option. The bundled Noto Sans fonts are under the SIL Open Font License 1.1 (`assets/fonts/Noto-OFL.txt`).
