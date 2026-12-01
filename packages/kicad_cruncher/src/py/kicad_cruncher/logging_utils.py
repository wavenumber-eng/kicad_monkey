"""CLI logging helpers for kicad_cruncher."""

from __future__ import annotations

import logging
import os
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import TextIO

from colorama import Fore, Style
from colorama import init as colorama_init

colorama_init()

# Progress lines follow Altium Cruncher's wording; the Rust CLI prints the
# same text from its `progress` module.
COMPONENT_PROGRESS_INTERVAL = 25


class ColoredFormatter(logging.Formatter):
    """Logging formatter that colors warnings and errors on terminals."""

    COLORS = {
        logging.DEBUG: Fore.CYAN,
        logging.INFO: "",
        logging.WARNING: Fore.YELLOW,
        logging.ERROR: Fore.RED,
        logging.CRITICAL: Fore.RED + Style.BRIGHT,
    }
    RESET = Style.RESET_ALL

    def __init__(self, fmt: str | None = None, *, use_color: bool = True) -> None:
        super().__init__(fmt)
        self._use_color = use_color

    def format(self, record: logging.LogRecord) -> str:
        """Format one log record."""
        message = super().format(record)
        if not self._use_color:
            return message
        color = self.COLORS.get(record.levelno, "")
        return f"{color}{message}{self.RESET}" if color else message


def _configure_stream_encoding_errors(stream: object) -> None:
    reconfigure = getattr(stream, "reconfigure", None)
    if not callable(reconfigure):
        return
    try:
        reconfigure(errors="backslashreplace")
    except Exception:
        return


_LOGGING_NO_COLOR = False


def setup_cli_logging(
    level: int = logging.INFO,
    *,
    force_flush: bool = False,
    stream: TextIO | None = None,
    no_color: bool = False,
) -> None:
    """Configure root logging for CLI commands."""
    global _LOGGING_NO_COLOR
    _LOGGING_NO_COLOR = bool(no_color)
    output = sys.stdout if stream is None else stream
    _configure_stream_encoding_errors(output)
    _configure_stream_encoding_errors(sys.stdout)
    _configure_stream_encoding_errors(sys.__stdout__)
    _configure_stream_encoding_errors(sys.stderr)

    use_color = _stage_color_enabled(output, no_color=no_color)
    handler = logging.StreamHandler(output)
    handler.setFormatter(ColoredFormatter("%(message)s", use_color=use_color))
    handler.setLevel(level)

    if force_flush:
        original_emit = handler.emit

        def flushing_emit(record: logging.LogRecord) -> None:
            original_emit(record)
            output.flush()

        handler.emit = flushing_emit

    root = logging.getLogger()
    root.setLevel(level)
    root.handlers.clear()
    root.addHandler(handler)


def _stage_color_enabled(stream: object | None = None, *, no_color: bool = False) -> bool:
    """Return whether stage/progress messages should include terminal color."""
    if (
        no_color
        or _LOGGING_NO_COLOR
        or os.environ.get("NO_COLOR") is not None
        or os.environ.get("TERM") == "dumb"
    ):
        return False
    if os.environ.get("FORCE_COLOR"):
        return True
    output_stream = sys.stdout if stream is None else stream
    isatty = getattr(output_stream, "isatty", None)
    return bool(callable(isatty) and isatty())


def _color_stage_text(text: str, color: str) -> str:
    if not _stage_color_enabled():
        return text
    return f"{color}{text}{Style.RESET_ALL}"


def stage_start_text(text: str) -> str:
    """Return a high-visibility stage-start message for CLI logs."""
    return _color_stage_text(text, f"{Style.BRIGHT}{Fore.CYAN}")


def stage_progress_text(text: str) -> str:
    """Return a lower-emphasis progress message for CLI logs."""
    return _color_stage_text(text, Fore.CYAN)


def stage_done_text(text: str) -> str:
    """Return a completion message for CLI logs."""
    return _color_stage_text(text, Fore.GREEN)


def log_preparing_step_models(logger: logging.Logger, batch: str, total: int) -> None:
    """Announce a batch of unique STEP models, for example batch ``top``."""
    logger.info("Preparing %s STEP models: %d unique models", batch, total)


def log_step_model_done(
    logger: logging.Logger,
    batch: str,
    done: int,
    total: int,
    name: str,
    owner: str,
    *,
    failed: bool,
) -> None:
    """Report one finished STEP model of a batch, in completion order."""
    logger.info(
        "%s %s STEP model %d/%d: %s (%s)",
        "Failed" if failed else "Completed",
        batch,
        done,
        total,
        name,
        owner,
    )


def log_component_progress(
    logger: logging.Logger, verb: str, side: str, index: int, total: int, reference: str
) -> None:
    """Report the first component and every 25th, such as ``Illustrating top``."""
    if index == 1 or index % COMPONENT_PROGRESS_INTERVAL == 0:
        logger.info("%s %s components: %d/%d (%s)", verb, side, index, total, reference)


def phase_seconds_text(phases_ms: Mapping[str, float]) -> str:
    """Return ``name 1.234s, ...`` for a mapping of phase milliseconds."""
    return ", ".join(f"{name} {value / 1000:.3f}s" for name, value in phases_ms.items())


def log_cache_summary(logger: logging.Logger, reused: int, stored: int, directory: Path) -> None:
    """Report a run's persistent kcr cache use, when it reused or stored anything."""
    if reused or stored:
        logger.info("Cache: %d reused, %d stored (%s)", reused, stored, directory)
