"""KiCad source embedded-file bytes and source checksum verification."""

from __future__ import annotations

import base64
import binascii
import hashlib
import struct
import weakref

import zstandard

from ._api_markers import public_api
from .kicad_model import EmbeddedFile

_MASK = (1 << 64) - 1
_C1 = 0x87C37B91114253D5
_C2 = 0x4CF5AD432745937F
_BASE64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"


@public_api
def decode_embedded_file(file: EmbeddedFile) -> bytes | None:
    """Read existing source bytes; absent differs from explicitly empty data.

    Every nonempty encoded stream requires its authored SHA-256 or seeded
    MMH3 checksum. Complete concatenated zstd frames are supported. Source
    records remain unchanged; malformed data raises ValueError. KiCad decodes
    embedded files without size ceilings, and so does KiCad Monkey.
    """
    try:
        if file.data_presence == "absent":
            if file.data:
                raise ValueError("absent data presence disagrees with encoded payload")
            return None
        if file.data_presence not in {"empty", "encoded"}:
            raise ValueError("embedded data presence is invalid")
        if (file.data_presence == "empty") != (file.data == ""):
            raise ValueError("embedded data presence disagrees with encoded payload")
        if not file.data:
            return b""  # KiCad's explicitly empty data skips checksum verification.
        compressed = _decode_base64(file.data)
        decoded = _decode_zstd(compressed)
        _verify_checksum(file.checksum, decoded)
        return decoded
    except (ValueError, zstandard.ZstdError) as error:
        raise ValueError(f"embedded file {file.name!r}: {error}") from error


@public_api
class EmbeddedFileDecoder:
    """Decode embedded files, decoding and checking each distinct one once.

    ``decode`` returns and raises what :func:`decode_embedded_file` does. A
    file is known by its name, data presence, checksum and encoded data, so
    the copies of one model that KiCad embeds in every footprint using it are
    decoded and checked once and share one bytes object. A copy that differs
    in any of these, such as the same data under another checksum, is decoded
    and checked on its own. A decoder keeps what it decoded while it lives.
    """

    def __init__(self) -> None:
        self._decoded: dict[tuple[str, str | None, str, str], bytes | None] = {}
        self._failed: dict[tuple[str, str | None, str, str], ValueError] = {}

    def decode(self, file: EmbeddedFile) -> bytes | None:
        """Return ``decode_embedded_file(file)``, decoded once per distinct file."""
        key = (file.name, file.data_presence, file.checksum, file.data)
        if key in self._decoded:
            return self._decoded[key]
        failure = self._failed.get(key)
        if failure is not None:
            raise ValueError(str(failure)) from failure.__cause__
        try:
            decoded = decode_embedded_file(file)
        except ValueError as error:
            self._failed[key] = error
            raise
        self._decoded[key] = decoded
        return decoded


_OWNER_DECODERS: weakref.WeakKeyDictionary[object, EmbeddedFileDecoder] = (
    weakref.WeakKeyDictionary()
)


@public_api
def embedded_file_decoder(owner: object) -> EmbeddedFileDecoder:
    """Return the decoder kept for one board (or other owner) while it lives.

    Every caller reading that board's embedded files shares it, so a command
    decodes and checks each distinct payload once across all its views and
    sides. The owner itself is not changed.
    """
    decoder = _OWNER_DECODERS.get(owner)
    if decoder is None:
        decoder = _OWNER_DECODERS[owner] = EmbeddedFileDecoder()
    return decoder


class _CompressedOutput:
    def __init__(self):
        self.data = bytearray()

    def write(self, data):
        self.data.extend(data)
        return len(data)


def _encode_embedded_file(cls, name, file_type, payload, *, kicad_native: bool = False):
    """Owned implementation for EmbeddedFile byte constructors.

    When ``kicad_native=True``, matches KiCad 10.0.8's native embedded-file
    encoding: one-shot ``ZSTD_compress`` at level 15 with the content size
    recorded in the zstd frame header, and KiCad's legacy-tail MMH3-128
    checksum (matching ``kicad-monkey-core`` ``pcb_authoring::resource``).
    """
    if not isinstance(payload, bytes):
        raise TypeError("embedded source payload must be bytes")
    try:
        if kicad_native:
            if not payload:
                return cls(
                    name=name,
                    file_type=file_type,
                    data="",
                    checksum="",
                    data_presence="empty",
                )
            compressed = zstandard.ZstdCompressor(
                level=15,
                write_content_size=True,
            ).compress(payload)
            return cls(
                name=name,
                file_type=file_type,
                data=base64.b64encode(compressed).decode("ascii"),
                checksum=_mmh3_128(payload, legacy_tail=True),
                data_presence="encoded",
            )
        output = _CompressedOutput()
        with zstandard.ZstdCompressor().stream_writer(
            output,
            size=len(payload),
            write_size=64 * 1024,
            closefd=False,
        ) as stream:
            # Feed the compressor in fixed-size pieces.
            for offset in range(0, len(payload), 64 * 1024):
                stream.write(payload[offset : offset + 64 * 1024])
        return cls(
            name=name,
            file_type=file_type,
            data=base64.b64encode(output.data).decode("ascii"),
            checksum=hashlib.sha256(payload).hexdigest(),
            data_presence="encoded",
        )
    except (ValueError, zstandard.ZstdError) as error:
        raise ValueError(f"embedded file {name!r}: {error}") from error


