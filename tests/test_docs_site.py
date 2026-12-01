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


def test_docs_site_builds_blue_phosphor_with_zero_broken_links(tmp_path: Path) -> None:
    import build_docs

    pages, broken = build_docs.build_site(PUBLIC_RELEASE_ROOT, tmp_path)
    assert pages >= 25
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

    assert (tmp_path / "api" / "fab.html").is_file()
    assert (tmp_path / "rust" / "index.html").is_file()
    assert (tmp_path / "cli" / "commands" / "fab.html").is_file()
    assert (tmp_path / "cli" / "commands" / "vdoc.html").is_file()
    assert (tmp_path / "fonts" / "index.html").is_file()
    assert (tmp_path / "assets" / "search-index.js").is_file()
