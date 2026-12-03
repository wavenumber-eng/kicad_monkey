//! Dependency-aware PCB family selection.

/// One independently requestable native PCB model family.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum PcbFamily {
    Layers,
    Setup,
    Nets,
    Properties,
    Footprints,
    FootprintProperties,
    FootprintGraphics,
    FootprintTexts,
    FootprintTextBoxes,
    Pads,
    Models,
    Segments,
    Vias,
    Zones,
    Arcs,
    Graphics,
    Dimensions,
    Groups,
    GeneratedItems,
    EmbeddedFiles,
    Variants,
    Images,
    Barcodes,
    Tables,
    Holes,
    FootprintTransforms,
    Profile,
    /// Embedded resource declarations owned by board footprints.
    FootprintEmbeddedFiles,
    /// Zones and rule areas owned by board footprints.
    FootprintZones,
    /// Board-level net chains (`(net_chains (net_chain ...))`, KiCad v11 `20260512`).
    NetChains,
    /// Board-level live drill maps (`(drill_map ...)`, KiCad v11 `20260901`).
    DrillMaps,
    /// Board-level geometric constraints (`(constraint ...)`, KiCad v11 `20260624`).
    Constraints,
    /// Footprint-owned geometric constraints (`(constraint ...)`, KiCad v11 `20260624`).
    FootprintConstraints,
}

/// A compact, allocation-free set of requested PCB families.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PcbSelection(u64);

impl PcbSelection {
    const FAMILY_COUNT: u32 = PcbFamily::FootprintConstraints as u32 + 1;
    const ALL_MASK: u64 = (1u64 << Self::FAMILY_COUNT) - 1;

    pub const fn none() -> Self {
        Self(0)
    }

    pub const fn all() -> Self {
        Self(Self::ALL_MASK)
    }

    pub const fn only(family: PcbFamily) -> Self {
        Self(family_mask(family))
    }

    #[must_use]
    pub const fn with(self, family: PcbFamily) -> Self {
        Self(self.0 | family_mask(family))
    }

    pub const fn contains(self, family: PcbFamily) -> bool {
        self.0 & family_mask(family) != 0
    }

    pub(super) const fn dependencies(self) -> Self {
        let mut result = self;
        if self.intersects(Self::FOOTPRINT_DEPENDENTS) {
            result = result.with(PcbFamily::Footprints);
        }
        if self.contains(PcbFamily::Holes) {
            result = result.with(PcbFamily::Pads).with(PcbFamily::Vias);
        }
        if self.contains(PcbFamily::Profile) {
            result = result.with(PcbFamily::Graphics);
        }
        if self.intersects(Self::NET_DEPENDENTS) {
            result = result.with(PcbFamily::Nets);
        }
        result
    }

    const FOOTPRINT_DEPENDENTS: Self = Self(
        family_mask(PcbFamily::Pads)
            | family_mask(PcbFamily::Models)
            | family_mask(PcbFamily::FootprintProperties)
            | family_mask(PcbFamily::FootprintGraphics)
            | family_mask(PcbFamily::FootprintTexts)
            | family_mask(PcbFamily::FootprintTextBoxes)
            | family_mask(PcbFamily::Holes)
            | family_mask(PcbFamily::FootprintTransforms)
            | family_mask(PcbFamily::FootprintEmbeddedFiles)
            | family_mask(PcbFamily::FootprintZones)
            | family_mask(PcbFamily::FootprintConstraints)
            | family_mask(PcbFamily::Profile),
    );

    const NET_DEPENDENTS: Self = Self(
        family_mask(PcbFamily::Pads)
            | family_mask(PcbFamily::Segments)
            | family_mask(PcbFamily::Vias)
            | family_mask(PcbFamily::Zones)
            | family_mask(PcbFamily::FootprintZones)
            | family_mask(PcbFamily::Arcs)
            | family_mask(PcbFamily::NetChains),
    );

    const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl Default for PcbSelection {
    fn default() -> Self {
        Self::all()
    }
}

const fn family_mask(family: PcbFamily) -> u64 {
    1u64 << family as u32
}
