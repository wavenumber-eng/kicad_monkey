# KiCad Cruncher native CLI for Windows x64

This archive contains the pure-Rust `k3.exe`, `kicad-cruncher.exe`, and `kcr.exe`
entry points plus the qualified Geometer 2026.12.9 `geometer.exe` sidecar used
for native 3D rendering (`toon`, `pcb-svg`, `step`, and `glb`). Put the extracted
directory before Python tool-script directories on `PATH` to make the native
implementation canonical for these supported commands:

- `fab` (`gerbz`, `ipc2581`)
- `vdoc` (`virtual-doc`)
- `bom`, `pnp`, `jlc`
- `pcb-layer-step`
- `step`, `glb`
- `pcb-svg`, `toon`
- `design` (`design-review`, `dr`)
- `version` (`--version`, `--build-info`)

As in Python, the root `--quiet`, `--verbose`, `--log-level`, and `--no-color`
options come before the command and set the logging and console styling mode
(default info).

The executables do not require Python at runtime. Geometer is discovered beside
the Cruncher entry points; `GEOMETER_EXECUTABLE` may select an explicit matching
runtime. `toon` emits transactional top/bottom SVGs and a digest-indexed JSON
manifest; it renders embedded STEP models without Python. Its clean-source
build attestation and third-party license notices are
included in the archive. Other KiCad Cruncher
commands remain in the Python distribution and can be invoked explicitly with
`python -m kicad_cruncher` until their Rust vertical slices are complete.

The companion `kicad-cruncher` Python wheel retains its normal public
`kicad-monkey` dependency. The native executable instead composes the reviewed
Monkey Rust crates at build time and contains no workspace-path dependency.
