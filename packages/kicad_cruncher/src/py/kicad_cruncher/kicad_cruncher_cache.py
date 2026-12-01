"""One kcr cache: products in folders, named, stored, found and cleaned here.

The layout is ``<cache dir>/<product>/<product version>/<key>.json``. The cache
dir defaults to ``.kcr/cache`` in the project folder (the ``.kicad_pro``'s
folder, else the board's); ``--cache-dir`` replaces it and ``--no-cache``
turns persistence off. A key is the SHA-256 of the canonical inputs, which
include the Geometer release, C ABI, contract catalog and engine binaries. An
entry is one JSON object written to a temporary file and renamed into place. A
bad entry warns, is deleted and is computed again.

The Rust CLI's ``cache`` module keeps the same layout, entry format and key
rule, so the two languages share an entry wherever their inputs and payload
agree.
"""

from __future__ import annotations

import contextlib
import hashlib
import json
import logging
import os
import re
import stat
import tempfile
import threading
import time
from collections.abc import Callable, Mapping
from decimal import Decimal
from pathlib import Path
from typing import TypeVar

log = logging.getLogger(__name__)

ENTRY_SCHEMA = "kicad_cruncher.cache_entry.a0"
CACHE_DIR_PARTS = (".kcr", "cache")
# Each product's version names its payload format. A new format takes a new
# version; clean() removes the other versions of a product.
PRODUCTS: dict[str, str] = {
    # Geometer model illustration geometry B0: metadata and geometry (Toon).
    "geometer-illustration": "b0",
    # Geometer HLR projection result A0 from the IPC client (pcb-svg, both languages).
    "geometer-hlr": "a0",
    # Persistent FabView virtual assembly outline HLR geometry A0 (vdoc & fab).
    "virtual-assembly-hlr": "a0",
}
# Products no longer written; clean() removes their folders whole, as Rust does.
# geometer-hlr-cli held Python pcb-svg's command-line projections (to 2026-11-24).
RETIRED_PRODUCTS: tuple[str, ...] = ("geometer-hlr-cli",)
MAX_ENTRY_BYTES = 64 * 1024 * 1024
STALE_TEMPORARY_SECONDS = 3600.0
_KEY = re.compile(r"[0-9a-f]{64}")
_ENTRY_NAME = re.compile(r"[0-9a-f]{64}\.json")
_TEMPORARY_NAME = re.compile(r"\.[0-9a-f]{64}\..*\.tmp")
_BINARY_SUFFIXES = (".dll", ".dylib", ".so")
T = TypeVar("T")


def default_cache_dir(input_path: Path) -> Path:
    """Return ``.kcr/cache`` beside the project, or beside the board without one."""
    return input_path.resolve().parent.joinpath(*CACHE_DIR_PARTS)


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def canonical_json(value: object) -> bytes:
    """Return the key bytes both languages produce for one JSON value.

    Object members are sorted and null members dropped; every number is written
    as its shortest round-trip digits in ``d.ddde<exp>`` form, so ``1``,
    ``1.0`` and ``1e0`` agree and ``-0`` is ``0``.
    """
    return _canonical(value).encode("utf-8")


def _canonical(value: object) -> str:
    if value is None:
        return "null"
    if value is True:
        return "true"
    if value is False:
        return "false"
    if isinstance(value, int | float):
        return _canonical_number(float(value))
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, Mapping):
        members = sorted((str(k), v) for k, v in value.items() if v is not None)
        return (
            "{"
            + ",".join(json.dumps(k, ensure_ascii=False) + ":" + _canonical(v) for k, v in members)
            + "}"
        )
    if isinstance(value, list | tuple):
        return "[" + ",".join(_canonical(item) for item in value) + "]"
    raise TypeError(f"cannot form a cache key from {type(value).__name__}")


def _canonical_number(value: float) -> str:
    sign, digits, exponent = Decimal(repr(value)).as_tuple()
    if not isinstance(exponent, int):
        raise ValueError("cache keys need finite numbers")
    numerals = list(digits)
    while len(numerals) > 1 and numerals[-1] == 0:
        numerals.pop()
        exponent += 1
    if numerals == [0]:
        return "0e0"
    mantissa = str(numerals[0])
    if len(numerals) > 1:
        mantissa += "." + "".join(str(d) for d in numerals[1:])
    return ("-" if sign else "") + f"{mantissa}e{exponent + len(numerals) - 1}"


