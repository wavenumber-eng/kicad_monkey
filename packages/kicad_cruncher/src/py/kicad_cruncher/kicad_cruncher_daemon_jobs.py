"""Thread-safe background job runner with Server-Sent Events (SSE) ANSI streaming.

Powers real-time terminal output and stage progress updates in the KiCad Monkey
Control Panel for both in-process Python workflows and subprocess ``kcr`` CLI
commands (with ``FORCE_COLOR=1`` so full ANSI styling streams cleanly).
"""

from __future__ import annotations

import codecs
import json
import os
import subprocess
import sys
import threading
import time
from collections import deque
from collections.abc import Callable, Iterator, Mapping
from dataclasses import dataclass, field
from datetime import UTC, datetime
from typing import Any
from uuid import uuid4

_MAX_RETAINED_JOBS = 30
_MAX_EVENTS_PER_JOB = 4000
_SSE_HEARTBEAT_SECONDS = 15.0

# ANSI helpers tuned for dark phosphor / PowerShell terminals.
ANSI_RESET = "\x1b[0m"
ANSI_BOLD = "\x1b[1m"
ANSI_DIM = "\x1b[2m"
ANSI_CYAN = "\x1b[36m"
ANSI_BRIGHT_CYAN = "\x1b[96m"
ANSI_GREEN = "\x1b[92m"
ANSI_YELLOW = "\x1b[93m"
ANSI_RED = "\x1b[91m"
ANSI_WHITE = "\x1b[97m"


@dataclass(frozen=True)
class JobEvent:
    """One sequenced event emitted by a running daemon job."""

    seq: int
    event: str
    data: dict[str, object]


@dataclass
class DaemonJob:
    """Mutable state and replayable event log for one daemon background job."""

    job_id: str
    title: str
    command: str
    started_at: str
    started_monotonic: float
    status: str = "running"
    stage: str = "Starting..."
    progress: float | None = None
    exit_code: int | None = None
    elapsed_s: float | None = None
    result: dict[str, object] | None = None
    error: str | None = None
    events: deque[JobEvent] = field(default_factory=lambda: deque(maxlen=_MAX_EVENTS_PER_JOB))
    next_seq: int = 0
    condition: threading.Condition = field(default_factory=threading.Condition)

    def to_summary(self) -> dict[str, object]:
        return {
            "job_id": self.job_id,
            "title": self.title,
            "command": self.command,
            "status": self.status,
            "stage": self.stage,
            "progress": self.progress,
            "started_at": self.started_at,
            "exit_code": self.exit_code,
            "elapsed_s": self.elapsed_s,
            "error": self.error,
            "stream_url": f"/api/v1/jobs/{self.job_id}/events",
        }


