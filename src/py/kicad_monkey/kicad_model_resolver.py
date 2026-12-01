"""Unified embedded + external STEP 3D model resolver for KiCad PCBs.

Single resolution policy shared across ``KiCadFabView``, ``kcr toon``,
``kcr pcb-svg``, ``kcr fab``, ``kcr vdoc``, and ``kcr pcb embed-models``:

1. ``kicad-embed://`` references resolve from footprint scope first, then board
   scope, through the per-board deduplicated ``embedded_file_decoder``.
2. Unless ``embedded_only=True``, external references resolve via
   ``kicad_library_extraction.KiCadModelResolver`` using installed KiCad
   ``KICAD<major>_3DMODEL_DIR`` defaults + highest non-beta ``fallback_model_dir``,
   user ``kicad_common.json`` ``environment.vars`` and ``system.extra_3d_search_dirs``,
   ``${KIPRJMOD}``, process environment variables, explicit ``search_dirs``, and
   automatic ``.wrl`` -> sibling ``.step``/``.stp`` substitution.
3. Truly WRL-only models (no ``.step``/``.stp`` sibling) are never mesh-converted;
   they emit a clear warning so callers fall back cleanly to pad outlines.
"""

from __future__ import annotations

import os
import weakref
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Literal

from kicad_monkey.kicad_embedded_resources import embedded_file_decoder

__all__ = [
    "ModelResolutionSummary",
    "PcbStepModelResolver",
    "ResolvedStepModel",
    "register_board_step_resolver",
    "resolve_board_step_resolver",
]

_MAX_MODEL_BYTES = 256 * 1024 * 1024
_STEP_EXTENSIONS = frozenset({".step", ".stp"})


@dataclass(frozen=True, slots=True)
class ResolvedStepModel:
    """One resolved STEP payload with provenance metadata."""

    source: Literal["embedded", "external", "wrl_sibling"]
    model_path: str
    resolved_path: Path | None
    name: str
    data: bytes


@dataclass(slots=True)
class ModelResolutionSummary:
    """Aggregated provenance & fallback summary for concise CLI logging."""

    embedded: int = 0
    external: int = 0
    wrl_sibling: int = 0
    wrl_only: list[tuple[str, str]] = field(default_factory=list)
    unresolved: list[tuple[str, str, str]] = field(default_factory=list)
    _seen_embedded: set[tuple[str, str]] = field(default_factory=set, repr=False)
    _seen_external: set[tuple[str, str]] = field(default_factory=set, repr=False)
    _seen_wrl_sibling: set[tuple[str, str]] = field(default_factory=set, repr=False)
    _seen_wrl_only: set[tuple[str, str]] = field(default_factory=set, repr=False)
    _seen_unresolved: set[tuple[str, str]] = field(default_factory=set, repr=False)

    def record_embedded(self, reference: str, model_path: str) -> None:
        key = (reference, model_path)
        if key not in self._seen_embedded:
            self._seen_embedded.add(key)
            self.embedded += 1

    def record_external(self, reference: str, model_path: str) -> None:
        key = (reference, model_path)
        if key not in self._seen_external:
            self._seen_external.add(key)
            self.external += 1

    def record_wrl_sibling(self, reference: str, model_path: str) -> None:
        key = (reference, model_path)
        if key not in self._seen_wrl_sibling:
            self._seen_wrl_sibling.add(key)
            self.wrl_sibling += 1

    def record_wrl_only(self, reference: str, model_path: str) -> None:
        key = (reference, model_path)
        if key not in self._seen_wrl_only:
            self._seen_wrl_only.add(key)
            self.wrl_only.append(key)

    def record_unresolved(self, reference: str, model_path: str, reason: str) -> None:
        key = (reference, model_path)
        if key not in self._seen_unresolved:
            self._seen_unresolved.add(key)
            self.unresolved.append((reference, model_path, reason))

    def summary_messages(self) -> list[tuple[Literal["info", "warn"], str, str]]:
        """Return concise ``(level, label, detail)`` rows for CruncherUI / logging."""
        out: list[tuple[Literal["info", "warn"], str, str]] = []
        total_resolved = self.embedded + self.external + self.wrl_sibling
        if total_resolved > 0 and (self.external > 0 or self.wrl_sibling > 0):
            parts: list[str] = []
            if self.embedded:
                parts.append(f"{self.embedded} embedded")
            if self.external:
                parts.append(f"{self.external} external")
            if self.wrl_sibling:
                parts.append(f"{self.wrl_sibling} via .wrl->.step sibling")
            out.append(("info", "3D Models resolved", ", ".join(parts)))
        if self.wrl_only:
            refs = ", ".join(ref for ref, _ in self.wrl_only[:6])
            more = f", +{len(self.wrl_only) - 6} more" if len(self.wrl_only) > 6 else ""
            out.append(
                (
                    "warn",
                    "WRL-only models (pad-outline fallback)",
                    f"{len(self.wrl_only)} ref(s) have no .step/.stp sibling: {refs}{more}",
                )
            )
        if self.unresolved:
            refs = ", ".join(ref for ref, _, _ in self.unresolved[:6])
            more = f", +{len(self.unresolved) - 6} more" if len(self.unresolved) > 6 else ""
            all_embedded_only = all("embedded-only" in reason for _, _, reason in self.unresolved)
            detail_verb = "skipped (--embedded-only)" if all_embedded_only else "not found"
            out.append(
                (
                    "warn",
                    "Unresolved 3D models (pad-outline fallback)",
                    f"{len(self.unresolved)} ref(s) {detail_verb}: {refs}{more}",
                )
            )
        return out


