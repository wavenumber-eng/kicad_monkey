from __future__ import annotations

import sys
from pathlib import Path

import corpus_output_paths as _corpus_output_paths
from _native_test_profile import source_free_native_enabled

TEST_GENERATED_CORPUS_ROOT = _corpus_output_paths.TEST_GENERATED_CORPUS_ROOT
resolve_test_corpus_output_path = _corpus_output_paths.resolve_test_corpus_output_path

TESTS_DIR = Path(__file__).resolve().parent
KICAD_PACKAGE_ROOT = TESTS_DIR.parent
WORKSPACE_ROOT = KICAD_PACKAGE_ROOT.parent
KICAD_MODULE_ROOT = KICAD_PACKAGE_ROOT / "src" / "py" / "kicad_monkey"
TESTS_REPO_ROOT = KICAD_PACKAGE_ROOT
SOURCE_ROOT = KICAD_PACKAGE_ROOT / "src" / "py"
if str(SOURCE_ROOT) not in sys.path:
    sys.path.insert(0, str(SOURCE_ROOT))

from kicad_monkey.testing import corpus as _corpus

# WN_TEST_CORPUS root (the folder holding kicad/), resolved at import when
# WN_TEST_CORPUS is set; when unset (e.g. standalone public CI without a
# private corpus), resolve lazily via __getattr__ on attribute access.
TEST_CORPUS_ROOT: Path
if not source_free_native_enabled():
    try:
        TEST_CORPUS_ROOT = _corpus.get_test_corpus_root()
    except RuntimeError:
        pass


def __getattr__(name: str) -> Path:
    if name == "TEST_CORPUS_ROOT":
        if source_free_native_enabled():
            raise RuntimeError("source-free native Rack tests cannot request a corpus root")
        return _corpus.get_test_corpus_root()
    raise AttributeError(name)


def ensure_import_paths() -> None:
    paths = [TESTS_DIR, KICAD_PACKAGE_ROOT / "src" / "py"]
    for path in paths:
        path_text = str(path)
        if path_text not in sys.path:
            sys.path.insert(0, path_text)
