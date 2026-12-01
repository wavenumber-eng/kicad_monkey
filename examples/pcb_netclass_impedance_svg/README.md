# pcb_netclass_impedance_svg

Load the 4-layer controlled-impedance reference project (`impedance_4layer.kicad_pro`
and `impedance_4layer.kicad_pcb`), read `KiCadProject.net_settings.classes` and
`netclass_assignments`, and generate per-layer Paper and Dark SVG review diagrams
highlighting each controlled-impedance class (`RF_50OHM`, `USB_90OHM_DIFF`,
`ETH_100OHM_DIFF` across both `F.Cu` and `B.Cu`, and `PWR_3V3`) alongside
standalone HTML review pages.

With `metadata=True`, `Fab.to_svg()` tags every copper primitive with `data-kind`
and `data-net`. Post-processing those attributes turns a single board render into
color-coded SI/impedance sign-off plots without duplicating geometry code.

## What It Shows

1. Reading controlled-impedance net classes from `KiCadProject.from_file()` via `KiCadProjectNetSettings` and `KiCadProjectNetClass`
2. Identifying only the copper layers (`F.Cu`, `B.Cu`) carrying real routed `Segment` or `Arc` length per net class
3. Rendering metadata-enriched copper + outline + drill SVGs through `Fab.to_svg(metadata=True, scale=10.0)`
4. Recoloring elements by `data-kind` (`route`, `pad_land`, `via_land`) and `data-net` with review draw ordering for both Paper and Dark themes
5. Writing standalone HTML review pages and `impedance_review_manifest.json`

## Input

```text
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pro
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pcb
```

## Run

From the repository root:

```sh
uv run python examples/pcb_netclass_impedance_svg/pcb_netclass_impedance_svg.py
```

## Output

```text
examples/pcb_netclass_impedance_svg/output/svgs/RF_50OHM_F_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/RF_50OHM_F_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/USB_90OHM_DIFF_F_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/USB_90OHM_DIFF_F_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/ETH_100OHM_DIFF_F_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/ETH_100OHM_DIFF_F_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/ETH_100OHM_DIFF_B_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/ETH_100OHM_DIFF_B_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/PWR_3V3_F_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/PWR_3V3_F_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/html/
examples/pcb_netclass_impedance_svg/output/impedance_review_manifest.json
```
