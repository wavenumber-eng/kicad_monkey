# KiCad Monkey `2026.10.5`

Development snapshot for 2026-10-05; no release publication is implied.

Malformed optional footprint text caches no longer abort native board plot
acquisition before downstream import can diagnose them. The authored operation
survives without replacement cache geometry; the source view retains its original
cache range. Existing strict typed cache acquisition rejects malformed headers,
numbers and unexpected children locally; resource-limit and unrelated source
failures remain errors. Valid siblings and their source caches survive.

Python footprint cache requests now carry their source reader's existing
`render_cache_error`. Both `ensure_cache` and explicit generation return an invalid
existing-cache result for that state without invoking installed-font generation.
Malformed-present is not absence. Valid/absent cache policies are unchanged.

This patch qualifies footprint `fp_text` recovery only, not every plot family,
whole-board importer parity, or a native host cutover.
