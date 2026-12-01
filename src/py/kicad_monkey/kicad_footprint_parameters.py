"""Source-owned standalone custom properties, separate from standard fields."""

from ._api_markers import public_api
from .kicad_footprint import KiCadFootprint
from .kicad_footprint_primary_fields import (
    FootprintPrimaryFieldCapabilityError,
    footprint_text_source_order,
)

_STANDARD = frozenset({"Reference", "Value", "Description", "Datasheet", "Footprint"})
_LEGACY_SYSTEM = frozenset({
    "ki_keywords", "ki_locked", "ki_description", "Sheetfile", "Sheet file", "Sheetname", "Sheet name",
})


@public_api
def is_standalone_footprint_custom_property(name, *, file_version):
    """Classify one exact property name using an explicit source/target version."""
    if not isinstance(name, str):
        raise TypeError("footprint property name must be a string")
    if not isinstance(file_version, int) or isinstance(file_version, bool) or file_version <= 0:
        raise FootprintPrimaryFieldCapabilityError("custom property classification requires a positive file version")
    return not (name in _STANDARD or name == "ki_fp_filters" or (file_version < 20230620 and name in _LEGACY_SYSTEM))


@public_api
def resolve_standalone_footprint_parameters(footprint):
    """Return exact custom values using the acquired standalone source version.

    Standard field/system names never become user attributes. KiCad reuses an
    existing exact field name, so its last source declaration supplies the
    current value. Empty values, case and surrounding spaces remain unchanged.
    No board occurrence is accepted or converted into library-owned data.
    """
    if not isinstance(footprint, KiCadFootprint):
        raise TypeError("footprint parameters require a standalone KiCadFootprint")
    order = footprint_text_source_order(footprint)  # Source integrity and order, not DTO defaults.
    if not footprint.properties:
        return {}
    candidates = [(family, index) for family, index in order if family == "property"
                  and footprint.properties[index].name not in _STANDARD
                  and footprint.properties[index].name != "ki_fp_filters"]
    if not candidates:
        return {}  # These exact exclusions do not depend on source version.
    snapshot = getattr(footprint, "_primary_read_snapshot", None)
    if snapshot is None or snapshot[1] is None or snapshot[1] <= 0:
        raise FootprintPrimaryFieldCapabilityError(
            "standalone custom property classification requires an acquired positive file version"
        )
    version = snapshot[1]
    values = {}
    for _, index in candidates:
        prop = footprint.properties[index]
        name = prop.name
        if not is_standalone_footprint_custom_property(name, file_version=version):
            continue
        values[name] = prop.value
    return values
