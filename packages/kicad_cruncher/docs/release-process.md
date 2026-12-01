# Release Process

`kicad-monkey` and `kicad-cruncher` publish together from one reviewed commit in
`wavenumber-eng/kicad_monkey` under a combined `vYYYY.MM.DD` release tag (for
example, `v2026.11.30`).

## Preflight

Before tagging, confirm the release commit on `main` has:

- matching versions across `pyproject.toml`, `src/py/kicad_monkey/_version.py`,
  `packages/kicad_cruncher/pyproject.toml`,
  `packages/kicad_cruncher/src/py/kicad_cruncher/_version.py`, `Cargo.toml`,
  changelogs, and dated release notes (`docs/releases/YYYY-MM-DD.md` and
  `packages/kicad_cruncher/docs/releases/YYYY-MM-DD.md`);
- full Rack, Rust, docs-site, wheel-validation, and `twine check` signoffs
  passing;
- explicit authorization to publish; and
- clean `Python & Rust CI` and `Docs` runs on `main`.

## Publish Both Packages

Create and push an annotated `vYYYY.MM.DD` tag on the reviewed `main` commit:

```powershell
git checkout main
git pull --ff-only
git tag -a v2026.11.30 -m "Release kicad-monkey and kicad-cruncher 2026.11.30"
git push origin v2026.11.30
```

Pushing `v*` triggers `.github/workflows/release.yml`, which builds both wheels
and sdists, runs `validate_wheel.py`, `validate_cruncher_wheel.py`,
`twine check`, and an isolated install smoke test, then publishes:

- `kicad-monkey` via PyPI Trusted Publishing environment `pypi-kicad-monkey`
- `kicad-cruncher` via PyPI Trusted Publishing environment `pypi-kicad-cruncher`

Watch the run:

```powershell
gh run list --repo wavenumber-eng/kicad_monkey --workflow release.yml --limit 5
```

## Recovery

Both publish jobs use `skip-existing: true`, so re-running a failed job is
idempotent if one package already uploaded. Published PyPI versions remain
immutable; if source bytes must change, cut a new dated version.
new date version or a same-day fourth-component version such as
`2026.9.7.1`; do not move a published tag.

## Workspace consumers

After both packages are public, update the downstream pins in
`appz/config/runtime-tools.jsonc`. The workspace continues to install the
Python `kicad-cruncher` CLI; the Rust CLI remains a separate release artifact.
