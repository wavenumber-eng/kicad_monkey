# pcb_3d_model_embedding

Demonstrate the complete KiCad 10 native embedded 3D STEP (`kicad-embed://`)
workflow on `hlr_test.kicad_pcb`: inspect `KiCadPcb.embedded_files`, decode
Zstandard + Base64 STEP payloads with `decode_embedded_file()`, verify MMH3-128
checksums and ISO-10303-21 headers, and re-pack extracted `.STEP` bytes into a
fresh self-contained `.kicad_pcb` using `EmbeddedFile.from_kicad_bytes()`.

## What It Shows

1. Inspecting board-scope embedded 3D models via `KiCadPcb.embedded_files`
2. Decoding KiCad 10 Zstandard + Base64 payloads with `decode_embedded_file()`
3. Verifying ISO-10303-21 STEP headers and KiCad 10 MMH3-128 checksums
4. Re-packing raw STEP bytes into a portable board with `EmbeddedFile.from_kicad_bytes()` and proving byte-exact round-trip after `KiCadPcb.save()` / `KiCadPcb.from_file()`

## Input

```text
examples/assets/projects/hlr_sot23/hlr_test.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/pcb_3d_model_embedding/pcb_3d_model_embedding.py
```

## Output

```text
examples/pcb_3d_model_embedding/output/extracted_models/SOT23-5.STEP
examples/pcb_3d_model_embedding/output/repacked_portable.kicad_pcb
examples/pcb_3d_model_embedding/output/embedded_3d_report.json
```
