"""Explicit host snapshots, bounded lookup and corresponding native policies."""

import pytest
from kicad_monkey import KiCadModelResolver, KiCadModelSearchContext


def test_context_is_copied_and_does_not_reread_environment(tmp_path, monkeypatch):
    path = tmp_path / "body.step"
    path.write_bytes(b"body")
    variables = {"MODELS": str(tmp_path)}
    context = KiCadModelSearchContext(variables=variables, resolve_wrl_siblings=False)
    resolver = KiCadModelResolver.from_context(context)
    variables["MODELS"] = str(tmp_path / "wrong")
    monkeypatch.setenv("MODELS", "wrong")
    resolver.context().variables["MODELS"] = "wrong"
    for locator in ("${MODELS}/body.step", "$MODELS/body.step", "%MODELS%/body.step"):
        result = resolver.resolve(locator, project_root=None)
        assert result.payload == b"body" and result.resolved_name == "body.step"
        assert not hasattr(result, "resolved_path")


def test_project_root_wins_over_variable_and_missing_specific_path_is_not_searched(
    tmp_path,
):
    (tmp_path / "body.step").write_bytes(b"body")
    resolver = KiCadModelResolver.from_context(
        KiCadModelSearchContext(
            variables={"KIPRJMOD": "wrong"},
            search_dirs=(tmp_path,),
            resolve_wrl_siblings=False,
        )
    )
    assert (
        resolver.resolve("${KIPRJMOD}/body.step", project_root=tmp_path).payload
        == b"body"
    )
    assert not resolver.resolve(
        "${KIPRJMOD}/missing/body.step", project_root=tmp_path
    ).resolved


def test_tail_fallback_only_applies_to_braced_leading_variable(tmp_path):
    (tmp_path / "body.step").write_bytes(b"body")
    resolver = KiCadModelResolver.from_context(
        KiCadModelSearchContext(search_dirs=(tmp_path,))
    )
    assert (
        resolver.resolve("${MISSING}/body.step", project_root=None).payload == b"body"
    )
    for locator in ("$MISSING/body.step", "%MISSING%/body.step"):
        assert not resolver.resolve(locator, project_root=None).resolved


def test_recursive_search_exhausts_ambiguity_and_entry_budget(tmp_path):
    for name in ("a", "b"):
        (tmp_path / name).mkdir()
        (tmp_path / name / "BODY.step").write_bytes(b"body")
    resolver = KiCadModelResolver.from_context(
        KiCadModelSearchContext(search_dirs=(tmp_path,))
    )
    with pytest.raises(ValueError, match="Ambiguous"):
        resolver.resolve("body.step", project_root=None)
    resolver = KiCadModelResolver.from_context(
        KiCadModelSearchContext(search_dirs=(tmp_path,), max_search_entries=1)
    )
    with pytest.raises(ValueError, match="entry limit"):
        resolver.resolve("body.step", project_root=None)


def test_byte_limits_and_sibling_policy_are_explicit(tmp_path):
    path = tmp_path / "body.step"
    path.write_bytes(b"body")
    for siblings in (False, True):
        resolver = KiCadModelResolver.from_context(
            KiCadModelSearchContext(resolve_wrl_siblings=siblings)
        )
        result = resolver.resolve("body.wrl", project_root=tmp_path)
        assert result.resolved is siblings
        assert result.via_sibling is siblings
    with pytest.raises(ValueError, match="file limit"):
        resolver.resolve("body.step", project_root=tmp_path, max_bytes=3)
    path.write_bytes(b"")
    with pytest.raises(ValueError, match="empty"):
        resolver.resolve("body.step", project_root=tmp_path)


def test_recursive_search_does_not_follow_directory_symlinks(tmp_path):
    target = tmp_path / "outside"
    target.mkdir()
    (target / "body.step").write_bytes(b"body")
    root = tmp_path / "search"
    root.mkdir()
    try:
        (root / "link").symlink_to(target, target_is_directory=True)
    except OSError:
        pytest.skip("host does not permit directory symlinks")
    resolver = KiCadModelResolver.from_context(
        KiCadModelSearchContext(search_dirs=(root,))
    )
    assert not resolver.resolve("body.step", project_root=None).resolved
