# image-duplicates

Finds similar and duplicate pictures in the folders you select (or the active
panel): copies that were resized or saved again, not only identical files.

- **Find similar pictures** (`Shift+F9`, `Ctrl+Shift+I`): lists the groups, best copy first.
  Variants: *nearly identical only* and *looser match*.
- **Move the extra copies aside**: moves every copy except the best of each group
  to `_similar-extras` inside the panel's folder.
- **Move the marked pictures aside**: the same, for the pictures you marked.
- Panel columns **Similar** (group and how alike) and **Picture** (size in pixels).

## How it works

The plugin reads each picture with `read_bytes`, decodes it and computes a
64-bit *difference hash* of a 9x8 grey thumbnail (`src/hash.rs`). Two pictures
whose hashes differ in at most 6 bits (2 strict, 10 loose) are similar. The
app has no picture code for this: it all lives here.

Formats: JPEG, PNG, GIF, WebP, BMP, TIFF, ICO. HEIC and camera RAW files are
not read. Files over 32 MiB and completely flat pictures are skipped.

Permissions: read and write in the panel's folder. Nothing else.

## Tests

`cargo test -p image-duplicates` runs the plugin natively against a fake host
(`src/testing.rs`). `scripts/plugin.py test image-duplicates` also runs every
command in `pnxr test` over sample pictures (`tests/cases.json`).