class PcbStepModelResolver:
    """Resolve embedded and external STEP 3D models for a KiCad PCB."""

    def __init__(
        self,
        pcb: Any,
        *,
        project_root: Path | None = None,
        embedded_only: bool | None = None,
        search_dirs: Sequence[Path] = (),
        env: Mapping[str, str] | None = None,
        include_installed_kicad: bool = True,
    ) -> None:
        try:
            self._pcb_ref: weakref.ReferenceType[Any] | None = weakref.ref(pcb)
            self._pcb_strong: Any | None = None
        except TypeError:
            self._pcb_ref = None
            self._pcb_strong = pcb
        src = getattr(pcb, "source_path", None)
        self._project_root = (
            Path(project_root)
            if project_root is not None
            else (Path(src).parent if src else None)
        )
        if embedded_only is None:
            env_flag = os.environ.get("KCR_EMBEDDED_MODELS_ONLY", "").strip().lower()
            self._embedded_only = env_flag in {"1", "true", "yes"}
        else:
            self._embedded_only = bool(embedded_only)
        self._search_dirs = tuple(Path(d) for d in search_dirs)
        self._env = env
        self._include_installed_kicad = include_installed_kicad
        self._decoder = embedded_file_decoder(pcb)
        self._external_resolver: Any | None = None
        self._external_cache: dict[str, Any] = {}
        self.summary = ModelResolutionSummary()

    @property
    def embedded_only(self) -> bool:
        return self._embedded_only

    def _get_external_resolver(self) -> Any:
        if self._external_resolver is None:
            from kicad_monkey.kicad_library_extraction import KiCadModelResolver

            self._external_resolver = KiCadModelResolver(
                dict(self._env) if self._env is not None else None,
                model_search_dirs=self._search_dirs or None,
                use_installed_kicad=self._include_installed_kicad,
                resolve_wrl_siblings=True,
            )
        return self._external_resolver

    def _resolve_external_cached(self, raw_path: str) -> Any:
        if raw_path in self._external_cache:
            return self._external_cache[raw_path]
        resolver = self._get_external_resolver()
        outcome = resolver.resolve(
            raw_path,
            project_root=self._project_root,
            max_bytes=_MAX_MODEL_BYTES,
        )
        self._external_cache[raw_path] = outcome
        return outcome

    def _pcb_obj(self) -> Any | None:
        if self._pcb_ref is not None:
            return self._pcb_ref()
        return self._pcb_strong

    def _find_embedded_entry(self, footprint: Any, name: str) -> Any | None:
        pcb = self._pcb_obj()
        owners = (footprint, pcb) if pcb is not None else (footprint,)
        for owner in owners:
            for entry in getattr(owner, "embedded_files", None) or ():
                if str(getattr(entry, "name", "") or "") == name and getattr(entry, "data", None):
                    return entry
        wanted = name.lower()
        for owner in owners:
            for entry in getattr(owner, "embedded_files", None) or ():
                if (
                    str(getattr(entry, "name", "") or "").lower() == wanted
                    and getattr(entry, "data", None)
                ):
                    return entry
        return None

    def resolve_model(
        self,
        footprint: Any,
        model: Any,
        *,
        reference: str = "?",
        warnings: list[str] | None = None,
    ) -> ResolvedStepModel | None:
        """Resolve one ``Model`` attachment to STEP bytes, or ``None`` if unavailable."""
        raw_path = str(getattr(model, "path", "") or "").strip()
        if not raw_path:
            return None

        if raw_path.startswith("kicad-embed://"):
            name = raw_path.removeprefix("kicad-embed://")
            ext = Path(name).suffix.lower()
            if ext == ".wrl":
                msg = (
                    f"{reference}: WRL-only embedded model {raw_path} "
                    "(STEP/STP required; falling back to pad outline)"
                )
                if warnings is not None:
                    warnings.append(msg)
                self.summary.record_wrl_only(reference, raw_path)
                return None
            if ext not in _STEP_EXTENSIONS:
                msg = f"{reference}: unsupported embedded model extension {raw_path}; expected .step/.stp"
                if warnings is not None:
                    warnings.append(msg)
                self.summary.record_unresolved(reference, raw_path, f"unsupported extension {ext}")
                return None
            entry = self._find_embedded_entry(footprint, name)
            try:
                data = self._decoder.decode(entry) if entry is not None else None
                if not data:
                    raise ValueError("embedded STEP payload is absent")
            except (ValueError, RuntimeError) as exc:
                if warnings is not None:
                    warnings.append(f"{reference}: {raw_path}: {exc}")
                self.summary.record_unresolved(reference, raw_path, str(exc))
                return None
            self.summary.record_embedded(reference, raw_path)
            return ResolvedStepModel(
                source="embedded",
                model_path=raw_path,
                resolved_path=None,
                name=Path(name).name,
                data=bytes(data),
            )

        if self._embedded_only:
            msg = f"{reference}: external model {raw_path} skipped (--embedded-only)"
            if warnings is not None:
                warnings.append(msg)
            self.summary.record_unresolved(reference, raw_path, "skipped (--embedded-only)")
            return None

        raw_ext = Path(raw_path).suffix.lower()
        if raw_ext and raw_ext not in _STEP_EXTENSIONS and raw_ext != ".wrl":
            msg = f"{reference}: unsupported model extension {raw_path}; expected .step/.stp"
            if warnings is not None:
                warnings.append(msg)
            self.summary.record_unresolved(reference, raw_path, f"unsupported extension {raw_ext}")
            return None

        from kicad_monkey.kicad_library_extraction import KiCadModelResolutionStatus

        try:
            outcome = self._resolve_external_cached(raw_path)
        except ValueError as exc:
            if warnings is not None:
                warnings.append(f"{reference}: {raw_path}: {exc}; falling back to pad outline")
            self.summary.record_unresolved(reference, raw_path, str(exc))
            return None

        if outcome.status != KiCadModelResolutionStatus.RESOLVED or not outcome.payload:
            if outcome.status == KiCadModelResolutionStatus.VARIABLE_UNRESOLVED:
                reason = "unresolved KiCad path variable"
            elif raw_ext == ".wrl":
                reason = "WRL-only or missing STEP model not found via KiCad preferences/env"
            else:
                reason = "external STEP model not found via KiCad preferences/env"
            if warnings is not None:
                warnings.append(f"{reference}: {raw_path}: {reason}; falling back to pad outline")
            self.summary.record_unresolved(reference, raw_path, reason)
            return None

        resolved_name = str(outcome.resolved_name or Path(raw_path).name)
        resolved_ext = Path(resolved_name).suffix.lower()
        if resolved_ext == ".wrl":
            msg = (
                f"{reference}: WRL-only model {raw_path} (no .step/.stp sibling found; "
                "falling back to pad outline)"
            )
            if warnings is not None:
                warnings.append(msg)
            self.summary.record_wrl_only(reference, raw_path)
            return None
        if resolved_ext not in _STEP_EXTENSIONS:
            msg = f"{reference}: resolved model {resolved_name} is not STEP/STP"
            if warnings is not None:
                warnings.append(msg)
            self.summary.record_unresolved(reference, raw_path, f"unsupported extension {resolved_ext}")
            return None

        source: Literal["external", "wrl_sibling"] = (
            "wrl_sibling" if outcome.via_sibling or raw_ext == ".wrl" else "external"
        )
        if source == "wrl_sibling":
            self.summary.record_wrl_sibling(reference, raw_path)
        else:
            self.summary.record_external(reference, raw_path)
        return ResolvedStepModel(
            source=source,
            model_path=raw_path,
            resolved_path=None,
            name=resolved_name,
            data=bytes(outcome.payload),
        )


