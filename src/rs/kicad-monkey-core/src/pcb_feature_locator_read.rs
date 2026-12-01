//! Read each acquired native family once, retaining actual Source owner indices.
use super::*;

pub(super) fn owners(
    view: &PcbView<'_>,
    requested: &BTreeSet<&str>,
) -> Result<BTreeMap<String, Vec<PcbLocatedFootprint>>, Error> {
    let transforms = view
        .footprint_transforms()
        .map(|value| value.map(|row| (row.footprint_index, row)))
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let mut result = BTreeMap::<String, Vec<PcbLocatedFootprint>>::new();
    for (index, value) in view.footprints().enumerate() {
        let footprint = value?;
        let primary = view.effective_footprint_primary_field(index, "Reference")?;
        let reference = primary.map_or_else(String::new, |field| field.value);
        if !requested.contains(reference.as_str()) {
            continue;
        }
        let transform = transforms
            .get(&index)
            .ok_or_else(|| error("located footprint has no acquired Source transform"))?;
        result
            .entry(reference.clone())
            .or_default()
            .push(PcbLocatedFootprint {
                footprint_index: index,
                effective_reference: reference,
                footprint,
                transform: transform.clone(),
                pads: None,
            });
    }
    Ok(result)
}

pub(super) fn graphics(
    view: &PcbView<'_>,
    selectors: &[PcbFootprintFeatureSelector],
) -> Result<BTreeMap<usize, Vec<Arc<PcbGraphic>>>, Error> {
    if !selectors
        .iter()
        .any(|row| matches!(row, PcbFootprintFeatureSelector::ProfileGraphic { .. }))
    {
        return Ok(BTreeMap::new());
    }
    let requested = selectors
        .iter()
        .filter_map(|row| {
            if let PcbFootprintFeatureSelector::ProfileGraphic { geometry_id, .. } = row {
                Some(geometry_id.as_str())
            } else {
                None
            }
        })
        .collect::<BTreeSet<_>>();
    let mut result = BTreeMap::<usize, Vec<Arc<PcbGraphic>>>::new();
    for value in view.footprint_graphics() {
        let row = value?;
        if row.graphic.layer.as_deref() == Some("Edge.Cuts")
            && row
                .graphic
                .uuid
                .as_deref()
                .is_some_and(|id| requested.contains(id))
        {
            result
                .entry(row.footprint_index)
                .or_default()
                .push(Arc::new(row.graphic));
        }
    }
    Ok(result)
}

pub(super) fn populate(
    view: &PcbView<'_>,
    selectors: &[PcbFootprintFeatureSelector],
    owners: &mut BTreeMap<usize, PcbLocatedFootprint>,
) -> Result<(), Error> {
    if !selectors
        .iter()
        .any(|row| matches!(row, PcbFootprintFeatureSelector::Footprint { .. }))
    {
        return Ok(());
    }
    let requested = selectors
        .iter()
        .filter_map(|row| {
            if let PcbFootprintFeatureSelector::Footprint { reference } = row {
                Some(reference.as_str())
            } else {
                None
            }
        })
        .collect::<BTreeSet<_>>();
    for owner in owners
        .values_mut()
        .filter(|owner| requested.contains(owner.effective_reference.as_str()))
    {
        owner.pads = Some(Vec::new());
    }
    for value in view.pads() {
        let pad = value?;
        if let Some(owner) = owners.get_mut(&pad.footprint_index)
            && let Some(pads) = &mut owner.pads
        {
            if pad.owner
                != (crate::pcb::PcbFootprintMemberOwner::EmbeddedFootprint {
                    footprint_index: owner.footprint_index,
                })
            {
                return Err(error("Source pad owner and footprint index disagree"));
            }
            pads.push(pad);
        }
    }
    Ok(())
}
