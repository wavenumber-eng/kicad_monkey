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


def test_docs_site_builds_blue_phosphor_with_zero_broken_links(tmp_path: Path) -> None:
    import build_docs

    pages, broken = build_docs.build_site(PUBLIC_RELEASE_ROOT, tmp_path)
    assert pages >= 95
    assert broken == [], f"Broken internal links: {broken}"

    index_html = (tmp_path / "index.html").read_text(encoding="utf-8")
    assert 'data-theme="blue"' in index_html
    assert "kicad-monkey-docs.css" in index_html
    assert "kicad monkey logo" in index_html
    assert 'opacity="0.56"' in index_html  # KiCad Monkey tail shade character ▒
    assert ">Rust</a>" in index_html
    assert "CLI (kcr)" in index_html

    css = (tmp_path / "assets" / "kicad-monkey-docs.css").read_text(encoding="utf-8")
    assert "font-family: 'KiCad Stroke'" in css
    assert "--mk-accent: #0aadff" in css
    assert '[data-theme="light"]' in css

    # Python API
    assert (tmp_path / "api" / "fab.html").is_file()

    # Expanded 4-page Rust portal
    for rust_page in ("index.html", "crates.html", "fab.html", "cookbook.html"):
        assert (tmp_path / "rust" / rust_page).is_file()

    # Expanded 4-page TypeSpec & Format Contracts + bundled raw files
    for fc_page in ("index.html", "codegen.html", "schemas.html", "fab_and_svg.html"):
        assert (tmp_path / "contracts" / fc_page).is_file()
    assert (tmp_path / "contracts" / "files" / "tsp" / "kicad_monkey" / "plotter-ir-a0.tsp").is_file()

    # 17 core CLI commands (daemon & plugin excluded) + k3 parity guide
    assert (tmp_path / "cli" / "k3.html").is_file()
    assert (tmp_path / "cli" / "commands" / "fab.html").is_file()
    assert (tmp_path / "cli" / "commands" / "vdoc.html").is_file()
    assert not (tmp_path / "cli" / "commands" / "daemon.html").exists()
    assert not (tmp_path / "cli" / "commands" / "plugin.html").exists()

    # Full per-version release archive with breaking badges + pager
    rel_index = (tmp_path / "releases" / "index.html").read_text(encoding="utf-8")
    assert 'data-kind="breaking"' in rel_index
    assert "2026.11.30" in rel_index
    assert "2026.5.31" in rel_index
    rel_latest = (tmp_path / "releases" / "2026.11.30.html").read_text(encoding="utf-8")
    assert "mk-pager" in rel_latest

    # 18-example filterable showcase gallery + committed SVG previews
    ex_index = (tmp_path / "examples" / "index.html").read_text(encoding="utf-8")
    assert 'id="ex-search"' in ex_index
    assert "Featured Showcase" in ex_index
    assert (tmp_path / "examples" / "pcb_netclass_impedance_svg.html").is_file()
    assert (tmp_path / "examples" / "hello_pcb.html").is_file()

    assert (tmp_path / "fonts" / "index.html").is_file()
    assert (tmp_path / "assets" / "search-index.js").is_file()
