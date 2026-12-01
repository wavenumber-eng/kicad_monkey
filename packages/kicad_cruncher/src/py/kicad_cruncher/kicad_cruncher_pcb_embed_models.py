"""Embed or re-embed resolved STEP 3D models into a KiCad PCB or footprint.

Implements ``kcr pcb embed-models``:

- Resolves external STEP/STP models and ``.wrl`` -> sibling ``.step``/``.stp``
  models via ``kicad_monkey.kicad_model_resolver.PcbStepModelResolver``
  (using installed KiCad paths, ``kicad_common.json`` environment variables and
  ``system.extra_3d_search_dirs``, ``${KIPRJMOD}``, process env, and any explicit
  ``--model-search-dir`` roots).
- Never converts VRML/``.wrl`` meshes to STEP; truly WRL-only models are left
  untouched and reported clearly as warnings.
- Encodes embedded files in KiCad 10.0.8 native format (one-shot zstd level 15
  with frame content size + KiCad legacy-tail MMH3-128 checksum) via
  ``EmbeddedFile.from_kicad_bytes`` so KiCad 10.0.8, Python Monkey, and Rust
  ``kicad-monkey-core`` all decode them natively.
- Deduplicates payloads by SHA-256 at board scope for ``.kicad_pcb`` files (or
  footprint scope for standalone ``.kicad_mod`` files) and preserves lossless
  S-expression round-trip fidelity.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import logging
import os
import re
import shutil
import tempfile
import time
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from kicad_monkey import KiCadFootprint, KiCadPcb
from kicad_monkey.kicad_embedded_resources import embedded_file_decoder
from kicad_monkey.kicad_model import EmbeddedFile
from kicad_monkey.kicad_model_resolver import PcbStepModelResolver

from kicad_cruncher._cruncher_console import CruncherUI, format_size
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import _resolve_project_pcb

log = logging.getLogger(__name__)

_SAFE_NAME_RE = re.compile(r"[^A-Za-z0-9._ -]+")


@dataclass(frozen=True, slots=True)
class EmbedModelsOptions:
    """Options controlling ``embed_models_in_file``."""

    output_path: Path | None = None
    pcbdoc: str | None = None
    dry_run: bool = False
    re_embed: bool = False
    prune_unused: bool = False
    backup: bool = False
    search_dirs: tuple[Path, ...] = ()
    include_installed_kicad: bool = True
    refs: tuple[str, ...] = ()
    update_project_library: bool = False


@dataclass(slots=True)
class EmbedModelIssue:
    """One model reference that could not be embedded."""

    reference: str
    model_path: str
    kind: str  # "wrl_only" | "unresolved"
    reason: str


@dataclass(slots=True)
class EmbedModelsResult:
    """Structured outcome returned by ``embed_models_in_file``."""

    input_path: Path
    output_path: Path
    scope: str  # "board" | "footprint"
    dry_run: bool
    wrote_file: bool
    backup_path: Path | None = None
    models_embedded: int = 0
    models_wrl_upgraded: int = 0
    models_already_embedded: int = 0
    models_re_encoded: int = 0
    unique_payloads: int = 0
    pruned_entries: int = 0
    total_raw_bytes: int = 0
    total_encoded_bytes: int = 0
    issues: list[EmbedModelIssue] = field(default_factory=list)
    updated_library_footprints: list[str] = field(default_factory=list)
    elapsed_s: float = 0.0

    @property
    def changed(self) -> bool:
        return (
            self.models_embedded > 0
            or self.models_wrl_upgraded > 0
            or self.models_re_encoded > 0
            or self.pruned_entries > 0
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema": "kicad_cruncher.pcb_embed_models.a0",
            "input": str(self.input_path),
            "output": str(self.output_path),
            "scope": self.scope,
            "dry_run": self.dry_run,
            "changed": self.changed,
            "wrote_file": self.wrote_file,
            "backup": str(self.backup_path) if self.backup_path else None,
            "counts": {
                "embedded_new": self.models_embedded,
                "wrl_upgraded_to_step": self.models_wrl_upgraded,
                "already_embedded": self.models_already_embedded,
                "re_encoded": self.models_re_encoded,
                "unique_payloads": self.unique_payloads,
                "pruned_entries": self.pruned_entries,
                "library_footprints_updated": len(self.updated_library_footprints),
                "wrl_only_skipped": sum(1 for i in self.issues if i.kind == "wrl_only"),
                "unresolved_skipped": sum(1 for i in self.issues if i.kind == "unresolved"),
            },
            "bytes": {
                "raw_step_bytes": self.total_raw_bytes,
                "encoded_base64_bytes": self.total_encoded_bytes,
            },
            "updated_library_footprints": list(self.updated_library_footprints),
            "issues": [
                {
                    "reference": issue.reference,
                    "model_path": issue.model_path,
                    "kind": issue.kind,
                    "reason": issue.reason,
                }
                for issue in self.issues
            ],
            "elapsed_s": round(self.elapsed_s, 4),
        }


def _sanitize_embed_filename(name: str) -> str:
    base = Path(name.replace("\\", "/")).name.strip()
    if not base:
        base = "model.step"
    cleaned = _SAFE_NAME_RE.sub("_", base).strip()
    if not cleaned:
        cleaned = "model.step"
    return cleaned


def _claim_embed_name(
    preferred_name: str,
    payload_sha256: str,
    *,
    sha_to_name: dict[str, str],
    lower_to_name: dict[str, str],
    name_to_sha: dict[str, str],
) -> str:
    """Return a deduplicated embedded filename, disambiguating collisions deterministically."""
    existing = sha_to_name.get(payload_sha256)
    if existing is not None:
        return existing

    clean = _sanitize_embed_filename(preferred_name)
    lower = clean.lower()
    if lower not in lower_to_name:
        sha_to_name[payload_sha256] = clean
        lower_to_name[lower] = clean
        name_to_sha[clean] = payload_sha256
        return clean

    stem = Path(clean).stem
    suffix = Path(clean).suffix or ".step"
    candidate = f"{stem}__{payload_sha256[:8]}{suffix}"
    index = 2
    while candidate.lower() in lower_to_name:
        candidate = f"{stem}__{payload_sha256[:8]}_{index}{suffix}"
        index += 1
    sha_to_name[payload_sha256] = candidate
    lower_to_name[candidate.lower()] = candidate
    name_to_sha[candidate] = payload_sha256
    return candidate


def _resolve_target_input(raw_file: str | None, pcbdoc: str | None) -> tuple[Path, str]:
    """Resolve explicit or auto-detected ``.kicad_pcb`` / ``.kicad_pro`` / ``.kicad_mod``."""
    if raw_file:
        candidate = Path(raw_file).resolve()
    else:
        pcbs = sorted(Path.cwd().glob("*.kicad_pcb"))
        pros = sorted(Path.cwd().glob("*.kicad_pro"))
        mods = sorted(Path.cwd().glob("*.kicad_mod"))
        if len(pros) == 1:
            candidate = pros[0].resolve()
        elif len(pcbs) == 1:
            candidate = pcbs[0].resolve()
        elif len(mods) == 1:
            candidate = mods[0].resolve()
        else:
            raise ValueError(
                "Specify a .kicad_pcb, .kicad_pro, or .kicad_mod file, "
                "or run in a directory with exactly one KiCad board/project"
            )
    if not candidate.is_file():
        raise FileNotFoundError(f"Input file not found: {candidate}")
    suffix = candidate.suffix.lower()
    if suffix == ".kicad_pro":
        return _resolve_project_pcb(candidate, pcbdoc).resolve(), "board"
    if suffix == ".kicad_pcb":
        return candidate, "board"
    if suffix == ".kicad_mod":
        return candidate, "footprint"
    raise ValueError(
        f"Unsupported input {candidate.name!r}; expected .kicad_pcb, .kicad_pro, or .kicad_mod"
    )


def _atomic_write_text(
    output_path: Path,
    text: str,
    *,
    backup_target: Path | None = None,
) -> Path | None:
    """Write ``text`` atomically to ``output_path``, optionally creating a ``.bak`` copy."""
    output_path.parent.mkdir(parents=True, exist_ok=True)
    backup_path: Path | None = None
    if backup_target is not None and backup_target.is_file():
        backup_path = backup_target.with_name(backup_target.name + ".bak")
        shutil.copy2(backup_target, backup_path)
    existing_mode: int | None = None
    if output_path.is_file():
        try:
            existing_mode = output_path.stat().st_mode & 0o777
        except OSError:
            existing_mode = None
    fd, tmp_name = tempfile.mkstemp(
        prefix=f".{output_path.stem}-embed-",
        suffix=".tmp",
        dir=str(output_path.parent),
    )
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(text)
            handle.flush()
            os.fsync(handle.fileno())
        if existing_mode is not None:
            try:
                os.chmod(tmp_path, existing_mode)
            except OSError:
                pass
        os.replace(tmp_path, output_path)
    except BaseException:
        tmp_path.unlink(missing_ok=True)
        raise
    return backup_path


def _footprint_ref(footprint: Any) -> str:
    if hasattr(footprint, "get_property_value"):
        val = str(footprint.get_property_value("Reference", "") or "").strip()
        if val:
            return val
    for prop in getattr(footprint, "properties", None) or ():
        if getattr(prop, "name", None) == "Reference":
            val = str(getattr(prop, "value", "") or "").strip()
            if val:
                return val
    return str(getattr(footprint, "name", "") or "?")


def _check_kicad_lock_files(target_path: Path) -> None:
    """Refuse in-place writes while KiCad lock files are present beside ``target_path``."""
    from kicad_cruncher.kicad_cruncher_live_ipc import check_kicad_lock_files

    check_kicad_lock_files(
        target_path,
        hint=f"close KiCad before modifying {target_path.name} in place, or use --dry-run / -o OUTPUT",
    )


def _parse_refs_filter(raw_refs: Sequence[str] | None) -> tuple[str, ...]:
    out: list[str] = []
    seen: set[str] = set()
    for raw in raw_refs or ():
        for tok in str(raw).split(","):
            ref = tok.strip()
            if ref and ref not in seen:
                seen.add(ref)
                out.append(ref)
    return tuple(out)


def _discover_project_pretty_libs(project_root: Path) -> dict[str, Path]:
    """Map project-local footprint library names to ``.pretty`` dirs strictly inside ``project_root``."""
    from kicad_monkey import parse_sexp

    resolved_root = project_root.resolve()
    libs: dict[str, Path] = {}

    # 1. Project fp-lib-table (${KIPRJMOD}/...) parsed via S-expressions
    fp_lib_table = resolved_root / "fp-lib-table"
    if fp_lib_table.is_file():
        try:
            tree = parse_sexp(fp_lib_table.read_text(encoding="utf-8", errors="replace"))
            if isinstance(tree, list):
                for node in tree:
                    if not (isinstance(node, list) and node and str(node[0]) == "lib"):
                        continue
                    lib_name = ""
                    raw_uri = ""
                    for item in node[1:]:
                        if isinstance(item, list) and len(item) >= 2:
                            key = str(item[0])
                            val = str(item[1]).strip()
                            if key == "name":
                                lib_name = val
                            elif key == "uri":
                                raw_uri = val
                    if not lib_name or "${KIPRJMOD}" not in raw_uri:
                        continue
                    expanded = raw_uri.replace("${KIPRJMOD}", str(resolved_root))
                    lib_dir = Path(expanded).resolve()
                    if lib_dir.is_dir() and lib_dir.is_relative_to(resolved_root):
                        libs.setdefault(lib_name, lib_dir)
        except (OSError, ValueError):
            pass

    # 2. Direct and 1-level nested *.pretty directories under project_root
    for candidate in sorted(resolved_root.glob("*.pretty")) + sorted(
        resolved_root.glob("*/*.pretty")
    ):
        if candidate.is_dir():
            resolved = candidate.resolve()
            if resolved.is_relative_to(resolved_root):
                libs.setdefault(candidate.stem, resolved)
    return libs


def _resolve_local_footprint_mod(
    library_link: str,
    local_libs: dict[str, Path],
) -> Path | None:
    link = str(library_link or "").strip()
    if not link:
        return None
    if ":" in link:
        lib_name, fp_name = link.split(":", 1)
        fp_only = fp_name.strip()
        if not fp_only or "/" in fp_only or "\\" in fp_only or ".." in fp_only:
            return None
        # When an explicit library prefix is present, only match that exact local library.
        lib_dir = local_libs.get(lib_name.strip())
        if lib_dir is None:
            return None
        candidate = (lib_dir / f"{fp_only}.kicad_mod").resolve()
        return candidate if (candidate.is_relative_to(lib_dir) and candidate.is_file()) else None
    fp_only = link
    if "/" in fp_only or "\\" in fp_only or ".." in fp_only:
        return None
    for lib_dir in local_libs.values():
        candidate = (lib_dir / f"{fp_only}.kicad_mod").resolve()
        if candidate.is_relative_to(lib_dir) and candidate.is_file():
            return candidate
    return None


def _embed_into_pcb(
    target_path: Path,
    output_path: Path,
    options: EmbedModelsOptions,
) -> EmbedModelsResult:
    started = time.perf_counter()
    if not options.dry_run and output_path.resolve() == target_path.resolve():
        _check_kicad_lock_files(target_path)
    pcb = KiCadPcb.from_file(target_path)
    decoder = embedded_file_decoder(pcb)
    resolver = PcbStepModelResolver(
        pcb,
        project_root=target_path.parent,
        embedded_only=False,
        search_dirs=options.search_dirs,
        include_installed_kicad=options.include_installed_kicad,
    )

    result = EmbedModelsResult(
        input_path=target_path,
        output_path=output_path,
        scope="board",
        dry_run=options.dry_run,
        wrote_file=False,
    )

    non_model_board_entries: list[EmbeddedFile] = []
    original_board_models: dict[str, EmbeddedFile] = {}
    original_board_models_lower: dict[str, EmbeddedFile] = {}
    preserved_board_models: dict[str, EmbeddedFile] = {}
    retained_skipped_board_models: dict[str, EmbeddedFile] = {}
    sha_to_name: dict[str, str] = {}
    lower_to_name: dict[str, str] = {}
    name_to_sha: dict[str, str] = {}
    name_to_raw_bytes: dict[str, bytes] = {}

    for entry in list(pcb.embedded_files):
        entry_name = str(getattr(entry, "name", "") or "")
        if str(getattr(entry, "file_type", "") or "").lower() != "model":
            non_model_board_entries.append(entry)
            if entry_name:
                lower_to_name[entry_name.lower()] = entry_name
            continue
        if not entry_name:
            if options.re_embed or options.prune_unused:
                result.pruned_entries += 1
            continue
        original_board_models[entry_name] = entry
        original_board_models_lower[entry_name.lower()] = entry
        try:
            raw = decoder.decode(entry)
        except ValueError:
            raw = None
        if raw:
            sha = hashlib.sha256(raw).hexdigest()
            if not options.re_embed:
                preserved_board_models[entry_name] = entry
                sha_to_name.setdefault(sha, entry_name)
                lower_to_name[entry_name.lower()] = entry_name
                name_to_sha[entry_name] = sha
                name_to_raw_bytes[entry_name] = raw
        elif not options.re_embed:
            if options.prune_unused:
                result.pruned_entries += 1
            else:
                preserved_board_models[entry_name] = entry
                lower_to_name[entry_name.lower()] = entry_name

    selected_refs = set(options.refs)

    # Pre-reserve names of any existing non-STEP, corrupt/unreadable, or
    # unselected-footprint embedded references so --re-embed cannot collide
    # with skipped kicad-embed:// payloads or duplicate shared payloads.
    if options.re_embed:
        for fp in pcb.footprints:
            fp_unselected = bool(selected_refs) and _footprint_ref(fp) not in selected_refs
            for model in getattr(fp, "models", None) or ():
                raw_path = str(getattr(model, "path", "") or "").strip()
                if not raw_path.startswith("kicad-embed://"):
                    continue
                ename = raw_path.removeprefix("kicad-embed://")
                orig = original_board_models_lower.get(ename.lower())
                if orig is None:
                    continue
                is_non_step = Path(ename).suffix.lower() not in {".step", ".stp"}
                raw_bytes: bytes | None = None
                try:
                    raw_bytes = decoder.decode(orig)
                except ValueError:
                    raw_bytes = None
                if fp_unselected or is_non_step or not raw_bytes:
                    lower_to_name[orig.name.lower()] = orig.name
                    if fp_unselected and raw_bytes:
                        sha = hashlib.sha256(raw_bytes).hexdigest()
                        sha_to_name.setdefault(sha, orig.name)
                        name_to_sha[orig.name] = sha
                        name_to_raw_bytes[orig.name] = raw_bytes

    matched_refs: set[str] = set()
    touched_library_links: list[str] = []
    new_board_entries: dict[str, EmbeddedFile] = {}
    referenced_board_names: set[str] = set()
    kept_footprint_embed_names: dict[int, set[str]] = {}

    for fp in pcb.footprints:
        ref = _footprint_ref(fp)
        fp_kept: set[str] = set()
        if selected_refs and ref not in selected_refs:
            # Preserve all existing kicad-embed:// references on unselected footprints
            for model in getattr(fp, "models", None) or ():
                raw_path = str(getattr(model, "path", "") or "").strip()
                if raw_path.startswith("kicad-embed://"):
                    ename = raw_path.removeprefix("kicad-embed://")
                    fp_kept.add(ename.lower())
                    referenced_board_names.add(ename.lower())
                    if options.re_embed:
                        orig = original_board_models_lower.get(ename.lower())
                        if orig is not None:
                            retained_skipped_board_models[orig.name] = orig
                            lower_to_name[orig.name.lower()] = orig.name
            kept_footprint_embed_names[id(fp)] = fp_kept
            continue

        if selected_refs:
            matched_refs.add(ref)
        fp_mutated = False
        for model in getattr(fp, "models", None) or ():
            raw_path = str(getattr(model, "path", "") or "").strip()
            if not raw_path:
                continue

            if raw_path.startswith("kicad-embed://"):
                embed_name = raw_path.removeprefix("kicad-embed://")
                ext = Path(embed_name).suffix.lower()
                if ext == ".wrl":
                    result.issues.append(
                        EmbedModelIssue(
                            reference=ref,
                            model_path=raw_path,
                            kind="wrl_only",
                            reason="Embedded WRL model cannot be converted to STEP",
                        )
                    )
                    fp_kept.add(embed_name.lower())
                    referenced_board_names.add(embed_name.lower())
                    if options.re_embed:
                        orig = original_board_models_lower.get(embed_name.lower())
                        if orig is not None:
                            retained_skipped_board_models[orig.name] = orig
                            lower_to_name[orig.name.lower()] = orig.name
                    continue

                resolved = resolver.resolve_model(fp, model, reference=ref)
                if resolved is None:
                    result.issues.append(
                        EmbedModelIssue(
                            reference=ref,
                            model_path=raw_path,
                            kind="unresolved",
                            reason="Embedded payload missing or unreadable",
                        )
                    )
                    fp_kept.add(embed_name.lower())
                    referenced_board_names.add(embed_name.lower())
                    if options.re_embed:
                        orig = original_board_models_lower.get(embed_name.lower())
                        if orig is not None:
                            retained_skipped_board_models[orig.name] = orig
                            lower_to_name[orig.name.lower()] = orig.name
                    continue

                if not options.re_embed:
                    result.models_already_embedded += 1
                    fp_kept.add(embed_name.lower())
                    referenced_board_names.add(embed_name.lower())
                    continue

                # --re-embed: deduplicate & re-encode at board scope in KiCad 10.0.8 native format
                payload = resolved.data
                sha = hashlib.sha256(payload).hexdigest()
                canon_name = _claim_embed_name(
                    embed_name,
                    sha,
                    sha_to_name=sha_to_name,
                    lower_to_name=lower_to_name,
                    name_to_sha=name_to_sha,
                )
                if canon_name not in new_board_entries:
                    new_board_entries[canon_name] = EmbeddedFile.from_kicad_bytes(
                        canon_name, "model", payload
                    )
                    name_to_raw_bytes[canon_name] = payload
                new_uri = f"kicad-embed://{canon_name}"
                model.path = new_uri
                referenced_board_names.add(canon_name.lower())
                result.models_re_encoded += 1
                fp_mutated = True
                continue

            # External model path -> resolve STEP (or .wrl -> .step/.stp sibling)
            resolved = resolver.resolve_model(fp, model, reference=ref)
            if resolved is None:
                raw_ext = Path(raw_path).suffix.lower()
                # Check if resolver recorded this as wrl_only vs unresolved
                is_wrl_only = any(
                    r == ref and p == raw_path for r, p in resolver.summary.wrl_only
                )
                if is_wrl_only:
                    result.issues.append(
                        EmbedModelIssue(
                            reference=ref,
                            model_path=raw_path,
                            kind="wrl_only",
                            reason="WRL-only model (no .step/.stp sibling; not converted)",
                        )
                    )
                else:
                    reason = next(
                        (rsn for r, p, rsn in resolver.summary.unresolved if r == ref and p == raw_path),
                        "Model not found via KiCad preferences/env"
                        if raw_ext != ".wrl"
                        else "WRL model and .step/.stp sibling not found",
                    )
                    result.issues.append(
                        EmbedModelIssue(
                            reference=ref,
                            model_path=raw_path,
                            kind="unresolved",
                            reason=reason,
                        )
                    )
                continue

            payload = resolved.data
            sha = hashlib.sha256(payload).hexdigest()
            canon_name = _claim_embed_name(
                resolved.name,
                sha,
                sha_to_name=sha_to_name,
                lower_to_name=lower_to_name,
                name_to_sha=name_to_sha,
            )
            if canon_name not in preserved_board_models and canon_name not in new_board_entries:
                new_board_entries[canon_name] = EmbeddedFile.from_kicad_bytes(
                    canon_name, "model", payload
                )
                name_to_raw_bytes[canon_name] = payload
            model.path = f"kicad-embed://{canon_name}"
            referenced_board_names.add(canon_name.lower())
            fp_mutated = True
            if resolved.source == "wrl_sibling":
                result.models_wrl_upgraded += 1
            else:
                result.models_embedded += 1

        if fp_mutated:
            lib_link = str(getattr(fp, "library_link", "") or getattr(fp, "name", "") or "").strip()
            if lib_link and lib_link not in touched_library_links:
                touched_library_links.append(lib_link)
        kept_footprint_embed_names[id(fp)] = fp_kept

    if selected_refs:
        for missing_ref in options.refs:
            if missing_ref not in matched_refs:
                result.issues.append(
                    EmbedModelIssue(
                        reference=missing_ref,
                        model_path="",
                        kind="unresolved",
                        reason="Reference designator not found on board",
                    )
                )

    # Assemble final board-level embedded_files (deduplicated by lowercase name)
    final_board_models: list[EmbeddedFile] = []
    seen_final_lower: set[str] = set()

    def _append_final(entry: EmbeddedFile) -> None:
        key = str(getattr(entry, "name", "") or "").lower()
        if key and key in seen_final_lower:
            return
        if key:
            seen_final_lower.add(key)
        final_board_models.append(entry)

    if options.re_embed:
        for entry in retained_skipped_board_models.values():
            _append_final(entry)
        for entry in new_board_entries.values():
            _append_final(entry)
        old_model_names = set(original_board_models_lower.keys())
        new_model_names = {str(e.name or "").lower() for e in final_board_models}
        result.pruned_entries += len(old_model_names - new_model_names)
    else:
        for name, entry in preserved_board_models.items():
            if options.prune_unused and name.lower() not in referenced_board_names:
                result.pruned_entries += 1
                continue
            _append_final(entry)
        for entry in new_board_entries.values():
            _append_final(entry)

    # Prune footprint-scope model entries on --re-embed or --prune-unused,
    # while keeping any skipped kicad-embed:// entries recorded in kept_names.
    if options.re_embed or options.prune_unused:
        for fp in pcb.footprints:
            fp_entries = list(getattr(fp, "embedded_files", None) or ())
            if not fp_entries:
                continue
            kept_names = kept_footprint_embed_names.get(id(fp), set())
            new_fp_entries: list[EmbeddedFile] = []
            for entry in fp_entries:
                is_model = str(getattr(entry, "file_type", "") or "").lower() == "model"
                entry_name = str(getattr(entry, "name", "") or "").lower()
                if is_model and entry_name not in kept_names:
                    result.pruned_entries += 1
                    continue
                new_fp_entries.append(entry)
            fp.embedded_files = new_fp_entries
            if not new_fp_entries and hasattr(fp, "_has_embedded_files"):
                fp._has_embedded_files = False

    pcb.embedded_files = [*non_model_board_entries, *final_board_models]
    if not pcb.embedded_files and hasattr(pcb, "_has_embedded_files"):
        pcb._has_embedded_files = False
    result.unique_payloads = len(final_board_models)
    result.total_encoded_bytes = sum(len(str(e.data or "")) for e in final_board_models)
    result.total_raw_bytes = sum(
        len(name_to_raw_bytes.get(str(e.name or ""), b"")) for e in final_board_models
    )

    # Pre-resolve project-local .kicad_mod targets and validate lock files BEFORE
    # mutating the board on disk so a locked .kicad_mod never leaves partial writes.
    library_mod_targets: list[Path] = []
    if options.update_project_library and touched_library_links:
        if (not options.dry_run) and output_path.resolve() != target_path.resolve():
            raise RuntimeError(
                "--update-project-library edits project-local .kicad_mod files in place "
                "and cannot be combined with -o/--output (use --dry-run to preview)"
            )
        local_libs = _discover_project_pretty_libs(target_path.parent)
        seen_mods: set[Path] = set()
        for lib_link in touched_library_links:
            mod_path = _resolve_local_footprint_mod(lib_link, local_libs)
            if mod_path is None or mod_path in seen_mods:
                continue
            seen_mods.add(mod_path)
            if not options.dry_run:
                _check_kicad_lock_files(mod_path)
            library_mod_targets.append(mod_path)

    should_write = (not options.dry_run) and (
        result.changed or output_path.resolve() != target_path.resolve()
    )
    if should_write:
        serialized = pcb.to_string()
        backup_target = (
            target_path
            if options.backup and output_path.resolve() == target_path.resolve()
            else None
        )
        result.backup_path = _atomic_write_text(
            output_path, serialized, backup_target=backup_target
        )
        result.wrote_file = True

    if library_mod_targets:
        fp_search_dirs = (*options.search_dirs, target_path.parent)
        for mod_path in library_mod_targets:
            fp_opts = EmbedModelsOptions(
                output_path=None,
                dry_run=options.dry_run,
                re_embed=options.re_embed,
                prune_unused=options.prune_unused,
                backup=options.backup,
                search_dirs=fp_search_dirs,
                include_installed_kicad=options.include_installed_kicad,
            )
            fp_res = _embed_into_footprint(mod_path, mod_path, fp_opts)
            if fp_res.changed or fp_res.wrote_file:
                result.updated_library_footprints.append(str(mod_path))

    result.elapsed_s = time.perf_counter() - started
    return result


def _embed_into_footprint(
    target_path: Path,
    output_path: Path,
    options: EmbedModelsOptions,
) -> EmbedModelsResult:
    started = time.perf_counter()
    if not options.dry_run and output_path.resolve() == target_path.resolve():
        _check_kicad_lock_files(target_path)
    fp = KiCadFootprint.from_file(target_path)
    decoder = embedded_file_decoder(fp)
    resolver = PcbStepModelResolver(
        fp,
        project_root=target_path.parent,
        embedded_only=False,
        search_dirs=options.search_dirs,
        include_installed_kicad=options.include_installed_kicad,
    )

    result = EmbedModelsResult(
        input_path=target_path,
        output_path=output_path,
        scope="footprint",
        dry_run=options.dry_run,
        wrote_file=False,
    )

    non_model_entries: list[EmbeddedFile] = []
    original_models_lower: dict[str, EmbeddedFile] = {}
    preserved_models: dict[str, EmbeddedFile] = {}
    retained_skipped_models: dict[str, EmbeddedFile] = {}
    sha_to_name: dict[str, str] = {}
    lower_to_name: dict[str, str] = {}
    name_to_sha: dict[str, str] = {}
    name_to_raw_bytes: dict[str, bytes] = {}

    for entry in list(fp.embedded_files):
        entry_name = str(getattr(entry, "name", "") or "")
        if str(getattr(entry, "file_type", "") or "").lower() != "model":
            non_model_entries.append(entry)
            if entry_name:
                lower_to_name[entry_name.lower()] = entry_name
            continue
        if not entry_name:
            if options.re_embed or options.prune_unused:
                result.pruned_entries += 1
            continue
        original_models_lower[entry_name.lower()] = entry
        try:
            raw = decoder.decode(entry)
        except ValueError:
            raw = None
        if raw:
            sha = hashlib.sha256(raw).hexdigest()
            if not options.re_embed:
                preserved_models[entry_name] = entry
                sha_to_name.setdefault(sha, entry_name)
                lower_to_name[entry_name.lower()] = entry_name
                name_to_sha[entry_name] = sha
                name_to_raw_bytes[entry_name] = raw
        elif not options.re_embed:
            if options.prune_unused:
                result.pruned_entries += 1
            else:
                preserved_models[entry_name] = entry
                lower_to_name[entry_name.lower()] = entry_name

    if options.re_embed:
        for model in getattr(fp, "models", None) or ():
            raw_path = str(getattr(model, "path", "") or "").strip()
            if raw_path.startswith("kicad-embed://"):
                ename = raw_path.removeprefix("kicad-embed://")
                if Path(ename).suffix.lower() not in {".step", ".stp"}:
                    orig = original_models_lower.get(ename.lower())
                    if orig is not None:
                        lower_to_name[orig.name.lower()] = orig.name

    new_entries: dict[str, EmbeddedFile] = {}
    referenced_names: set[str] = set()
    ref = _footprint_ref(fp)

    for model in getattr(fp, "models", None) or ():
        raw_path = str(getattr(model, "path", "") or "").strip()
        if not raw_path:
            continue
        if raw_path.startswith("kicad-embed://"):
            embed_name = raw_path.removeprefix("kicad-embed://")
            if Path(embed_name).suffix.lower() == ".wrl":
                result.issues.append(
                    EmbedModelIssue(
                        reference=ref,
                        model_path=raw_path,
                        kind="wrl_only",
                        reason="Embedded WRL model cannot be converted to STEP",
                    )
                )
                referenced_names.add(embed_name.lower())
                if options.re_embed:
                    orig = original_models_lower.get(embed_name.lower())
                    if orig is not None:
                        retained_skipped_models[orig.name] = orig
                        lower_to_name[orig.name.lower()] = orig.name
                continue
            resolved = resolver.resolve_model(fp, model, reference=ref)
            if resolved is None:
                result.issues.append(
                    EmbedModelIssue(
                        reference=ref,
                        model_path=raw_path,
                        kind="unresolved",
                        reason="Embedded payload missing or unreadable",
                    )
                )
                referenced_names.add(embed_name.lower())
                if options.re_embed:
                    orig = original_models_lower.get(embed_name.lower())
                    if orig is not None:
                        retained_skipped_models[orig.name] = orig
                        lower_to_name[orig.name.lower()] = orig.name
                continue
            if not options.re_embed:
                result.models_already_embedded += 1
                referenced_names.add(embed_name.lower())
                continue
            payload = resolved.data
            sha = hashlib.sha256(payload).hexdigest()
            canon_name = _claim_embed_name(
                embed_name,
                sha,
                sha_to_name=sha_to_name,
                lower_to_name=lower_to_name,
                name_to_sha=name_to_sha,
            )
            if canon_name not in new_entries:
                new_entries[canon_name] = EmbeddedFile.from_kicad_bytes(
                    canon_name, "model", payload
                )
                name_to_raw_bytes[canon_name] = payload
            model.path = f"kicad-embed://{canon_name}"
            referenced_names.add(canon_name.lower())
            result.models_re_encoded += 1
            continue

        resolved = resolver.resolve_model(fp, model, reference=ref)
        if resolved is None:
            is_wrl_only = any(
                r == ref and p == raw_path for r, p in resolver.summary.wrl_only
            )
            if is_wrl_only:
                result.issues.append(
                    EmbedModelIssue(
                        reference=ref,
                        model_path=raw_path,
                        kind="wrl_only",
                        reason="WRL-only model (no .step/.stp sibling; not converted)",
                    )
                )
            else:
                reason = next(
                    (rsn for r, p, rsn in resolver.summary.unresolved if r == ref and p == raw_path),
                    "External STEP model not found via KiCad preferences/env",
                )
                result.issues.append(
                    EmbedModelIssue(
                        reference=ref,
                        model_path=raw_path,
                        kind="unresolved",
                        reason=reason,
                    )
                )
            continue

        payload = resolved.data
        sha = hashlib.sha256(payload).hexdigest()
        canon_name = _claim_embed_name(
            resolved.name,
            sha,
            sha_to_name=sha_to_name,
            lower_to_name=lower_to_name,
            name_to_sha=name_to_sha,
        )
        if canon_name not in preserved_models and canon_name not in new_entries:
            new_entries[canon_name] = EmbeddedFile.from_kicad_bytes(
                canon_name, "model", payload
            )
            name_to_raw_bytes[canon_name] = payload
        model.path = f"kicad-embed://{canon_name}"
        referenced_names.add(canon_name.lower())
        if resolved.source == "wrl_sibling":
            result.models_wrl_upgraded += 1
        else:
            result.models_embedded += 1

    final_models: list[EmbeddedFile] = []
    if options.re_embed:
        final_models.extend(retained_skipped_models.values())
        final_models.extend(new_entries.values())
        old_names = set(original_models_lower.keys())
        result.pruned_entries += len(old_names - {str(e.name or "").lower() for e in final_models})
    else:
        for name, entry in preserved_models.items():
            if options.prune_unused and name.lower() not in referenced_names:
                result.pruned_entries += 1
                continue
            final_models.append(entry)
        final_models.extend(new_entries.values())

    fp.embedded_files = [*non_model_entries, *final_models]
    if not fp.embedded_files and hasattr(fp, "_has_embedded_files"):
        fp._has_embedded_files = False
    result.unique_payloads = len(final_models)
    result.total_encoded_bytes = sum(len(str(e.data or "")) for e in final_models)
    result.total_raw_bytes = sum(
        len(name_to_raw_bytes.get(str(e.name or ""), b"")) for e in final_models
    )

    should_write = (not options.dry_run) and (
        result.changed or output_path.resolve() != target_path.resolve()
    )
    if should_write:
        serialized = fp.to_string()
        backup_target = (
            target_path
            if options.backup and output_path.resolve() == target_path.resolve()
            else None
        )
        result.backup_path = _atomic_write_text(
            output_path, serialized, backup_target=backup_target
        )
        result.wrote_file = True

    result.elapsed_s = time.perf_counter() - started
    return result


def embed_models_in_file(
    file_path: Path | str | None = None,
    *,
    options: EmbedModelsOptions | None = None,
) -> EmbedModelsResult:
    """Embed or re-embed resolved STEP models into a ``.kicad_pcb`` or ``.kicad_mod``."""
    opts = options or EmbedModelsOptions()
    target_path, scope = _resolve_target_input(
        str(file_path) if file_path is not None else None,
        opts.pcbdoc,
    )
    output_path = opts.output_path.resolve() if opts.output_path is not None else target_path
    if scope == "board":
        return _embed_into_pcb(target_path, output_path, opts)
    return _embed_into_footprint(target_path, output_path, opts)


def _render_result_ui(
    result: EmbedModelsResult,
    ui: CruncherUI,
    *,
    auto_detected: str | None = None,
) -> None:
    mode_label = (
        "dry-run (no files written)"
        if result.dry_run
        else ("re-embed (KiCad 10.0.8 native)" if result.models_re_encoded else "embed")
    )
    rows: list[tuple[str, str]] = [
        ("Target", str(result.input_path)),
        ("Output", str(result.output_path)),
        ("Scope", f"{result.scope} (deduplicated)" if result.scope == "board" else "footprint"),
        ("Mode", mode_label),
    ]
    ui.header("PCB Embed Models", result.input_path.name, rows=rows, auto_detected=auto_detected)

    wrl_only_count = sum(1 for i in result.issues if i.kind == "wrl_only")
    unresolved_count = sum(1 for i in result.issues if i.kind == "unresolved")

    summary_rows: list[list[str]] = [
        ["Newly embedded (STEP/STP)", str(result.models_embedded)],
        ["Upgraded (.wrl -> .step sibling)", str(result.models_wrl_upgraded)],
        ["Already embedded", str(result.models_already_embedded)],
    ]
    if result.models_re_encoded:
        summary_rows.append(["Re-encoded (KiCad 10.0.8 native)", str(result.models_re_encoded)])
    if result.pruned_entries:
        summary_rows.append(["Pruned unused model entries", str(result.pruned_entries)])
    summary_rows.append(
        [
            "Unique embedded STEP payloads",
            f"{result.unique_payloads} ({format_size(result.total_encoded_bytes)} encoded)",
        ]
    )
    if result.updated_library_footprints:
        summary_rows.append(
            ["Project-local .kicad_mod updated", str(len(result.updated_library_footprints))]
        )
    if wrl_only_count:
        summary_rows.append(["WRL-only skipped (no conversion)", str(wrl_only_count)])
    if unresolved_count:
        summary_rows.append(["Unresolved skipped", str(unresolved_count)])

    ui.section("Summary")
    ui.table(["METRIC", "COUNT"], summary_rows, right_align={1})

    if result.issues:
        ui.section("Skipped Models", f"{len(result.issues)} model(s)")
        issue_rows: list[list[str]] = []
        shown = result.issues[:25]
        for issue in shown:
            tag = "WRL-only" if issue.kind == "wrl_only" else "Unresolved"
            issue_rows.append([issue.reference, tag, issue.model_path, issue.reason])
        ui.table(["REF", "STATUS", "MODEL PATH", "DETAIL"], issue_rows)
        if len(result.issues) > len(shown):
            ui.step_warn(
                "Additional skipped models",
                f"+{len(result.issues) - len(shown)} more (use --json for full list)",
            )

    if result.backup_path is not None:
        ui.step_info("Backup saved", str(result.backup_path))

    status_verb = (
        "dry-run complete"
        if result.dry_run
        else ("complete" if result.wrote_file else "up to date")
    )
    kv_rows: list[tuple[str, str]] = [
        ("Output", str(result.output_path)),
        (
            "Embedded",
            f"{result.models_embedded + result.models_wrl_upgraded} new, "
            f"{result.unique_payloads} unique payload(s)",
        ),
    ]
    if result.issues:
        kv_rows.append(("Warnings", f"{len(result.issues)} model(s) skipped"))
    ui.summary_banner(
        "PCB Embed Models",
        status_verb,
        elapsed_s=result.elapsed_s,
        ok=True,
        kv_rows=kv_rows,
    )


def cmd_pcb_embed_models(args: argparse.Namespace) -> int:
    """CLI handler for ``kcr pcb embed-models``."""
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    raw_file = getattr(args, "file", None)
    use_live = bool(getattr(args, "live", False))
    use_reload = bool(getattr(args, "reload", False))
    if not use_live and any(
        getattr(args, opt, None) for opt in ("ipc_socket", "ipc_timeout", "reload", "reload_kicad_cli")
    ):
        ui.step_err("pcb embed-models:", "--ipc-socket, --ipc-timeout, and reload options require --live")
        return 1

    search_dirs = tuple(Path(p) for p in (getattr(args, "model_search_dir", None) or ()))
    refs = _parse_refs_filter(getattr(args, "refs", None))
    if use_live:
        from tempfile import TemporaryDirectory
        from kicad_cruncher.kicad_cruncher_live_ipc import (
            LiveIpcError,
            SafeReloadTransaction,
            connect_live_kicad,
            open_live_board,
        )

        dry_run = bool(getattr(args, "dry_run", False))
        if not dry_run and not use_reload and not getattr(args, "output", None):
            ui.step_err(
                "pcb embed-models:",
                "Embedding into an open PCB requires `--live --reload`, `--live --dry-run`, or `--live -o OUTPUT`",
            )
            return 1
        try:
            expected = Path(raw_file).resolve() if raw_file else None
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-pcb-embed-models",
            ) as session:
                snapshot = open_live_board(
                    session, expected_target=expected, socket_path=getattr(args, "ipc_socket", None)
                )
                with TemporaryDirectory(prefix="kcr-embed-live-") as tmp_dir:
                    scratch_in = Path(tmp_dir) / snapshot.board_path.name
                    scratch_out = Path(tmp_dir) / f"out__{snapshot.board_path.name}"
                    scratch_in.write_text(snapshot.source_text, encoding="utf-8", newline="\n")
                    live_opts = EmbedModelsOptions(
                        output_path=Path(args.output) if getattr(args, "output", None) else scratch_out,
                        dry_run=dry_run,
                        re_embed=bool(getattr(args, "re_embed", False)),
                        prune_unused=bool(getattr(args, "prune_unused", False)),
                        backup=False,
                        search_dirs=(*search_dirs, snapshot.board_path.parent),
                        include_installed_kicad=not bool(getattr(args, "no_installed_kicad", False)),
                        refs=refs,
                        update_project_library=False,
                    )
                    result = embed_models_in_file(scratch_in, options=live_opts)
                    backup_path: str | None = None
                    if not dry_run and use_reload and scratch_out.is_file():
                        tx = SafeReloadTransaction(
                            snapshot,
                            tag="embed-models",
                            kicad_cli=getattr(args, "reload_kicad_cli", None),
                            timeout_ms=getattr(args, "ipc_timeout", None),
                        )
                        reload_res = tx.execute(scratch_out.read_text(encoding="utf-8"))
                        backup_path = str(reload_res.backup_path)
        except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
            if as_json:
                print(json.dumps({"error": str(exc)}, indent=2))
            else:
                ui.step_err("pcb embed-models:", str(exc))
            return 1
        if as_json:
            payload = result.to_dict()
            payload["live"] = True
            if backup_path:
                payload["backup"] = backup_path
            print(json.dumps(payload, indent=2))
            return 0
        _render_result_ui(result, ui)
        if backup_path:
            ui.step_info("Reloaded open PCB. Backup", backup_path)
        return 0

    options = EmbedModelsOptions(
        output_path=Path(args.output) if getattr(args, "output", None) else None,
        pcbdoc=getattr(args, "pcbdoc", None),
        dry_run=bool(getattr(args, "dry_run", False)),
        re_embed=bool(getattr(args, "re_embed", False)),
        prune_unused=bool(getattr(args, "prune_unused", False)),
        backup=bool(getattr(args, "backup", False)),
        search_dirs=search_dirs,
        include_installed_kicad=not bool(getattr(args, "no_installed_kicad", False)),
        refs=refs,
        update_project_library=bool(getattr(args, "update_project_library", False)),
    )
    try:
        result = embed_models_in_file(raw_file, options=options)
    except Exception as exc:
        if as_json:
            print(json.dumps({"error": str(exc)}, indent=2))
        else:
            ui.step_err("pcb embed-models:", str(exc))
        return 1

    if as_json:
        print(json.dumps(result.to_dict(), indent=2))
        return 0

    auto_detected = result.input_path.name if not raw_file else None
    _render_result_ui(result, ui, auto_detected=auto_detected)
    return 0


def register_embed_models_subparser(
    pcb_subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
    handler: Any,
) -> argparse.ArgumentParser:
    """Register ``kcr pcb embed-models`` under ``kcr pcb``."""
    parser = pcb_subparsers.add_parser(
        "embed-models",
        help="Embed resolved external STEP 3D models into a PCB or footprint",
        description=(
            "Resolve external STEP/STP models (and .wrl -> .step/.stp siblings) using "
            "KiCad preferences and environment variables, then embed them natively "
            "(KiCad 10.0.8 zstd level 15 + MMH3-128) at deduplicated board scope "
            "(.kicad_pcb) or footprint scope (.kicad_mod)."
        ),
    )
    parser.add_argument(
        "file",
        nargs="?",
        help=".kicad_pcb, .kicad_pro, or .kicad_mod input (auto-detected in CWD if omitted)",
    )
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        help="write modified file to this path instead of editing in place",
    )
    parser.add_argument(
        "--doc",
        "--pcbdoc",
        dest="pcbdoc",
        help="with .kicad_pro input, select a specific .kicad_pcb by filename or stem",
    )
    mode_group = parser.add_mutually_exclusive_group()
    mode_group.add_argument(
        "--dry-run",
        action="store_true",
        help="resolve models and report what would be embedded without writing any file",
    )
    mode_group.add_argument(
        "--apply",
        action="store_true",
        help="explicitly apply embedded model updates (default when --dry-run is not set)",
    )
    parser.add_argument(
        "--refs",
        nargs="+",
        action="extend",
        default=[],
        help="limit embedding to specific footprint reference designators (e.g. --refs U4 U5)",
    )
    parser.add_argument(
        "--update-project-library",
        action="store_true",
        help="also embed updated STEP payloads into matching project-local .kicad_mod footprints",
    )
    parser.add_argument(
        "--re-embed",
        action="store_true",
        help=(
            "re-encode existing embedded STEP models in KiCad 10.0.8 native format, "
            "consolidate footprint copies to board scope, and prune unused model entries"
        ),
    )
    parser.add_argument(
        "--prune-unused",
        action="store_true",
        help="remove unreferenced type=model embedded_files entries while keeping fonts/other files",
    )
    parser.add_argument(
        "--backup",
        action="store_true",
        help="save a .bak backup alongside the input file before in-place replacement",
    )
    parser.add_argument(
        "--model-search-dir",
        action="append",
        default=[],
        help="additional 3D model search directory (repeatable)",
    )
    parser.add_argument(
        "--no-installed-kicad",
        action="store_true",
        help="do not probe installed KiCad installations or kicad_common.json preferences",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="emit machine-readable JSON summary to stdout",
    )
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(
        parser,
        include_reload=True,
        live_help="Embed resolved 3D STEP models against the open KiCad PCB snapshot",
        reload_help="Verify embedded board copy in headless KiCad and reload the open PCB",
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=handler)
    return parser


__all__ = [
    "EmbedModelIssue",
    "EmbedModelsOptions",
    "EmbedModelsResult",
    "cmd_pcb_embed_models",
    "embed_models_in_file",
    "register_embed_models_subparser",
]