class JobEmitter:
    """Handle passed to job runners to emit live ANSI terminal chunks and stage updates."""

    def __init__(self, job: DaemonJob) -> None:
        self._job = job

    def _push(self, event: str, data: dict[str, object]) -> None:
        with self._job.condition:
            ev = JobEvent(seq=self._job.next_seq, event=event, data=data)
            self._job.next_seq += 1
            self._job.events.append(ev)
            self._job.condition.notify_all()

    def ansi(self, text: str) -> None:
        """Stream a raw ANSI-encoded chunk to connected terminal clients."""
        if not text:
            return
        self._push("ansi", {"data": text})

    def line(self, text: str = "") -> None:
        """Stream one line (ending with newline) to the terminal."""
        self.ansi(f"{text}\n")

    def stage(self, message: str, *, progress: float | None = None) -> None:
        """Update the current job stage label and optional 0..1 progress fraction."""
        with self._job.condition:
            self._job.stage = message
            self._job.progress = progress
        self._push("stage", {"stage": message, "progress": progress})

    def step_info(self, label: str, detail: str = "") -> None:
        tail = f" {ANSI_DIM}{detail}{ANSI_RESET}" if detail else ""
        self.line(f"  {ANSI_DIM}•{ANSI_RESET} {ANSI_WHITE}{label}{ANSI_RESET}{tail}")

    def step_ok(self, label: str, detail: str = "", *, target: str = "") -> None:
        parts = [f"  {ANSI_GREEN}✓{ANSI_RESET} {ANSI_BOLD}{label}{ANSI_RESET}"]
        if detail:
            parts.append(f" {ANSI_DIM}{detail}{ANSI_RESET}")
        if target:
            parts.append(f"  {ANSI_DIM}->{ANSI_RESET} {ANSI_BRIGHT_CYAN}{target}{ANSI_RESET}")
        self.line("".join(parts))

    def step_warn(self, label: str, detail: str = "") -> None:
        tail = f" {detail}" if detail else ""
        self.line(f"  {ANSI_YELLOW}⚠ {label}{ANSI_RESET}{tail}")

    def step_err(self, label: str, detail: str = "") -> None:
        tail = f" {detail}" if detail else ""
        self.line(f"  {ANSI_RED}{ANSI_BOLD}✗ {label}{ANSI_RESET}{tail}")

    def result(self, payload: dict[str, object]) -> None:
        """Record and emit the structured JSON result payload."""
        with self._job.condition:
            self._job.result = payload
        self._push("result", payload)


