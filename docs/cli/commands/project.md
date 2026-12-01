# `kcr project`

KiCad project workflows. Use `project create` to scaffold a new project.

**Runtime:** Python `kcr`

**Guide:** [Projects, Variants & Design](../../project.md)

## Usage

```sh
kcr project [-h] {create} ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr project create` | Scaffold a new KiCad project (.kicad_pro + top-level .kicad_sch, optional embedded worksheet, library tables, and PCB). Use --tui for the interactive form. |

### `kcr project create`

Scaffold a new KiCad project (.kicad_pro + top-level .kicad_sch, optional embedded worksheet, library tables, and PCB). Use --tui for the interactive form.

```sh
kcr project create [-h] [--name NAME]
                                     [--size {A4,A3,A2,A1,A0,A,B,C,D,E,USLetter,USLegal,USLedger}]
                                     [--dir DIRECTORY]
                                     [--sheet-name SHEET_NAME]
                                     [--worksheet WORKSHEET]
                                     [--no-embed-worksheet] [--with-pcb]
                                     [--no-lib-tables] [--no-subdir]
                                     [--text-var NAME=VALUE]
                                     [--company COMPANY] [--rev REV]
                                     [--date DATE] [--comment TEXT]
                                     [--symbol-lib NICK=URI]
                                     [--footprint-lib NICK=URI]
                                     [--config FILE.jsonc]
                                     [--emit-config [FILE.jsonc]] [--tui]
```

#### Options

| Flag | Description |
| --- | --- |
| `--name` `NAME` | project name (also the file stem) |
| `--size`, `--page-size` `SIZE` | schematic page size from KiCad's standard set (default owned by kicad_monkey) |
| `--dir`, `--directory` `DIRECTORY` | directory to create the project in (default: current dir) |
| `--sheet-name` `SHEET_NAME` | top-level sheet/title name (default: project name) |
| `--worksheet` `WORKSHEET` | path to a .wks drawing sheet to embed |
| `--no-embed-worksheet` | reference the worksheet by path instead of embedding it |
| `--with-pcb` | also create a blank .kicad_pcb |
| `--no-lib-tables` | do not create empty sym-lib-table / fp-lib-table |
| `--no-subdir` | write into --dir directly instead of a <name>/ subfolder |
| `--text-var` `NAME=VALUE` | add a project text variable (repeatable) |
| `--company` `COMPANY` | schematic title-block company |
| `--rev`, `--revision` `REV` | schematic title-block revision |
| `--date` `DATE` | schematic title-block date (e.g. 2026-06-22) |
| `--comment` `TEXT` | title-block comment line 1..9 (repeatable) |
| `--symbol-lib` `NICK=URI` | add a symbol library to sym-lib-table (repeatable) |
| `--footprint-lib` `NICK=URI` | add a footprint library to fp-lib-table (repeatable) |
| `--config` `FILE.jsonc` | load all options from a JSONC config file |
| `--emit-config` `FILE.jsonc` | write a commented default JSONC config and exit |
| `--tui` | open the interactive terminal form instead of using flags |

## Examples

```sh
# Scaffold a new KiCad project
kcr project create my_board -o projects/my_board
```

## Related

- [kcr health](health.md)
- [kcr project-lib](project-lib.md)
