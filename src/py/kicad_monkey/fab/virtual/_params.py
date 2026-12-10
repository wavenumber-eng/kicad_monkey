"""Detect effective virtual-layer parameters per component from a ``FabView``.

Reuses the exact virtual-layer resolvers (assembly outline detail, diodes,
capacitors, inductors, resistors, and Pin 1) so stamped footprint and schematic
parameters always match what ``vdoc`` renders.
"""

from __future__ import annotations

from typing import TYPE_CHECKING

from ._assembly import _effective_outline_detail, _outline_visible
from ._capacitors import resolve_capacitor_component
from ._diodes import resolve_diode_component
from ._inductors import resolve_inductor_component
from ._pin1 import _select_pin1, resolve_effective_pin1_style
from ._resistors import resolve_resistor_component
from ._types import VirtualLayerOptions
from ._visibility import is_component_fitted_for_assembly, lookup_designator_override

if TYPE_CHECKING:
    from kicad_monkey.fab.view.queries import FabView


def detect_virtual_parameters(
    view: FabView,
    options: VirtualLayerOptions | None = None,
) -> dict[str, dict[str, str]]:
    """Return ``{refdes: {PARAM_NAME: value}}`` detected for every fitted component on ``view``.

    Only emits parameters relevant to each component's detected class:
    - All visible components: ``ASSEMBLY_OUTLINE`` (``simple`` | ``detail`` | ``bounding_box``)
    - Diodes: ``DIODE_TYPE``, ``CATHODE_PAD``, ``ANODE_PAD``
    - Polarized capacitors: ``CAPACITOR_TYPE``, ``POSITIVE_PAD``, ``NEGATIVE_PAD``
    - Polarized inductors: ``INDUCTOR_TYPE``, ``INDUCTOR_POLARITY_PAD``
    - Resistors: ``RESISTOR_STYLE`` (``zigzag`` | ``box``)
    - Pin-1 components: ``PIN1_PAD``, ``PIN1_STYLE``
    """
    opts = options or VirtualLayerOptions()
    diode_prefixes = frozenset(
        p.strip().upper() for p in opts.diodes.designator_prefixes if p.strip()
    )
    pin1_excluded = frozenset(
        p.strip().upper() for p in opts.pin1.exclude_designator_prefixes if p.strip()
    )
    pin1_two_pin_excluded = frozenset(
        p.strip().upper() for p in opts.pin1.exclude_two_pin_prefixes if p.strip()
    )
    pin1_overrides = dict(opts.pin1.overrides)

    detected: dict[str, dict[str, str]] = {}
    for comp in view.placements():
        if not is_component_fitted_for_assembly(comp, view, opts.visibility):
            continue
        ref = (
            comp.output_designator
            if isinstance(comp.output_designator, str) and comp.output_designator
            else comp.designator
        ).strip()
        if not ref:
            continue

        params: dict[str, str] = {}

        if _outline_visible(comp, opts, view=view):
            params["ASSEMBLY_OUTLINE"] = str(_effective_outline_detail(comp, opts))

        diode = resolve_diode_component(comp, opts, prefixes=diode_prefixes)
        if diode is not None:
            params[opts.diodes.type_parameter] = str(diode.diode_type)
            if diode.cathode_pins:
                params[opts.diodes.cathode_parameter] = diode.cathode_pins[0].name.strip()
            if diode.anode_pins:
                params[opts.diodes.anode_parameter] = diode.anode_pins[0].name.strip()

        cap = resolve_capacitor_component(comp, opts)
        if cap is not None and cap.polarized:
            params[opts.capacitors.type_parameter] = "polarized"
            if cap.positive_pins:
                params[opts.capacitors.positive_parameter] = cap.positive_pins[0].name.strip()
            if cap.negative_pins:
                params[opts.capacitors.negative_parameter] = cap.negative_pins[0].name.strip()

        ind = resolve_inductor_component(comp, opts)
        if ind is not None and ind.polarized:
            params[opts.inductors.type_parameter] = "polarized"
            if ind.polarity_pins:
                params[opts.inductors.polarity_parameter] = ind.polarity_pins[0].name.strip()

        res = resolve_resistor_component(comp, opts)
        if res is not None:
            params[opts.resistors.style_parameter] = str(res.style)

        # Generic Pin 1 marker for non-diode, non-polarized-cap components
        if diode is None and not (cap is not None and cap.polarized):
            selected_pin1 = _select_pin1(
                comp,
                excluded_prefixes=pin1_excluded,
                two_pin_excluded_prefixes=pin1_two_pin_excluded,
                explicit_polarity_params=(
                    opts.diodes.cathode_parameter,
                    opts.diodes.anode_parameter,
                ),
                overrides=pin1_overrides,
                visibility=opts.visibility,
                pad_parameter=opts.pin1.pad_parameter,
                visibility_mode=opts.pin1.visibility_mode,
                exclude_single_pin=opts.pin1.exclude_single_pin,
            )
            if selected_pin1 is not None:
                pin_obj, _is_grid = selected_pin1
                override = lookup_designator_override(pin1_overrides, comp)
                params[opts.pin1.pad_parameter] = pin_obj.name.strip()
                params[opts.pin1.style_parameter] = str(
                    resolve_effective_pin1_style(comp, opts, override)
                )

        if params:
            detected[ref] = params

    return detected