def cache_key(product: str, inputs: Mapping[str, object]) -> str:
    """Return the SHA-256 key of one product's canonical inputs."""
    return sha256_hex(
        canonical_json(
            {
                "schema": ENTRY_SCHEMA,
                "product": product,
                "version": _version(product),
                "inputs": inputs,
            }
        )
    )


def geometer_identity(executable: Path, *, release: str, abi: int, catalog: str) -> dict:
    """Name the Geometer whose results a key covers, without starting it.

    The engine is the SHA-256 of the executable and the dynamic libraries
    beside it, so a local rebuild or replaced runtime library misses.
    """
    resolved = executable.resolve()
    binaries = {resolved.name: sha256_hex(resolved.read_bytes())}
    for path in resolved.parent.iterdir():
        name = path.name.lower()
        if (
            path != resolved
            and path.is_file()
            and (name.endswith(_BINARY_SUFFIXES) or ".so." in name)
        ):
            binaries[path.name] = sha256_hex(path.read_bytes())
    return {
        "release": release,
        "c_abi_generation": abi,
        "catalog_sha256": catalog,
        "engine_sha256": sha256_hex(canonical_json(binaries)),
    }


def command_cache(
    cache_dir: Path | None, no_cache: bool, input_path: Path
) -> tuple[KcrCache | None, str]:
    """Resolve a command's cache and its mode: disabled, explicit or default."""
    if no_cache:
        return None, "disabled"
    if cache_dir is not None:
        return KcrCache(cache_dir.resolve()), "explicit"
    return KcrCache(default_cache_dir(input_path)), "default"


def add_cache_arguments(parser: object) -> None:
    """Add the exclusive ``--cache-dir``/``--no-cache`` pair to an argparse parser."""
    caches = parser.add_mutually_exclusive_group()  # type: ignore[attr-defined]
    caches.add_argument(
        "--cache-dir",
        type=Path,
        help="persistent cache directory (default: .kcr/cache beside the project or board)",
    )
    caches.add_argument(
        "--no-cache",
        action="store_true",
        help="disable the persistent cache; reuse within this run remains",
    )


def _version(product: str) -> str:
    try:
        return PRODUCTS[product]
    except KeyError:
        raise ValueError(f"unknown kcr cache product {product!r}") from None


