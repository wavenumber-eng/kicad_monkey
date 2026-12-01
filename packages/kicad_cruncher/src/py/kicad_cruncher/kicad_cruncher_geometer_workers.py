"""One command's pool of Geometer IPC workers, as acr's ``PcbSvgNativeWorkers``.

pcb-svg's model illustrations (Toon's too) and model HLR projections run here. The
pool is lazy and bounded: a worker thread and its persistent Geometer client
start only for a job that the command's memory and the kcr cache both miss.
Every miss of a batch is submitted before any result is awaited, and results
are taken back in the batch's source order, so the output does not depend on
the worker count.
"""

from __future__ import annotations

import json
import os
import threading
import time
from collections.abc import Callable, Mapping
from concurrent.futures import Future, ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import geometer as g
from geometer._generated.contracts.codecs import (
    decode_hlr_projection_result_a0_json,
    encode_hlr_projection_options_a0_json,
    encode_hlr_projection_result_a0_json,
    encode_mesh_illustration_geometry_b0_json,
    encode_model_illustration_geometry_result_b0_json,
)
from geometer._generated.contracts.models import NORMALIZED_CATALOG_SHA256

from ._version import __version__
from .kicad_cruncher_cache import KcrCache, cache_key
from .kicad_cruncher_pcb_illustration import (
    ABI,
    ILLUSTRATION_PRODUCT,
    RELEASE,
    Illustration,
    ModelJob,
    decode_illustration,
    digest,
)

# Python and Rust pcb-svg share these entries: the key's request is Rust's
# ``hlr_options`` and the payload is the A0 result both decode.
HLR_PRODUCT = "geometer-hlr"
HLR_OPERATION = "ipc.model-hlr-projection"
HLR_MEDIA_TYPE = "model/step"

# Operation failures that omit one model; any other failure ends the command.
RECOVERABLE_ILLUSTRATION_CODES = frozenset(
    {
        "geometer.operation.model_illustration_failed",
        "geometer.operation.model_load_failed",
        "geometer.operation.linework_failed",
        "geometer.operation.illustration_failed",
        "geometer.operation.tessellation_failed",
        "geometer.operation.resource_limit_exceeded",
        "geometer.contract.external_model_reference",
        "geometer.contract.resource_limit_exceeded",
    }
)

Progress = Callable[[str | None, int, int, bool], None]


@dataclass(frozen=True)
class HlrJob:
    """One model HLR projection: STEP bytes, their SHA-256 and the A0 options."""

    sha256: str
    step: bytes
    options: Any
    # For progress lines only.
    label: str = field(default="", compare=False)
    side: str = field(default="", compare=False)

    @property
    def key(self) -> str:
        return digest(self.sha256.encode() + encode_hlr_projection_options_a0_json(self.options))


def hlr_cache_key(identity: Mapping[str, object], model_sha256: str, options: Any) -> str:
    """The kcr cache key of one projection, as Rust's ``persistent_key``.

    The inputs are the Geometer identity, the operation, the model SHA-256 and
    the A0 request (media type and options).
    """
    return cache_key(
        HLR_PRODUCT,
        {
            "geometer": dict(identity),
            "operation": HLR_OPERATION,
            "model_sha256": model_sha256,
            "request": {
                "media_type": HLR_MEDIA_TYPE,
                "options": json.loads(encode_hlr_projection_options_a0_json(options)),
            },
        },
    )