class DaemonJobManager:
    """In-memory registry of running and recent daemon jobs with SSE streaming."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._jobs: dict[str, DaemonJob] = {}
        self._order: deque[str] = deque()

    def _register(self, *, title: str, command: str) -> DaemonJob:
        job_id = uuid4().hex[:12]
        job = DaemonJob(
            job_id=job_id,
            title=title,
            command=command,
            started_at=datetime.now(UTC).isoformat(),
            started_monotonic=time.monotonic(),
        )
        with self._lock:
            self._jobs[job_id] = job
            self._order.append(job_id)
            while len(self._order) > _MAX_RETAINED_JOBS:
                stale = self._order.popleft()
                existing = self._jobs.get(stale)
                if existing is not None and existing.status != "running":
                    self._jobs.pop(stale, None)
        return job

    def get(self, job_id: str) -> DaemonJob | None:
        with self._lock:
            return self._jobs.get(job_id)

    def list_jobs(self) -> list[dict[str, object]]:
        with self._lock:
            return [
                self._jobs[jid].to_summary()
                for jid in reversed(self._order)
                if jid in self._jobs
            ]

    def start_python_job(
        self,
        *,
        title: str,
        command: str,
        runner: Callable[[JobEmitter], int],
    ) -> DaemonJob:
        """Start an in-process Python workflow in a worker thread with live ANSI streaming."""
        job = self._register(title=title, command=command)
        emitter = JobEmitter(job)
        emitter._push(
            "start",
            {
                "job_id": job.job_id,
                "title": job.title,
                "command": job.command,
                "started_at": job.started_at,
            },
        )
        emitter.line(
            f"{ANSI_BRIGHT_CYAN}{ANSI_BOLD}${ANSI_RESET} {ANSI_BRIGHT_CYAN}{command}{ANSI_RESET}"
        )

        def _worker() -> None:
            exit_code = 1
            error_msg: str | None = None
            try:
                exit_code = int(runner(emitter))
            except Exception as exc:
                error_msg = str(exc)
                emitter.step_err("Error:", error_msg)
                exit_code = 1
            finally:
                elapsed = round(time.monotonic() - job.started_monotonic, 3)
                final_status = "completed" if exit_code == 0 else "failed"
                with job.condition:
                    job.exit_code = exit_code
                    job.elapsed_s = elapsed
                    job.status = final_status
                    job.error = error_msg
                    job.progress = 1.0 if exit_code == 0 else job.progress
                    job.stage = "Complete" if exit_code == 0 else (error_msg or "Failed")
                emitter._push(
                    "done",
                    {
                        "job_id": job.job_id,
                        "status": final_status,
                        "exit_code": exit_code,
                        "elapsed_s": elapsed,
                        "error": error_msg,
                    },
                )

        thread = threading.Thread(target=_worker, name=f"kcr-job-{job.job_id}", daemon=True)
        thread.start()
        return job

    def start_subprocess_job(
        self,
        *,
        title: str,
        argv: list[str],
        command_display: str | None = None,
        extra_env: Mapping[str, str] | None = None,
        cwd: str | None = None,
    ) -> DaemonJob:
        """Run a subprocess (e.g. ``kcr ...``) and stream merged ANSI stdout/stderr over SSE."""
        display = command_display or " ".join(argv)

        def _runner(emitter: JobEmitter) -> int:
            env = os.environ.copy()
            env["FORCE_COLOR"] = "1"
            env["PYTHONUNBUFFERED"] = "1"
            env["PYTHONIOENCODING"] = "utf-8"
            if extra_env:
                env.update(extra_env)

            creationflags = (
                getattr(subprocess, "CREATE_NO_WINDOW", 0) if os.name == "nt" else 0
            )
            emitter.stage(f"Running {title}...", progress=0.15)
            proc = subprocess.Popen(
                argv,
                cwd=cwd,
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                stdin=subprocess.DEVNULL,
                bufsize=0,
                creationflags=creationflags,
            )
            decoder = codecs.getincrementaldecoder("utf-8")(errors="replace")
            assert proc.stdout is not None
            try:
                while True:
                    chunk = proc.stdout.read(1024)
                    if not chunk:
                        break
                    text = decoder.decode(chunk, final=False)
                    if text:
                        emitter.ansi(text)
                tail = decoder.decode(b"", final=True)
                if tail:
                    emitter.ansi(tail)
            finally:
                proc.stdout.close()
            rc = proc.wait()
            emitter.stage("Complete" if rc == 0 else f"Exited with code {rc}", progress=1.0)
            return rc

        return self.start_python_job(title=title, command=display, runner=_runner)

    def iter_sse(self, job_id: str, *, start_seq: int = 0) -> Iterator[str]:
        """Yield formatted Server-Sent Event frames for ``job_id`` until completion."""
        job = self.get(job_id)
        if job is None:
            yield _format_sse("error", {"error": f"Unknown job id: {job_id}"})
            return

        cursor = max(0, int(start_seq))
        while True:
            batch: list[JobEvent] = []
            finished = False
            with job.condition:
                batch = [ev for ev in job.events if ev.seq >= cursor]
                finished = job.status != "running"
                if not batch and not finished:
                    job.condition.wait(timeout=_SSE_HEARTBEAT_SECONDS)
                    batch = [ev for ev in job.events if ev.seq >= cursor]
                    finished = job.status != "running"
            if batch:
                for ev in batch:
                    cursor = ev.seq + 1
                    yield _format_sse(ev.event, ev.data, event_id=ev.seq)
            elif not finished:
                yield ": keepalive\n\n"
            if finished:
                with job.condition:
                    remaining = [ev for ev in job.events if ev.seq >= cursor]
                for ev in remaining:
                    cursor = ev.seq + 1
                    yield _format_sse(ev.event, ev.data, event_id=ev.seq)
                return


def _format_sse(event: str, data: Mapping[str, Any], *, event_id: int | None = None) -> str:
    lines: list[str] = []
    if event_id is not None:
        lines.append(f"id: {event_id}")
    lines.append(f"event: {event}")
    encoded = json.dumps(data, ensure_ascii=False)
    lines.append(f"data: {encoded}")
    return "\n".join(lines) + "\n\n"


def kcr_python_argv(*subcommand: str) -> list[str]:
    """Return argv to invoke the active ``kicad_cruncher`` CLI via ``sys.executable``."""
    return [sys.executable, "-m", "kicad_cruncher", *subcommand]
