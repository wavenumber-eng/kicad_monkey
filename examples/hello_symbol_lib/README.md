# hello_symbol_lib

Author a custom 3-pin LDO regulator `LibSymbol` programmatically inside a
`KiCadSymbolLib`, merge existing symbols from a staged `.kicad_sym` library,
save the combined library, and render SVG previews for each symbol.

## What It Shows

1. Constructing a `LibSymbol` with `LibSubSymbol`, `SymRectangle`, `SymPin`, and `SymProperty`
2. Loading an existing `.kicad_sym` file with `KiCadSymbolLib.from_file()`
3. Merging symbols via `KiCadSymbolLib.add_symbol()` and saving with `KiCadSymbolLib.save()`
4. Rendering per-symbol SVG previews via `KiCadSymbolLib.to_svg()`

## Input

```text
examples/assets/symbols/sample_parts.kicad_sym
```

## Run

From the repository root:

```sh
uv run python examples/hello_symbol_lib/hello_symbol_lib.py
```

## Output

```text
examples/hello_symbol_lib/output/hello_symbols.kicad_sym
examples/hello_symbol_lib/output/symbol_LDO_3V3.svg
examples/hello_symbol_lib/output/symbol_OPAMP_DUAL_unit1.svg
examples/hello_symbol_lib/output/symbol_OPAMP_DUAL_unit2.svg
examples/hello_symbol_lib/output/symbol_GND.svg
```
