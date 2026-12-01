# KiCad Monkey `2026.10.5`

Development snapshot for 2026-10-05; no publication is implied.

`decode_embedded_file(file, *, limits=None)` reads the existing Python
`EmbeddedFile` source record and returns `bytes | None`. `EmbeddedDecodeLimits`
has the same native defaults: 384 MiB encoded, 288 MiB compressed and 256 MiB
decoded per resource. Source absence returns `None`; explicitly empty `(data)`
returns `b""` and skips checksum validation, matching the native KiCad source
reader. Metadata and original encoded data are not rewritten.

Nonempty payloads require the authored SHA-256 checksum or KiCad's
`0xABBA2345`-seeded MMH3 x64 128-bit checksum. The accepted old tail-padding
variant matches the existing native implementation. Matching hexadecimal case
is immaterial; missing, malformed and mismatched checksums fail with resource
context. Base64 padding and tail bits are checked, and compressed-byte limits
are applied before decoding allocation.

The source stream permits valid concatenated and skippable zstd frames, including
unknown-content-size frames. Decoding processes small compressed chunks, checks
each frame's completion, carries its unused bytes to the next frame and checks
the decoded ceiling before retaining more output. It does not allocate from a
frame's claimed content size, use a one-shot fallback or impose a single-frame
rule. Junk, incomplete final frames and oversized output fail. Temporary output
is bounded by the compressed feed and zstd's maximum block size.

This path avoids Python zstandard 0.25's unknown-size one-shot trailing-data
behavior and does not use its stream-reader EOF as proof of a complete final
frame. The native source reader remains the behavior authority; no native codec,
domain schema or additional dependency changes are introduced. This source
operation is independent of downstream canonical resource codecs and their
different limits.

`EmbeddedFile.from_bytes(name, file_type, payload, *, limits=None)` owns the
corresponding source encoding operation. It checks raw input against the decoded
ceiling, writes compressed output through a bounded sink and checks encoded size
before base64 allocation. Empty input produces a valid zstd frame and the SHA-256
of empty bytes. `from_worksheet` delegates after a bounded file read. Downstream
writers can therefore translate existing raw canonical file bytes into valid
KiCad source without copying a codec or creating a temporary worksheet.

Native `AuthoredFootprintOccurrence.canonical_text(limits)` delegates to the
existing occurrence writer and root/identity/field/cache-coordinate validators.
It uses actual occurrence placement rather than standalone cache anchors. The
context-free source fragment cannot prove board net/resource closure. A domain
operation selecting component text must prove current membership, layers, values,
visibility and receipts against the complete actual canonical board; the source
primitive does not construct a partial board or invent board defaults.
Footprint user-text cache validation resolves whole-field `%R`/`%V` through the
existing source resolver and actual footprint fields. The authored expression
and cache are retained; stale values, missing fields and wrong cache angles are
refused. Property values and unknown or compound percent forms stay literal.

Python source emission also retains full finite f64 render-cache contour
coordinates. These off-grid points can result from actual occurrence rotation;
rounding them to the ordinary six-decimal millimetre grid loses integer
nanometre geometry on reimport. A private numeric transport marker keeps the
in-memory S-expression numeric and preserves source-model points unchanged.
Only cached `xy` points use this transport; ordinary grid and angle formatting
remain unchanged. Actual Cruncher source identity/write-readback and SVG
consumption are covered in the same change.

The actual Cruncher embedded STEP retrieval calls the public reader. Its byte
cache includes checksum and source presence, so a declaration with a forged
checksum cannot reuse a previously verified decode of the same encoded data.
Shared actual-source vectors exercise both Python and the native source reader;
focused checks cover all 0–32-byte MMH3 tails, stream completion, inclusive
limits and bounded allocation for high compression ratios.

The relevant library contracts are the official
[incremental decompressor API](https://python-zstandard.readthedocs.io/en/latest/decompressor.html#zstddecompressionobj)
and [zstd frame/block format](https://github.com/facebook/zstd/blob/v1.5.7/doc/zstd_compression_format.md).
