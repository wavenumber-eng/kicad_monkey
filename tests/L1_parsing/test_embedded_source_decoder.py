"""Actual source bytes match native embedded-resource decoding controls."""

import base64
import copy
import hashlib
import json
from pathlib import Path

import pytest
from kicad_monkey import decode_embedded_file
from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_model import EmbeddedFile

VECTORS = json.loads(
    (
        Path(__file__).parent / "vectors/embedded_resource_decode_vectors.a0.json"
    ).read_text()
)["vectors"]


@pytest.mark.parametrize("vector", VECTORS, ids=lambda row: row["case"])
def test_shared_native_source_decoder_vectors(vector):
    data = "" if vector["encoded"] is None else f"(data |{vector['encoded']}|)"
    source = f'''(footprint "A" (embedded_files (file (name "{vector["case"]}.bin")
      (type other) {data} (checksum "{vector["checksum"]}"))))'''
    file = KiCadFootprint.from_string(source).embedded_files[0]
    before = copy.deepcopy(file.__dict__)
    if vector["error"]:
        with pytest.raises(ValueError) as caught:
            decode_embedded_file(file)
        assert file.name in str(caught.value)
    else:
        expected = (
            None
            if vector["decoded_base64"] is None
            else base64.b64decode(vector["decoded_base64"])
        )
        assert decode_embedded_file(file) == expected
    assert file.__dict__ == before


@pytest.mark.parametrize(
    "payload",
    [b"", b"source bytes", bytes(range(256)) * 1024],
    ids=["empty", "small", "binary-256KiB"],
)


def test_owned_byte_encoder_preserves_actual_source_fields_and_decoded_bytes(payload):
    file = EmbeddedFile.from_bytes(" Actual.STEP ", "model", payload)
    assert file.name == " Actual.STEP " and file.file_type == "model"
    assert file.data_presence == "encoded" and file.data
    assert file.checksum == hashlib.sha256(payload).hexdigest()
    compressed = base64.b64decode(file.data, validate=True)
    assert compressed
    assert EmbeddedFile.from_bytes(file.name, file.file_type, payload) == file
    assert decode_embedded_file(file) == payload


def test_worksheet_constructor_delegates_same_source_encoding(tmp_path):
    payload = b"(kicad_wks (version 20240108))"
    source = tmp_path / "actual.wks"
    source.write_bytes(payload)
    assert EmbeddedFile.from_worksheet(source) == EmbeddedFile.from_bytes(
        source.name, "worksheet", payload
    )
