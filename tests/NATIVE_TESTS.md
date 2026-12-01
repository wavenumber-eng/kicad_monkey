# Source-free native Rack qualification

The package's `native-test` dependency group contains Rack and pytest. It
supports focused native Rust tests and test-startup checks without installing
the Python product or unrelated CAD dependencies. KiCad remains a member of
the Appz uv workspace; the root lock owns its exact resolution.

The following commands are for Appz integration development (the exported
standalone repository has its own workspace root). From the Appz root,
using the reviewed uv version:

```powershell
uv sync --package kicad-monkey --locked --offline --only-group native-test --no-install-project --no-install-workspace --link-mode hardlink --python 3.14
$env:UV_NO_SYNC = '1'
$env:UV_LOCKED = '1'
$env:UV_OFFLINE = '1'
$env:RUSTUP_TOOLCHAIN = '1.99.1'
$env:CARGO_NET_OFFLINE = 'true'
$env:CARGO_BUILD_JOBS = '1'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_TEST_DEBUG = '0'
$env:RUST_TEST_THREADS = '1'
Set-Location cad/kicad_monkey
uv run python tests/rack.py run L0_066_native_test_startup --source-free-native
```

Set the assigned `CARGO_TARGET_DIR` before native execution. Use one frozen
integration checkout and the coordinator's process-tree memory, disk and
target-size guard. Preserve the package's profile optimization/assertions.
The locked released Rack CLI has no `--jobs` option; `CARGO_BUILD_JOBS`
enforces the single native build job.

`--source-free-native` is an explicit startup profile, not a new test selector.
Rack still discovers and selects files normally. The wrapper consumes this
option before importing suite paths and forwards a private test-runtime flag
to its own child. In that mode, suite startup does not resolve the
`WN_TEST_CORPUS` corpus or probe the PCB SVG oracle for font DLLs. It publishes no corpus-root
replacement. Requesting `TEST_CORPUS_ROOT` raises a clear error.

Every selected pytest item, including a generated native implementation row,
must inherit an explicit `@pytest.mark.source_free_native` marker or module
`pytestmark`. Collection rejects unmarked or empty selections. Apply the
marker only to tests that need neither corpus fixtures nor rendering-oracle
setup. A broad stratum selection with unmarked tests fails; the profile does
not silently exclude them. An ordinary wrapper invocation clears an inherited
profile flag and retains the existing corpus, font and oracle initialization.

`L0_066` checks both the positive isolation path and ordinary startup behavior,
plus explicit admission of native rows. Production parser/source behavior and
ordinary test fixtures are unchanged. No fake corpus directories, DLL paths,
or test-dependent replacements are used for native qualification.

The owning wrapper inserts this checkout's `src/py` path, so no product
installation is needed for its small stdlib-only startup imports. Keep
`UV_NO_SYNC=1` in the wrapper and children: Rack itself invokes `uv run`, which
would otherwise expand the environment to the ordinary project dependencies.
Do not borrow another checkout's editable environment. Archive fresh Rack
reports and guard receipts before a later run overwrites them. Restore the
full dev environment through the normal workspace command before Python,
rendering or broad signoff work.
