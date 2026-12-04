# pcb_netclass_impedance_svg

Load the open-source 6-layer **ThunderScope Rev 5.3** oscilloscope hardware
design (`Thunderscope_Rev5.3.kicad_pro`, `.kicad_pcb`, and `.kicad_dru`),
resolve wildcard net-class patterns from `KiCadProject.net_settings`, and
generate per-layer Paper and Dark SVG review diagrams highlighting controlled-impedance
and high-speed differential classes across both outer microstrip (`F.Cu`, `B.Cu`)
and inner stripline (`In3.Cu`) layers alongside standalone HTML review pages.

With `metadata=True`, `Fab.to_svg()` tags every copper primitive with `data-kind`
and `data-net`. Caching one base render per `(layer, theme)` and recoloring by
`data-net` generates per-class SI/impedance review plots for a 1,022-footprint,
6-layer board in a few seconds.

## What It Shows

1. Resolving controlled-impedance net classes from both `netclass_assignments` and wildcard `netclass_patterns` (`fnmatchcase`) in `KiCadProject.net_settings`
2. Pairing project net classes with per-layer outer/inner trace-width and differential-pair gap constraints from `.kicad_dru`
3. Mapping an arbitrary N-layer stackup (`F.Cu`, `In1.Cu`..`In4.Cu`, `B.Cu`) dynamically via `KiCadFabView.layers()`
4. Caching one metadata-enriched `Fab.to_svg(metadata=True)` render per `(layer, theme)` and highlighting active class traces, pads, and vias over muted background copper
5. Writing standalone HTML review pages and `impedance_review_manifest.json` for `FE_50Z` (50 Ω front-end), `FE_100Z_Diff` (100 Ω front-end diff pairs), `LVDS_ADC` (100 Ω ADC bus), and `PCIe` (85 Ω Gen3 diff pairs on `In3.Cu` and `B.Cu`)

## Input & Hardware License

```text
examples/assets/projects/thunderscope_rev5_3/Thunderscope_Rev5.3.kicad_pro
examples/assets/projects/thunderscope_rev5_3/Thunderscope_Rev5.3.kicad_pcb
examples/assets/projects/thunderscope_rev5_3/Thunderscope_Rev5.3.kicad_dru
```

This example uses the open-source **ThunderScope Rev 5.3** PCB by **EEVengers**
(`https://github.com/EEVengers/ThunderScope`, commit `df2b845927f9`), licensed
under the **CERN Open Hardware Licence Version 2 — Permissive (`CERN-OHL-P-2.0`)**.
The full unmodified license text and upstream provenance notice are bundled
alongside the board in
`examples/assets/projects/thunderscope_rev5_3/LICENSE` and `SOURCE.md`.

## Run

From the repository root:

```sh
uv run python examples/pcb_netclass_impedance_svg/pcb_netclass_impedance_svg.py
```

## Output

```text
examples/pcb_netclass_impedance_svg/output/svgs/FE_50Z_F_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/FE_50Z_F_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/FE_100Z_Diff_F_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/FE_100Z_Diff_F_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/LVDS_ADC_F_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/LVDS_ADC_F_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/PCIe_In3_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/PCIe_In3_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/svgs/PCIe_B_Cu.svg
examples/pcb_netclass_impedance_svg/output/svgs/PCIe_B_Cu_dark.svg
examples/pcb_netclass_impedance_svg/output/html/
examples/pcb_netclass_impedance_svg/output/impedance_review_manifest.json
```
