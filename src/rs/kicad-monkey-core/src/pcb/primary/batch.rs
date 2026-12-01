//! Invocation-local primary acquisition; no Source view or persistent cache is retained.

use super::*;

/// Independent graphical results in Reference, Value, Description order.
/// Only the existing unpositioned build-capability errors are eligible for
/// drawing recovery; source errors and resource limits must remain fatal.
pub type PcbFootprintPrimaryFieldResults =
    [(&'static str, Result<Option<PcbFootprintProperty>, Error>); 3];

/// One footprint's strict effective scalars and independently fallible drawings.
/// This is an operation result over existing Source records, not a saved carrier.
#[derive(Debug)]
pub struct PcbFootprintPrimaryBatch {
    version: i64,
    values: BTreeMap<String, String>,
    fields: PcbFootprintPrimaryFieldResults,
}

impl PcbFootprintPrimaryBatch {
    /// Source file version acquired with the same reader limits as the fields.
    pub fn version(&self) -> i64 {
        self.version
    }

    /// Strict effective values, distinguishing missing slots from present blanks.
    pub fn values(&self) -> &BTreeMap<String, String> {
        &self.values
    }

    /// Consume the scalar map and independent ordered field results.
    pub fn into_parts(self) -> (BTreeMap<String, String>, PcbFootprintPrimaryFieldResults) {
        (self.values, self.fields)
    }
}

impl PcbView<'_> {
    /// Acquire ordered primary history once, then reduce each graphical slot
    /// independently with the existing reducer. Acquisition validates all
    /// primary leaves before any drawing capability error can be recovered.
    /// Original declarations, reader limits and singular operations are unchanged.
    pub fn effective_footprint_primary_batch(
        &self,
        footprint_index: usize,
    ) -> Result<PcbFootprintPrimaryBatch, Error> {
        let (properties, texts) = event_indices(self, footprint_index)?;
        let version = self.metadata()?.version;
        let events = events_from_indexed(self.source, properties, texts, version, self.limits)?;
        let footprint =
            footprint_from_span(self.source, &self.footprints[footprint_index], self.limits)?;
        let mut values = BTreeMap::new();
        let mut histories: [Vec<Event>; 3] = std::array::from_fn(|_| Vec::new());
        for event in events {
            let index = PRIMARY
                .iter()
                .position(|name| *name == event.row.name)
                .expect("acquired primary events have an existing standard role");
            values.insert(event.row.name.clone(), event.row.value.clone());
            histories[index].push(event);
        }
        let fields = std::array::from_fn(|index| {
            let name = PRIMARY[index];
            (
                name,
                reduce(
                    self.source,
                    std::mem::take(&mut histories[index]),
                    &footprint,
                    Some(version),
                    name,
                    self.limits,
                ),
            )
        });
        Ok(PcbFootprintPrimaryBatch {
            version,
            values,
            fields,
        })
    }
}
