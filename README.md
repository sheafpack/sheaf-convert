# Sheaf Converter

A small window for turning books, Bibles, commentaries and dictionaries you already have into [Sheaf](https://github.com/sheafpack/Sheaf) files (`.sheaf`), to read in [Barley](https://barleybible.org) or any other Sheaf reader.

One program for Linux and Windows: nothing to install. Unpack it and run `sheaf-convert` (or `sheaf-convert.exe`). On Android, install the APK (see [Android](#android)).

**Look in Barley's library first** (Library › Online repositories). What's there was converted with more care, checked against other editions and signed, so it's better than a copy made here. This program is for what the library doesn't have.

## What it converts

| Source | How to add it |
|---|---|
| **EPUB books** | `.epub` files. Books locked with DRM (copy protection) are refused. |
| **SWORD modules**: Bibles, commentaries, dictionaries | A module's `.zip` (as CrossWire gives it), a folder holding `mods.d`, or "Add my SWORD library" when Xiphos, BibleTime or another SWORD program keeps one on this computer. Encrypted (locked) modules are refused. |
| **USFM Bibles** | A folder of `.usfm` or `.sfm` files, or a `.zip` of them (eBible.org's USFM downloads). |
| **ThML commentaries** | CCEL's `.xml` files. Pick all of a commentary's volumes together. |

Add files with the buttons, by dropping them on the window, by typing a path, or by giving them on the command line (`sheaf-convert book.epub`). A folder of EPUBs adds each one.

## Names

Under **Licence, names and …** you can change the title and the short name (shown on tabs) of anything you convert. For EPUBs, USFM Bibles and ThML commentaries, you can also change the language, the source and the resource id. A SWORD module keeps its own language; its id is `org.crosswire.<name>` unless you change it. Barley keeps one resource for each id, so give two editions of one module ids of their own (say `org.crosswire.nasb-1995` and `org.crosswire.nasb-2020`) to keep both.

## Books

Under **Licence, names and contents** you can correct a book's authors and translators (one per line) and give the year of the edition. **Contents** lists its sections: untick what you don't want, such as a publisher's notes, an advertisement or an index. Unticking a section unticks its subsections too. Right-click a section to leave out everything before it or everything after it. What's left keeps a sound outline, so a chapter whose part was left out moves up a level.

## Bibles: verse numbering

Every Bible is stored in the KJV's verse numbering, so it can be read beside other Bibles verse by verse. A Bible numbered differently would show beside the wrong verses. After converting a Bible, the converter compares each verse with a Bible in the same language that you already have in Barley's library (the KJV or the BSB first) and reports verses whose words fit a neighbouring verse better than their own. A few can be real differences between translations (some print Phil 1:16–17 in the other order); many mean the Bible is numbered differently.

Choose the Bible to compare with under **Licence, names and verse check**: one found in Barley's library, any `.sheaf` Bible that uses the KJV's numbering (**Choose a Bible file…**), a Bible's `.sheafpack` downloaded from the [project library](https://barley-bible.github.io/library/) (the KJV is the best one for this), or **Don't check**. A pack is checked against the Barley project's root key, built into the converter, before anything else is read; packs signed by anyone else, and unsigned ones, are refused. Its Bible is then kept for later (in `~/.local/share/sheaf-convert/references`, on Windows `%LOCALAPPDATA%\sheaf-convert\references`). Without a Bible in the same language there's nothing to compare with, and the converter says so.

## Bibles: Strong's numbers

A Bible with Strong's numbers is also checked against a Bible from the project library with them: the BSB if there is one (it tags nearly every word), else the MSB or the KJV, installed in Barley or chosen here as its `.sheafpack`. The reference must have been installed from a signed pack. Any language will do, since the numbers name the original words. For each verse, the converter looks for its numbers in the same verse of the reference, and reports what share it found and which verses agree poorly (fewer than half found). It warns when more than 1% of verses agree poorly, when there are Hebrew numbers in the New Testament or Greek ones in the Old, and, with a reference in the same language, when fewer than 20% of numbered words carry the reference's number for the same word, which happens when numbers sit on neighbouring words.

Numbers are compared by family: an inflected form's own number in classic Strong's (G5209, "you") and the dictionary form's (G4771) count as the same word, and so do the number words of a numeral such as "45,650", which some taggings give one number. Measured against the BSB, sound Bibles have 0.03–0.6% of verses agreeing poorly and about 92% of their numbers found; the few left are mostly where the two translations are worded differently. CrossWire's ASV and Darby and eBible's WEB have about 4%, mostly in the Psalms, where numbers sit on the wrong verse and on small words. The project library leaves those numbers out. Sheaf's [conformance notes](https://github.com/sheafpack/Sheaf/blob/main/conformance/README.md) have the measurements.

A freer translation leaves more of the original's words unexpressed, or expresses them in other verses, so it finds fewer numbers than a word-for-word one; this lowers the share found, not the warnings, which only numbers out of place set off. Under **Licence, names and verse check** you can choose which Bible to compare with, or not to check. The BSB suits most Bibles; a Bible made from the KJV agrees best with the KJV (the ESV, for instance, agrees better with the BSB). The check only reports: it never changes or removes a number.

## Licences

Nothing is converted until you say what licence it has. You can choose:

- **As the module states:** offered only when a SWORD module states a plain licence, such as Public Domain or a Creative Commons licence.
- **Public domain:** free of copyright, so anyone may use and share it.
- **My own copy, for my own reading:** for a book or module you may read but not share. The file records `LicenseRef-personal-copy` and allows display only.
- **Another licence:** its [SPDX identifier](https://spdx.org/licenses/), and what it allows (sharing, changes, commercial use, study assistants reading it).

A note on why the licence applies is kept with the file. Converting never changes a text's licence: permission given to CrossWire or a publisher isn't permission for you to share it.

## Packs or Sheaf files

Under **Save as** each item is saved either as a **pack** (`.sheafpack`, the default) or as a **Sheaf file** (`.sheaf`). It's the same content either way. A pack is about a tenth of the size (CrossWire's ASV: 1.9 MB instead of 20.1 MB), so it suits keeping, backing up and sending to others. A `.sheaf` file is an ordinary SQLite database, which any program that reads SQLite can open without Sheaf's library.

A pack made here carries **no signature**: nobody can vouch for a file you made yourself. Barley 1.5 or later adds such a pack as your own file, as it does a `.sheaf` file. It asks first, labels it "your own file, not verified", and never lets it replace a verified resource (Sheaf's spec, §9.3.1). Earlier versions of Barley refuse it, so choose **A Sheaf file** for them. Before a pack is given its name, the converter unpacks it the way Barley will, rebuilds it and validates it. Packing uses the C zstd library (BSD), compiled with the same C compilers as SQLite.

## What happens

Each item is written under a temporary name (`NAME.converting`, and `NAME.packing` for a pack) beside its final file. The file is opened as readers open it and validated, and only then given its name. A conversion that fails leaves nothing behind. Click **What was converted** to see what was linked or left out: Bible references that couldn't be read for certain, images, notes with nothing to attach to, and for a SWORD module the text of its introductions outside a heading (front matter, chapter summaries, the letter headings of Psalm 119), titles the module makes up, and figures. Nothing is left out without being listed there. Faults in a module's markup that the converter mends are listed too, such as a `<w>` the module never closes, which would otherwise give its Strong's number to every word after it. Long lists are shortened on screen; **Save the report…** saves everything as a text file: what was converted into what, its licence, the warnings and every list in full.

In Barley, open the new file with **Library › Add my own file…**.

## Android

The same converter as an Android app (`org.sheafpack.convert`, Android 8 or later), signed with the same key as Barley. It asks for no permissions, and needs no Google services.

- **Add files…** and **Add a folder…** open Android's own file picker, which reaches Downloads, SD cards and USB sticks. You can also share EPUBs, zips and XML files to the converter from another app. Whatever you choose is copied into the app's own storage first.
- When an item is done, **Send to Barley** hands the file to Barley, which then offers it under Library with **Add my own file…**. **Save a copy…** saves it wherever you choose.
- The converter keeps its copies only while it's open: it clears them when it starts again.
- For the verse check, choose a `.sheaf` Bible that uses the KJV's numbering, or a Bible's `.sheafpack` downloaded from the project library (checked as on the computer), with **Choose a Bible file…**. It's kept for later. A Bible with the KJV's numbering that you convert here, such as CrossWire's KJV module, is also offered for the Bibles after it. Android doesn't let one app read another's files, so Barley's own library isn't searched.
- Drag and drop and "Add my SWORD library" don't exist on Android: pick a module's `.zip` instead.

The app is a NativeActivity (`android/java/…/MainActivity.java`), like Barley. A small Java view (`TextInput.java`) passes the keyboard's text to the window, so accented letters, Hebrew and Greek can be typed. egui supports screen readers on Android only with GameActivity, so the Android app has no screen reader support yet.

Build it with `tools/release-apk.sh --keystore FILE [--target aarch64|x86_64]`, which writes `dist/sheaf-convert-<v>-android-arm64.apk` and its SHA-256. It needs no Gradle: it uses javac, d8, aapt2, zipalign and apksigner from the Android SDK, and the NDK's clang for SQLite. Raise `android/build-number` (the APK's `versionCode`) for every published build.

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
cargo deny --all-features check licenses     # also with --target aarch64-linux-android
```

The tests make small EPUB and USFM sources themselves, and drive the window headless (`tests/ui.rs`), also in the phone layout (`ConvertApp::phone`). With `SHEAF_TEST_DATA` naming a folder that holds CrossWire's `sword-en/ASV/ASV.zip`, `sword-dict/Easton/Easton.zip`, `sword-comm/MHCC/x` (MHCC.zip unpacked) and CCEL's `ccel-henry/mhc1.xml`, they also convert those real modules. With `SHEAF_TEST_KJV` naming a KJV `.sheaf` file as well, the ASV's verse numbering is checked against it (two verses, Phil 1:16–17, as the Sheaf conformance notes list). With `SHEAF_TEST_KJV_PACK` naming the project library's KJV `.sheafpack`, it's installed as a reference (`tests/packs.rs`; packs signed by anyone else are refused there without it). The tests build `sheaf-pack` with its `encode` feature, to make those packs; the app doesn't.

Screenshots after UI changes (rendered with wgpu; a software Vulkan such as lavapipe will do):

```sh
SHOT_DIR=/tmp/shots cargo test --release --test shots -- --ignored
```

## Licence

MIT OR Apache-2.0, at your option. The bundled Noto Sans fonts are under the SIL Open Font License 1.1 (`assets/fonts/Noto-OFL.txt`).