def _decode_base64(encoded: str) -> bytes:
    if not encoded.isascii() or len(encoded) % 4:
        raise ValueError("base64 data or length is invalid")
    if encoded.endswith("==="):
        raise ValueError("base64 padding is invalid")
    padding = int(encoded.endswith("=")) + int(encoded.endswith("=="))
    try:
        decoded = base64.b64decode(encoded, validate=True)
    except binascii.Error as error:
        raise ValueError("base64 data or padding is invalid") from error
    if (padding == 2 and _BASE64.index(encoded[-3]) & 15) or (
        padding == 1 and _BASE64.index(encoded[-2]) & 3
    ):
        raise ValueError("base64 padding bits are invalid")
    return decoded


def _decode_zstd(compressed: bytes) -> bytes:
    # Small compressed feeds keep each temporary output small: zstd blocks
    # decode to at most 128 KiB, including highly compressed RLE blocks. There
    # is no allocation from an untrusted frame-size hint.
    chunk_size = 32
    output = bytearray()
    offset = 0
    pending = b""
    decoder = zstandard.ZstdDecompressor().decompressobj(read_across_frames=False)
    while pending or offset < len(compressed):
        if not pending:
            pending = compressed[offset : offset + chunk_size]
            offset += len(pending)
        output.extend(decoder.decompress(pending))
        pending = decoder.unconsumed_tail
        if decoder.eof:
            pending = decoder.unused_data
            if pending or offset < len(compressed):
                decoder = zstandard.ZstdDecompressor().decompressobj(
                    read_across_frames=False
                )
    if not decoder.eof:
        raise ValueError("zstd payload is truncated or incomplete")
    return bytes(output)


def _verify_checksum(expected: str, data: bytes) -> None:
    if not expected:
        raise ValueError("nonempty embedded payload is missing its checksum")
    if not expected.isascii():
        raise ValueError("source checksum is not ASCII hexadecimal")
    if len(expected) == 64:
        actual = hashlib.sha256(data).hexdigest()
        if expected.lower() == actual:
            return
        kind = "SHA-256"
    else:
        # Both tail variants share the whole-block body, so it is hashed once;
        # the legacy tail is finished only when the current one does not match
        # and differs from it only when the last block is partial.
        body = _mmh3_body(data)
        actual = _mmh3_finish(data, body, legacy_tail=False)
        if expected.upper() == actual or (
            len(data) % 16
            and expected.upper() == _mmh3_finish(data, body, legacy_tail=True)
        ):
            return
        kind = "MMH3-128"
    raise ValueError(f"{kind} checksum mismatch (expected {expected}, actual {actual})")


def _rotate(value: int, bits: int) -> int:
    return ((value << bits) | (value >> (64 - bits))) & _MASK


def _mix(value: int) -> int:
    value ^= value >> 33
    value = value * 0xFF51AFD7ED558CCD & _MASK
    value ^= value >> 33
    value = value * 0xC4CEB9FE1A85EC53 & _MASK
    return value ^ (value >> 33)


def _mmh3_128(data: bytes, *, legacy_tail: bool) -> str:
    """KiCad/native x64 seeded checksum, including accepted old tail padding."""
    return _mmh3_finish(data, _mmh3_body(data), legacy_tail=legacy_tail)


def _mmh3_body(data: bytes) -> tuple[int, int]:
    """The seeded state after every whole 16-byte block; both tails share it.

    The decode's hot loop: blocks are unpacked in one pass and the rotations
    are inlined (about a third faster than slicing and calling per block).
    """
    mask, c1, c2 = _MASK, _C1, _C2
    h1 = h2 = 0xABBA2345
    full = len(data) - len(data) % 16
    for k1, k2 in struct.iter_unpack("<QQ", memoryview(data)[:full]):
        k1 = k1 * c1 & mask
        h1 ^= ((k1 << 31 | k1 >> 33) & mask) * c2 & mask
        h1 = (((h1 << 27 | h1 >> 37) & mask) + h2) * 5 + 0x52DCE729 & mask
        k2 = k2 * c2 & mask
        h2 ^= ((k2 << 33 | k2 >> 31) & mask) * c1 & mask
        h2 = (((h2 << 31 | h2 >> 33) & mask) + h1) * 5 + 0x38495AB5 & mask
    return h1, h2


def _mmh3_finish(data: bytes, body: tuple[int, int], *, legacy_tail: bool) -> str:
    h1, h2 = body
    full = len(data) - len(data) % 16
    remainder = len(data) - full
    total = len(data)
    count = remainder
    if legacy_tail and remainder:
        padded = remainder + 4 - (remainder + 4) % 4
        count = padded & 15
        total = full + padded
    tail = data[full:] + bytes(16 - remainder)
    if count > 8:
        k2 = int.from_bytes(tail[8:count], "little")
        h2 ^= _rotate(k2 * _C2 & _MASK, 33) * _C1 & _MASK
    if count:
        k1 = int.from_bytes(tail[: min(count, 8)], "little")
        h1 ^= _rotate(k1 * _C1 & _MASK, 31) * _C2 & _MASK
    h1 ^= total
    h2 ^= total
    h1 = (h1 + h2) & _MASK
    h2 = (h2 + h1) & _MASK
    h1, h2 = _mix(h1), _mix(h2)
    h1 = (h1 + h2) & _MASK
    h2 = (h2 + h1) & _MASK
    return f"{h1:016X}{h2:016X}"
