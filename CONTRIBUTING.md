# Contributing

- One plugin per folder in `plugins/`. Plugins are Rust compiled to WASM with
  `pnxr-sdk`; the version of the SDK is the one in the root `Cargo.toml` and is
  the same for every plugin.
- Keep the version in `Cargo.toml` and `plugin.json` equal (CI checks it).
- Every command of `plugin.json` needs a case in `tests/cases.json`; every
  function in `apis` needs a named Rust test listed there. Unit tests of the
  inner logic are welcome, not required.
- Ask only for the permissions the plugin uses. The API check of `pnxr plugin
  build` fails when the module uses an operation that the manifest does not allow.
- Pull requests run CI with a read-only token and no secrets. Do not add build
  scripts or procedural macros to dependencies without saying why.
- Never edit `catalog/` by hand: the release workflow writes it.
- Releases are tagged by the maintainers (tags are lowercase `NAME-vX.Y.Z`).
