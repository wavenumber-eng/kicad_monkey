# Contracts

This directory stores public machine-readable command manifests and future
schema contracts.

Current contracts:

- `command_manifest.a0.json` lists public CLI commands using the
  `wn_dev_std.command_manifest.a0` governance contract.
- `board_3d_config.a0.schema.json` defines the shared whole-board STEP and GLB
  configuration contract used by `step` and `glb` (`kcr` and `k3`).
- `bom_pnp_config.a0.schema.json` defines the shared BOM/PnP/JLC config
  contract used by `bom`, `pnp`, and `jlc`.
- `interface_design_manifest.a0.json` lists major interfaces that require
  durable design documentation.
- `library_extraction_bundle.a0.schema.json` defines the metadata emitted in
  `library_extraction.json`, including raw parameter/property maps and
  canonical part fields.
- `pcb_clean_config.a0.schema.json` defines the first PCB cleanup config
  contract used by `pcb clean`.
- `pcb_layer_step_config.a0.schema.json` defines the A0 `pcb-layer-step`
  fixture-alignment STEP config contract used by `pcb-layer-step`.
- `pcb_svg_config.a0.schema.json` defines the A0 `pcb.svg.config` view and
  layer-output config contract used by `pcb-svg`.
- `source_relink.a0.schema.json` defines the optional `project-lib`
  `source_relink.json` dry-run/apply report.
- `toon_manifest.a0.schema.json` defines the portable digest-indexed artifact
  manifest emitted by the Python and native `toon` command.
- `toon_timings.a0.schema.json` defines the optional machine-readable phase and
  model-work profile emitted by native `toon --timings`. Both Toon contracts
  carry assembly enablement and base/named/all variant provenance; scoped SVG
  paths remain portable relative paths.
