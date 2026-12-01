# Source authoring preserves optional setup declarations

`AuthoredSetup::set_grid_origin_declaration` accepts an optional existing
`AuthoredPoint`: `None` omits the declaration and `Some` retains an explicit zero
or nonzero point. `set_tenting_declaration` accepts the existing
`AuthoredFrontBackPolicy`; absent sides remain absent, false emits `no`, true
emits `yes`, and an empty policy omits the clause.

These are ordinary public source authoring capabilities. They do not add PCB A0
fields, acquisition witnesses, or CAD syntax. Existing constructor/default
callers retain exactly their legacy grid and bare-side/empty tenting output
when the emission options remain unset. Direct struct literals can set the new
`emit_grid_origin` and `tenting_declaration` options to `None` for that behavior.
The development version remains 2026.10.6.