class KcrCache:
    """Stores and finds entries; cache failures are warnings and misses."""

    def __init__(self, directory: Path) -> None:
        self.directory = directory
        self.hits = 0
        self.misses = 0
        self.writes = 0
        self.invalid = 0
        self._lock = threading.Lock()
        self._warned: set[str] = set()
        self._geometer: dict | None = None

    def geometer(
        self, executable: Callable[[], Path], *, release: str, abi: int, catalog: str
    ) -> dict | None:
        """The Geometer identity for keys, found once; None turns persistence off."""
        if self._geometer is None:
            try:
                self._geometer = geometer_identity(
                    executable(), release=release, abi=abi, catalog=catalog
                )
            except OSError as error:
                self._warn(f"cannot identify Geometer ({error}); persistence is off for this run")
                self._geometer = {}
        return self._geometer or None

    def path(self, product: str, key: str) -> Path:
        if not _KEY.fullmatch(key):
            raise ValueError("invalid kcr cache key")
        return self.directory / product / _version(product) / f"{key}.json"

    def load(self, product: str, key: str, decode: Callable[[object], T]) -> T | None:
        """Return the decoded payload of one entry, or None on a miss."""
        path = self.path(product, key)
        try:
            if path.stat().st_size > MAX_ENTRY_BYTES:
                raise ValueError("entry exceeds the size limit")
            entry = json.loads(path.read_bytes())
            if not isinstance(entry, dict) or any(
                entry.get(name) != expected
                for name, expected in (
                    ("schema", ENTRY_SCHEMA),
                    ("product", product),
                    ("version", _version(product)),
                    ("key", key),
                )
            ):
                raise ValueError("entry identity does not match its path")
            value = decode(entry["payload"])
        except FileNotFoundError:
            self._count("misses")
            return None
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
            self._discard(path, error)
            return None
        self._count("hits")
        return value

    def store(self, product: str, key: str, payload: object) -> None:
        """Write one entry atomically; a failed write warns and is skipped."""
        path = self.path(product, key)
        temporary: Path | None = None
        try:
            data = json.dumps(
                {
                    "schema": ENTRY_SCHEMA,
                    "product": product,
                    "version": _version(product),
                    "key": key,
                    "payload": payload,
                },
                separators=(",", ":"),
                allow_nan=False,
            ).encode("utf-8")
            if len(data) > MAX_ENTRY_BYTES:
                return
            path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(
                dir=path.parent, prefix=f".{key}.", suffix=".tmp", delete=False
            ) as stream:
                temporary = Path(stream.name)
                stream.write(data)
            os.replace(temporary, path)
            temporary = None
            self._count("writes")
        except (OSError, ValueError, TypeError) as error:
            self._warn(f"cannot save a {product} entry in {self.directory} ({error})")
        finally:
            if temporary is not None:
                temporary.unlink(missing_ok=True)

    def finish(self) -> None:
        """End a command's use; a run that stored entries cleans afterwards."""
        if self.writes:
            removed = self.clean()
            if removed:
                log.debug("kcr cache: removed %d stale file(s) from %s", removed, self.directory)

    def clean(self) -> int:
        """Remove stale product versions, retired products and abandoned temporary files.

        Only entry and temporary files this module names are deleted; links,
        unknown products and other files are left alone. Returns the count.
        """
        removed = 0
        products = [*PRODUCTS.items(), *((product, None) for product in RETIRED_PRODUCTS)]
        for product, version in products:
            for folder in _real_directories(self.directory / product):
                current = version is not None and folder.name == version
                for path in _real_files(folder):
                    if current and not (_TEMPORARY_NAME.fullmatch(path.name) and _abandoned(path)):
                        continue
                    if _ENTRY_NAME.fullmatch(path.name) or _TEMPORARY_NAME.fullmatch(path.name):
                        removed += _unlink(path)
                if not current:
                    with contextlib.suppress(OSError):  # Other files stay, and so does it.
                        folder.rmdir()
            if version is None:
                with contextlib.suppress(OSError):  # A retired product's emptied folder.
                    (self.directory / product).rmdir()
        return removed

    def _discard(self, path: Path, error: Exception) -> None:
        self._count("invalid")
        self._count("misses")
        self._warn(f"discarding bad cache entry {path} ({error})")
        with contextlib.suppress(OSError):  # A locked entry is discarded on its next read.
            path.unlink(missing_ok=True)

    def _count(self, name: str) -> None:
        with self._lock:
            setattr(self, name, getattr(self, name) + 1)

    def _warn(self, message: str) -> None:
        with self._lock:
            if message in self._warned:
                return
            self._warned.add(message)
        log.warning("kcr cache: %s; rendering continues", message)


def _real_directories(parent: Path) -> list[Path]:
    try:
        children = list(parent.iterdir())
    except OSError:
        return []
    return [p for p in children if not _is_link(p) and p.is_dir()]


def _real_files(folder: Path) -> list[Path]:
    try:
        children = list(folder.iterdir())
    except OSError:
        return []
    return [p for p in children if not _is_link(p) and p.is_file()]


def _is_link(path: Path) -> bool:
    """Symbolic links, junctions and other reparse points are never followed."""
    try:
        info = os.lstat(path)
    except OSError:
        return True
    reparse = getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    return stat.S_ISLNK(info.st_mode) or bool(reparse)


def _abandoned(path: Path) -> bool:
    try:
        return time.time() - path.stat().st_mtime > STALE_TEMPORARY_SECONDS
    except OSError:
        return False


def _unlink(path: Path) -> int:
    try:
        path.unlink()
    except OSError:
        return 0
    return 1


