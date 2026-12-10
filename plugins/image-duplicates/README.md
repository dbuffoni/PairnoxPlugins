# image-duplicates

Finds similar and duplicate pictures in the folders you select (or the active
panel): copies that were resized or saved again, not only identical files.

- **Find similar pictures** (`Shift+F9`, `Ctrl+Shift+I`): the only command. It reads
  the pictures at once (progress bar), then a dialog asks:
  - *Match*: strict (nearly identical), normal or loose. The dialog says how many
    groups and extra copies each one finds.
  - *Keep*: the most pixels, the largest file, the oldest or the newest copy of each group.
  - *Then*: only list the groups (best copy first, matches together), move the extra
    copies to `_similar-extras` inside the panel's folder, or move them to the trash
    (asks once more; the kept copy of each group never moves).
  Esc in the dialog stops and leaves the panel as it was. The choices are remembered.
- Panel columns **Similar** (group and how alike, `no match` for a picture with no twin) and
  **Picture** (size in pixels). They appear after *Find similar pictures* has run, and go away
  with Esc in the panel or when you leave the folder (needs Pairnox 0.9.5).

Version 0.2.0 replaces the commands *nearly identical*, *looser match*, *move the extra
copies aside* and *move the marked pictures aside*: their choices are in the dialog.
Shortcuts bound to them need to be set again on **Find similar pictures**.

## How it works

The plugin reads each picture with `read_bytes`, decodes it and computes a
64-bit *difference hash* of a 9x8 grey thumbnail (`src/hash.rs`). Two pictures
whose hashes differ in at most 6 bits (2 strict, 10 loose, chosen in the dialog) are similar. The
app has no picture code for this: it all lives here.

Formats: JPEG, PNG, GIF, WebP, BMP, TIFF, ICO. HEIC and camera RAW files are
not read. Files over 32 MiB and completely flat pictures are skipped.

Permissions: read and write in the panel's folder. Nothing else.

## Tests

`cargo test -p image-duplicates` runs the plugin natively against a fake host
(`src/testing.rs`). `scripts/plugin.py test image-duplicates` also runs every
command in `pnxr test` over sample pictures (`tests/cases.json`).