class GeometerWorkers:
    """One command's Geometer workers; successful cache hits never start one."""

    def __init__(self, workers: int, cache: KcrCache | None) -> None:
        self.workers = workers
        self.cache = cache
        self.startup_ms = 0.0
        self.requests = 0
        self.hits = 0
        self.disk_hits = 0
        self.memory: dict[str, Any] = {}
        self.hlr_requests = 0
        self._local = threading.local()
        self._clients: list[Any] = []
        self._lock = threading.Lock()
        self._pool: ThreadPoolExecutor | None = None
        self._executable: Path | None = None

    def __enter__(self) -> GeometerWorkers:
        return self

    def __exit__(self, *_args: object) -> None:
        if self._pool is not None:
            self._pool.shutdown(wait=True)
        for client in self._clients:
            client.close()

    @property
    def executable(self) -> Path:
        """The Geometer executable, found on first use rather than when the pool is made."""
        if self._executable is None:
            self._executable = Path(os.environ.get("GEOMETER_EXECUTABLE") or g.executable_path())
        return self._executable

    @property
    def started(self) -> int:
        """The number of Geometer clients this command started."""
        return len(self._clients)

    def _submit(self, function: Callable[..., Any], *args: object) -> Future[Any]:
        if self._pool is None:
            self._pool = ThreadPoolExecutor(max_workers=self.workers)
        return self._pool.submit(function, *args)

    def _client(self) -> Any:
        if not hasattr(self._local, "client"):
            started = time.perf_counter()
            client = g.GeometerClient(
                self.executable, client_name="kicad-cruncher-python", client_version=__version__
            )
            if client.welcome.release_version != RELEASE or client.welcome.c_abi_generation != ABI:
                client.close()
                raise RuntimeError(f"kcr requires qualified Geometer {RELEASE} / ABI{ABI}")
            self._local.client = client
            with self._lock:
                self._clients.append(client)
                self.startup_ms += (time.perf_counter() - started) * 1000
        return self._local.client

    def _identity(self) -> dict | None:
        if self.cache is None:
            return None
        return self.cache.geometer(
            lambda: self.executable, release=RELEASE, abi=ABI, catalog=NORMALIZED_CATALOG_SHA256
        )

    @staticmethod
    def _wait(pending: dict[str, Future[Any]], progress: Progress | None) -> None:
        if progress is None or not pending:
            return
        progress(None, 0, len(pending), False)
        keys = {future: key for key, future in pending.items()}
        for done, future in enumerate(as_completed(keys), 1):
            progress(keys[future], done, len(keys), future.exception() is not None)

    # Model illustration geometry B0 (Toon).

    def _persistent_key(self, job: ModelJob) -> str | None:
        """The kcr cache key: Geometer identity, model SHA-256 and B0 request."""
        identity = self._identity()
        if identity is None:
            return None
        return cache_key(
            ILLUSTRATION_PRODUCT,
            {
                "geometer": identity,
                "model_sha256": job.sha256,
                "request": json.loads(job.request_json),
            },
        )

    @classmethod
    def _decode(cls, payload: object) -> Illustration:
        """A cached entry as kcr's view (a shape check), consistent or discarded."""
        result = decode_illustration(payload)
        if not cls._consistent(result):
            raise ValueError("inconsistent B0 metadata and geometry")
        return result

    @staticmethod
    def _consistent(result: Any) -> bool:
        a, b = result.metadata, result.geometry
        return (
            a.empty == b.empty
            and a.empty == (a.bounds_mm is None)
            and b.empty == (b.bounds is None)
            and a.fragment == b.fragment
            and a.stats == b.stats
            and a.warnings == b.warnings
        )

    def _load(self, job: ModelJob) -> Any | None:
        key = job.key
        if key in self.memory:
            self.hits += 1
            return self.memory[key]
        persistent = self._persistent_key(job)
        if self.cache is None or persistent is None:
            return None
        result = self.cache.load(ILLUSTRATION_PRODUCT, persistent, self._decode)
        if result is None:
            return None
        self.memory[key] = result
        self.hits += 1
        self.disk_hits += 1
        return result

    def _execute(self, job: ModelJob) -> Any:
        result = self._client().model_illustration_geometry(job.request, job.step)
        if not self._consistent(result):
            raise RuntimeError("inconsistent B0 model artwork")
        persistent = self._persistent_key(job)
        if self.cache is not None and persistent is not None:
            # Geometry remains valid when optional persistence is unavailable.
            self.cache.store(
                ILLUSTRATION_PRODUCT,
                persistent,
                {
                    "metadata": json.loads(
                        encode_model_illustration_geometry_result_b0_json(result.metadata)
                    ),
                    "geometry": json.loads(
                        encode_mesh_illustration_geometry_b0_json(result.geometry)
                    ),
                },
            )
        return result

    def complete(self, jobs: list[ModelJob], progress: Progress | None = None) -> dict[str, Any]:
        """Illustrate a phase's jobs once per key, in deterministic result order.

        ``progress(key, done, total, failed)`` hears of the phase's Geometer
        requests: once with ``done`` 0 and no key, then once per finished request.
        A recoverable model failure is returned in place of its result.
        """
        results: dict[str, Any] = {}
        pending: dict[str, Future[Any]] = {}
        for job in jobs:
            key = job.key
            if key in results or key in pending:
                self.hits += 1
                continue
            cached = self._load(job)
            if cached is not None:
                results[key] = cached
            else:
                self.requests += 1
                pending[key] = self._submit(self._execute, job)
        self._wait(pending, progress)
        for key, future in pending.items():
            try:
                value = future.result()
                self.memory[key] = value
                results[key] = value
            except g.GeometerOperationError as exc:
                if not exc.diagnostics or any(
                    d.code not in RECOVERABLE_ILLUSTRATION_CODES for d in exc.diagnostics
                ):
                    raise
                # Retry model failures; engine/protocol failures abort publication.
                results[key] = exc
        return results

    # Model HLR projection A0 (pcb-svg).

    def _execute_hlr(self, job: HlrJob, persistent: str | None) -> Any:
        result = self._client().model_hlr_projection(
            job.step, job.options, media_type=HLR_MEDIA_TYPE
        )
        if self.cache is not None and persistent is not None:
            self.cache.store(
                HLR_PRODUCT, persistent, json.loads(encode_hlr_projection_result_a0_json(result))
            )
        return result

    def project(
        self,
        jobs: list[HlrJob],
        announce: Callable[[HlrJob], None] | None = None,
    ) -> dict[str, Any]:
        """Project each key once: cache hits first, then every miss together.

        ``announce`` hears of each miss before any is submitted. A failed
        projection is returned in place of its result; pcb-svg warns and draws
        that footprint's fallback.
        """
        results: dict[str, Any] = {}
        misses: dict[str, tuple[HlrJob, str | None]] = {}
        identity = self._identity()
        for job in jobs:
            key = job.key
            if key in results or key in misses:
                continue
            persistent = (
                None if identity is None else hlr_cache_key(identity, job.sha256, job.options)
            )
            cached = (
                None
                if self.cache is None or persistent is None
                else self.cache.load(HLR_PRODUCT, persistent, _decode_hlr_result)
            )
            if cached is not None:
                results[key] = cached
                continue
            misses[key] = (job, persistent)
        if announce is not None:
            for job, _persistent in misses.values():
                announce(job)
        pending: dict[str, Future[Any]] = {}
        for key, (job, persistent) in misses.items():
            self.hlr_requests += 1
            pending[key] = self._submit(self._execute_hlr, job, persistent)
        for key, future in pending.items():
            try:
                results[key] = future.result()
            except Exception as exc:  # A failed model keeps its fallback drawing.
                results[key] = exc
        return results


def _decode_hlr_result(payload: object) -> Any:
    return decode_hlr_projection_result_a0_json(json.dumps(payload))


__all__ = [
    "HLR_MEDIA_TYPE",
    "HLR_OPERATION",
    "HLR_PRODUCT",
    "GeometerWorkers",
    "HlrJob",
    "hlr_cache_key",
]