class PersistentAssemblyHlrCache:
    """Persistent ``AssemblyHlrCache`` backed by ``KcrCache`` (``.kcr/cache/virtual-assembly-hlr``)."""

    def __init__(self, cache: KcrCache) -> None:
        self._cache = cache
        self._mem: dict[tuple[str, str, tuple[float, ...]], object] = {}
        self._geo_id: Mapping[str, object] | None = None

    def _geometer_id(self) -> Mapping[str, object]:
        if self._geo_id is None:
            try:
                import geometer as g
                from geometer._generated.contracts.models import NORMALIZED_CATALOG_SHA256

                from .kicad_cruncher_pcb_illustration import ABI, RELEASE

                resolved = self._cache.geometer(
                    g.resolve_geometer_executable,
                    release=RELEASE,
                    abi=ABI,
                    catalog=NORMALIZED_CATALOG_SHA256,
                )
                self._geo_id = resolved if resolved else {"engine": "geometer-unavailable"}
            except Exception:
                self._geo_id = {"engine": "geometer-unavailable"}
        return self._geo_id

    def _entry_key(
        self,
        model_hash: str,
        side: str,
        pose_signature: tuple[float, ...],
    ) -> str:
        return cache_key(
            "virtual-assembly-hlr",
            {
                "geometer": self._geometer_id(),
                "model_hash": model_hash,
                "side": side,
                "pose": [round(float(v), 6) for v in pose_signature],
            },
        )

    def load(
        self,
        model_hash: str,
        side: str,
        pose_signature: tuple[float, ...],
    ):
        from kicad_monkey.fab.virtual._types import HlrProjectedArc, HlrProjectedGeometry

        mkey = (model_hash, side, pose_signature)
        if mkey in self._mem:
            return self._mem[mkey]

        def _decode(raw: object) -> HlrProjectedGeometry:
            if not isinstance(raw, Mapping):
                raise ValueError("virtual-assembly-hlr payload must be a mapping")

            def _dec_segs(items: object):
                return tuple(
                    ((float(s[0][0]), float(s[0][1])), (float(s[1][0]), float(s[1][1])))
                    for s in (items or ())  # type: ignore[union-attr]
                )

            def _dec_arcs(items: object):
                return tuple(
                    HlrProjectedArc(
                        start=(float(a["start"][0]), float(a["start"][1])),
                        end=(float(a["end"][0]), float(a["end"][1])),
                        center=(float(a["center"][0]), float(a["center"][1])),
                        radius=float(a["radius"]),
                        extent_rad=float(a["extent_rad"]),
                        ccw=bool(a["ccw"]),
                        full_circle=bool(a["full_circle"]),
                    )
                    for a in (items or ())  # type: ignore[union-attr]
                )

            return HlrProjectedGeometry(
                outline_segments=_dec_segs(raw.get("outline_segments")),
                outline_arcs=_dec_arcs(raw.get("outline_arcs")),
                detail_segments=_dec_segs(raw.get("detail_segments")),
                detail_arcs=_dec_arcs(raw.get("detail_arcs")),
            )

        geom = self._cache.load(
            "virtual-assembly-hlr",
            self._entry_key(model_hash, side, pose_signature),
            _decode,
        )
        if geom is None:
            return None
        self._mem[mkey] = geom
        return geom

    def store(
        self,
        model_hash: str,
        side: str,
        pose_signature: tuple[float, ...],
        geometry,
    ) -> None:
        mkey = (model_hash, side, pose_signature)
        self._mem[mkey] = geometry

        def _enc_segs(segs):
            return [[[p0[0], p0[1]], [p1[0], p1[1]]] for p0, p1 in segs]

        def _enc_arcs(arcs):
            return [
                {
                    "start": [a.start[0], a.start[1]],
                    "end": [a.end[0], a.end[1]],
                    "center": [a.center[0], a.center[1]],
                    "radius": a.radius,
                    "extent_rad": a.extent_rad,
                    "ccw": a.ccw,
                    "full_circle": a.full_circle,
                }
                for a in arcs
            ]

        payload = {
            "outline_segments": _enc_segs(geometry.outline_segments),
            "outline_arcs": _enc_arcs(geometry.outline_arcs),
            "detail_segments": _enc_segs(geometry.detail_segments),
            "detail_arcs": _enc_arcs(geometry.detail_arcs),
        }
        self._cache.store(
            "virtual-assembly-hlr",
            self._entry_key(model_hash, side, pose_signature),
            payload,
        )


__all__ = [
    "CACHE_DIR_PARTS",
    "ENTRY_SCHEMA",
    "PRODUCTS",
    "RETIRED_PRODUCTS",
    "KcrCache",
    "PersistentAssemblyHlrCache",
    "add_cache_arguments",
    "cache_key",
    "canonical_json",
    "command_cache",
    "default_cache_dir",
    "geometer_identity",
]
