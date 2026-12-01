# Validated board profile acquisition

`board_profile_source_text(board)` returns the exact original file/string text
while the acquired Edge.Cuts membership, order, options, version and owning
footprint placement remain current. Unrelated nets, text and project values do
not affect this selected operation. It does not serialize a reconstructed board
or mutate the Source model.

Constructed boards raise `ProfileSourceAcquisitionRequiredError`; edited acquired
profile inputs raise `ValueError` instead of replaying stale Source. Deep copies
of unchanged acquired boards retain their acquisition capability. Source proof
and original text stay private to the Source object, outside canonical models.
