# pairnox-plugins

Plugins for [Pairnox](https://github.com/dbuffoni/Pairnox), the twin-pane file
manager. Every plugin is a WASM module written in Rust against `pnxr-sdk`, in one
Cargo workspace. The app does not depend on this repository; it only reads the
catalog (`catalog/`) and installs the release zips.

| Plugin | What it does |
| --- | --- |
| [image-duplicates](plugins/image-duplicates) | Finds similar and duplicate pictures (the example plugin) |

## Layout

```
plugins/NAME/        plugin.json, Cargo.toml, src/, tests/cases.json, README.md
catalog/NAME.json    written by the release workflow, never by hand
scripts/plugin.py    build, test, pack and catalogue (what CI runs)
target/              Cargo's output (ignored)
dist/NAME/           what is installed: plugin.wasm, plugin.json (with sha256), zip, release.json (ignored)
.pnxr-version        the Pairnox commit whose `pnxr` and `pnxr-sdk` are used
```

## Working on a plugin

```sh
scripts/plugin.py build image-duplicates   # needs pnxr (see below)
scripts/plugin.py test image-duplicates
```

`pnxr` is not released as a binary yet. Build it from the commit in
`.pnxr-version` (`cargo build --release -p pnxr-cli` in a clone of Pairnox) and
put it on the `PATH`, or set `PNXR=/path/to/pnxr`.

New plugin: copy `plugins/image-duplicates`, rename it, and give it a
`tests/cases.json` with a case for every command and a test for every function
it provides (`apis`). CI refuses a plugin without them.

## Releases

One tag and one release per plugin: `NAME-vX.Y.Z`, lowercase, equal to the
`version` in `plugins/NAME/Cargo.toml` and `plugin.json`. A tag pushed by a
maintainer builds the plugin, publishes the zip, its `.sha256` and
`release.json` in a GitHub Release, and commits `catalog/NAME.json`. The catalogue entry carries `provides`, `requires`
and, per release, `ops` (the operations the module uses, from `release.json`), so
Pairnox can show "requires newer Pairnox" before downloading anything.

See [CONTRIBUTING.md](CONTRIBUTING.md). MIT licence.
