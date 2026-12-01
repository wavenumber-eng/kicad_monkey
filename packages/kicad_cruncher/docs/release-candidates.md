# Release candidate construction

> **2026-11-22 (owner):** KiCad Monkey's GitHub workflows (`ci.yml`,
> `release.yml`, `pr-hygiene.yml`) and their release scripts are deleted, to be
> rebuilt later. The CI candidates and publish workflow described below no
> longer exist; nothing here can run until they are rebuilt.

One successful full `CI` run constructs the reviewed release set from an exact
source commit. The Linux Python-provider job produces Monkey's universal wheel.
The consolidated Windows job produces:

- Monkey and Python Cruncher source distributions;
- a Windows x64 Monkey wheel containing the package-owned native helper;
- a universal Python Cruncher wheel that retains its public Monkey dependency;
  and
- a Windows x64 Rust archive containing `kicad-cruncher.exe`, `kcr.exe`, and
  the qualified `geometer.exe` sidecar with its attestation and licenses.

The Windows job builds the native helper once. The reviewed corpus ZIP and
every corpus-backed gate were removed on 2026-11-15 (owner: no GitHub tests for
KiCad for now; the corpus lives only in the shared `WN_TEST_CORPUS`). The job
now lints and unit-tests the Rust CLI but no longer builds, smokes or uploads
the Rust archive, whose install smoke needs a corpus project, so the publish
workflow's Rust archive download has no producer until that gate returns.
Python commands do not select native providers. The Python distributions and Rust archive have separate
manifests binding workflow run, commit, versions, filenames, sizes, and
SHA-256 values. The Linux universal wheel has the same binding.

Separate native smoke jobs compile the Rust CLI and run its real Geometer
process contract on Linux x64, Linux ARM64, and macOS ARM64 using the exact
hash-pinned release assets. These checks establish source-build and runtime
compatibility; they do not yet promote non-Windows native archives.

The publish workflow locates the successful main CI run for the tagged commit,
downloads all three artifact sets, verifies their manifests and hashes, and
publishes those exact files. It never rebuilds a candidate. A retry uses
`skip-existing` and the same resolved run. Before either upload, every existing
public filename and digest must be an exact subset of that package's candidate
set; after upload, the complete public set must match. Recovery therefore
cannot select, build, or silently combine different bytes.

Candidate construction also rejects untracked source and scans archive members,
metadata, and compiled binaries for local Windows, WSL, home, workspace, and
temporary paths. Rust source roots are remapped before the native builds.
