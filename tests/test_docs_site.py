"""Verify the kicad-monkey Blue Phosphor static documentation site builds cleanly."""

from __future__ import annotations

import sys
from pathlib import Path

PUBLIC_RELEASE_ROOT = Path(__file__).resolve().parents[1]
TOOLS_DIR = PUBLIC_RELEASE_ROOT / "tools"
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))


def test_cli_docs_up_to_date() -> None:
    import generate_cli_docs

    assert generate_cli_docs.generate(PUBLIC_RELEASE_ROOT, check=True) == 0


def test_generated_release_and_example_indexes_up_to_date() -> None:
    import generate_docs

    assert generate_docs.write_docs(PUBLIC_RELEASE_ROOT, check=True) == 0


def test_example_svg_previews_committed() -> None:
    import refresh_example_previews

    missing = refresh_example_previews.check_previews(PUBLIC_RELEASE_ROOT)
    assert missing == [], f"Missing committed SVG previews for examples: {missing}"


def test_resolve_release_channel_modes() -> None:
    import build_docs
    from generate_docs import ReleaseNoteEntry

    known = [
        ReleaseNoteEntry(
            version="2026.11.30",
            filename="2026.11.30.md",
            title="2026.11.30",
            summary="Release",
            has_breaking=False,
            body="",
        )
    ]
    assert build_docs.resolve_release_channel("prerelease", version="2026.11.30", releases=known, default_channel="stable") == "prerelease"
    assert build_docs.resolve_release_channel("stable", version="2026.12.1", releases=known, default_channel="prerelease") == "stable"
    assert build_docs.resolve_release_channel("auto", version="2026.11.30", releases=known, default_channel="prerelease") == "prerelease"
    assert build_docs.resolve_release_channel("auto", version="2026.12.1", releases=known, default_channel="stable") == "prerelease"
    assert build_docs.resolve_release_channel("auto", version="2026.11.30", releases=known, default_channel="stable") == "stable"


def test_docs_workflow_gated_to_release_and_manual_dispatch() -> None:
    wf = (PUBLIC_RELEASE_ROOT / ".github" / "workflows" / "docs.yml").read_text(encoding="utf-8")
    assert "push:" not in wf
    assert "pull_request:" not in wf
    assert "release:" in wf
    assert "types: [published]" in wf
    assert "workflow_dispatch:" in wf
    assert '--channel "${DOCS_CHANNEL}"' in wf


def test_docs_site_builds_prerelease_and_stable_channels(tmp_path: Path) -> None:
    import build_docs

    # 1. Default (prerelease) build
    pre_dir = tmp_path / "prerelease"
    pages, broken = build_docs.build_site(PUBLIC_RELEASE_ROOT, pre_dir)
    assert pages >= 95
    assert broken == [], f"Broken internal links: {broken}"

    index_html = (pre_dir / "index.html").read_text(encoding="utf-8")
    assert 'data-theme="blue"' in index_html
    assert "kicad-monkey-docs.css" in index_html
    assert "kicad monkey logo" in index_html
    assert 'opacity="0.56"' in index_html  # KiCad Monkey tail shade character ▒
    assert ">Rust</a>" in index_html
    assert "CLI (kcr)" in index_html
    assert 'class="mk-prerelease-banner"' in index_html
    assert 'data-channel="prerelease"' in index_html
    assert "&middot; pre-release</small>" in index_html
    assert '<meta name="robots" content="noindex, nofollow">' in index_html

    css = (pre_dir / "assets" / "kicad-monkey-docs.css").read_text(encoding="utf-8")
    assert "font-family: 'KiCad Stroke'" in css
    assert "--mk-accent: #0aadff" in css
    assert '[data-theme="light"]' in css
    assert ".mk-prerelease-banner" in css

    # Python API
    assert (pre_dir / "api" / "fab.html").is_file()

    # Expanded 4-page Rust portal
    for rust_page in ("index.html", "crates.html", "fab.html", "cookbook.html"):
        assert (pre_dir / "rust" / rust_page).is_file()

    # Expanded 4-page TypeSpec & Format Contracts + bundled raw files
    for fc_page in ("index.html", "codegen.html", "schemas.html", "fab_and_svg.html"):
        assert (pre_dir / "contracts" / fc_page).is_file()
    assert (pre_dir / "contracts" / "files" / "tsp" / "kicad_monkey" / "plotter-ir-a0.tsp").is_file()

    # All 21 public CLI commands (including plugin & daemon) + k3 parity guide + plugin guide
    assert (pre_dir / "cli" / "k3.html").is_file()
    assert (pre_dir / "cli" / "commands" / "fab.html").is_file()
    assert (pre_dir / "cli" / "commands" / "vdoc.html").is_file()
    assert (pre_dir / "cli" / "commands" / "daemon.html").is_file()
    assert (pre_dir / "cli" / "commands" / "plugin.html").is_file()
    assert (pre_dir / "guides" / "plugin.html").is_file()

    # Full per-version release archive with breaking badges + pager
    rel_index = (pre_dir / "releases" / "index.html").read_text(encoding="utf-8")
    assert 'data-kind="breaking"' in rel_index
    assert "2026.11.30" in rel_index
    assert "2026.5.31" in rel_index
    rel_latest = (pre_dir / "releases" / "2026.11.30.html").read_text(encoding="utf-8")
    assert "mk-pager" in rel_latest

    # 18-example filterable showcase gallery + committed SVG previews
    ex_index = (pre_dir / "examples" / "index.html").read_text(encoding="utf-8")
    assert 'id="ex-search"' in ex_index
    assert "Featured Examples" in ex_index
    assert (pre_dir / "examples" / "pcb_netclass_impedance_svg.html").is_file()
    assert (pre_dir / "examples" / "hello_pcb.html").is_file()

    assert (pre_dir / "fonts" / "index.html").is_file()
    assert (pre_dir / "assets" / "search-index.js").is_file()

    # 2. Explicit stable channel build (no banner, no noindex, stable version pill)
    stable_dir = tmp_path / "stable"
    s_pages, s_broken = build_docs.build_site(PUBLIC_RELEASE_ROOT, stable_dir, channel="stable")
    assert s_pages == pages
    assert s_broken == []
    stable_index = (stable_dir / "index.html").read_text(encoding="utf-8")
    assert 'class="mk-prerelease-banner"' not in stable_index
    assert 'data-channel="stable"' in stable_index
    assert "pre-release</small>" not in stable_index
    assert '<meta name="robots" content="noindex, nofollow">' not in stable_index


def test_all_committed_svgs_are_valid_xml() -> None:
    """Every committed SVG under assets/images/ must parse cleanly as strict XML."""
    import xml.etree.ElementTree as ET

    svgs = sorted((PUBLIC_RELEASE_ROOT / "assets" / "images").rglob("*.svg"))
    assert svgs, "Expected committed SVG assets"
    failures: list[str] = []
    for svg in svgs:
        try:
            ET.fromstring(svg.read_text(encoding="utf-8"))
        except ET.ParseError as exc:
            failures.append(f"{svg.relative_to(PUBLIC_RELEASE_ROOT)}: {exc}")
    assert not failures, "Malformed XML SVGs:\n" + "\n".join(failures)