_BOARD_STEP_RESOLVER_CACHE: weakref.WeakKeyDictionary[
    Any, dict[tuple[str, bool], PcbStepModelResolver]
] = weakref.WeakKeyDictionary()
_BOARD_EMBEDDED_ONLY_CACHE: weakref.WeakKeyDictionary[Any, bool] = (
    weakref.WeakKeyDictionary()
)


def register_board_step_resolver(
    pcb: Any,
    resolver: PcbStepModelResolver,
    *,
    keys: Sequence[tuple[str, bool]],
    embedded_only: bool | None = None,
) -> None:
    """Register a pre-configured ``PcbStepModelResolver`` for ``pcb`` without mutating ``pcb.__dict__``."""
    try:
        cache = _BOARD_STEP_RESOLVER_CACHE.get(pcb)
        if cache is None:
            cache = {}
            _BOARD_STEP_RESOLVER_CACHE[pcb] = cache
        for key in keys:
            cache[key] = resolver
        if embedded_only is not None:
            _BOARD_EMBEDDED_ONLY_CACHE[pcb] = bool(embedded_only)
    except TypeError:
        return


def resolve_board_step_resolver(
    pcb: Any,
    *,
    project_root: Path | None = None,
    embedded_only: bool | None = None,
) -> PcbStepModelResolver:
    """Return a cached per-board ``PcbStepModelResolver`` matching ``embedded_only``."""
    src = getattr(pcb, "source_path", None)
    effective_root = (
        Path(project_root)
        if project_root is not None
        else (Path(src).parent if src else None)
    )
    if embedded_only is None:
        try:
            cached_flag = _BOARD_EMBEDDED_ONLY_CACHE.get(pcb)
        except TypeError:
            cached_flag = None
        effective_embedded_only = (
            bool(cached_flag)
            if cached_flag is not None
            else bool(getattr(pcb, "_kcr_embedded_models_only", False))
        )
    else:
        effective_embedded_only = bool(embedded_only)
    root_key = str(effective_root.resolve()) if effective_root is not None else ""
    key = (root_key, effective_embedded_only)
    try:
        cache = _BOARD_STEP_RESOLVER_CACHE.get(pcb)
        if cache is None:
            cache = {}
            _BOARD_STEP_RESOLVER_CACHE[pcb] = cache
    except TypeError:
        return PcbStepModelResolver(
            pcb,
            project_root=effective_root,
            embedded_only=effective_embedded_only,
        )
    resolver = cache.get(key)
    if resolver is None:
        resolver = PcbStepModelResolver(
            pcb,
            project_root=effective_root,
            embedded_only=effective_embedded_only,
        )
        cache[key] = resolver
    return resolver
