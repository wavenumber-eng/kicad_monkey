"""Actual Cruncher STEP acquisition uses Monkey's bounded source decoder."""

import base64
import copy
import hashlib
from pathlib import Path

import pytest
import zstandard
from kicad_cruncher import kicad_cruncher_cmd_pcb_svg as command
from kicad_cruncher.kicad_cruncher_pcb_illustration import embedded_models
from kicad_monkey import kicad_embedded_resources
from kicad_monkey.kicad_pcb import KiCadPcb


def test_actual_embedded_step_retrieval_consumes_complete_source_and_checks_cached_declarations():
    first, second = b"ISO-10303-21;\nHEADER;\n", b"ENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"
    payload = first + second
    encoded = base64.b64encode(
        zstandard.ZstdCompressor(write_content_size=False).compress(first)
        + zstandard.ZstdCompressor().compress(second)
    ).decode()
    checksum = hashlib.sha256(payload).hexdigest()
    source = f'''(kicad_pcb (version 20240108)
      (embedded_files (file (name "actual.step") (type model) (data |{encoded}|)
        (checksum "{checksum}")))
      (footprint "A" (layer "F.Cu") (model "kicad-embed://actual.step")))'''
    pcb = KiCadPcb.from_string(source)
    before = copy.deepcopy(pcb.__dict__)
    footprint = pcb.footprints[0]
    command._STEP_BYTES_CACHE.clear()
    assert (
        command._resolve_model_step_bytes(
            pcb, footprint, footprint.models[0], Path("source.kicad_pcb")
        )
        == payload
    )
    assert pcb.__dict__ == before
    # Same encoded bytes with another declaration may not reuse prior proof.
    pcb.embedded_files[0].checksum = "0" * 64
    with pytest.raises(ValueError, match="checksum mismatch"):
        command._resolve_model_step_bytes(
            pcb, footprint, footprint.models[0], Path("source.kicad_pcb")
        )


def test_toon_and_pcb_svg_share_one_monkey_decode_per_distinct_footprint_copy(monkeypatch):
    payload = b"ISO-10303-21;\nEND-ISO-10303-21;\n"
    encoded = base64.b64encode(zstandard.ZstdCompressor().compress(payload)).decode()

    def footprint(reference, checksum):
        return f'''(footprint "A" (layer "F.Cu")
          (property "Reference" "{reference}")
          (model "kicad-embed://part.step")
          (embedded_files (file (name "part.step") (type model) (data |{encoded}|)
            (checksum "{checksum}"))))'''

    good = hashlib.sha256(payload).hexdigest()
    pcb = KiCadPcb.from_string(
        "(kicad_pcb (version 20240108)"
        + footprint("U1", good)
        + footprint("U2", good)
        + footprint("U3", "0" * 64)
        + ")"
    )
    calls = []
    real_decode = kicad_embedded_resources.decode_embedded_file
    monkeypatch.setattr(
        kicad_embedded_resources,
        "decode_embedded_file",
        lambda file: calls.append(file.checksum) or real_decode(file),
    )
    before = copy.deepcopy(pcb.__dict__)
    warnings = []
    steps = [
        step
        for _side in ("top", "bottom")
        for item in pcb.footprints
        for _model, step in embedded_models(pcb, item, warnings)
    ]
    steps += [
        command._resolve_model_step_bytes(pcb, item, item.models[0], Path("b.kicad_pcb"))
        for item in pcb.footprints[:2]
    ]
    # The two good copies are decoded and checked once for both sides and
    # both commands; the copy with another checksum is checked on its own.
    assert calls == [good, "0" * 64]
    assert len(steps) == 6 and all(step is steps[0] for step in steps)
    assert steps[0] == payload
    assert [w.split(":")[0] for w in warnings] == ["U3", "U3"]
    assert all("checksum mismatch" in w for w in warnings)
    assert pcb.__dict__ == before
