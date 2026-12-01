"""Optional realization acquisition must not lose the authored source owner."""

import pytest
from kicad_monkey.kicad_base import find_element
from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_primitives import RenderCache


@pytest.mark.parametrize("cache", [
    '(render_cache)', '(render_cache "X")', '(render_cache "X" bad)',
    '(render_cache "X" nan)', '(render_cache "X" 0 (polygon (pts (xy 0 bad))))',
    '(render_cache "X" 0 (polygon (pts (xy 0 0) (xy 1 0) (xy 0 1) (xy 3))))',
    '(render_cache "X" 0 (polygon (pts (xy 0 inf))))',
])
@pytest.mark.parametrize("kind", ["fp_text", "property"])
def test_present_invalid_cache_retains_source_owner_and_roundtrip(cache, kind):
    header = 'fp_text user "X"' if kind == "fp_text" else 'property "Reference" "X"'
    source = KiCadFootprint.from_string(f'''(footprint "cache" (layer "F.Cu")
      ({header} (at 1 2) (layer "F.SilkS" knockout)
        (effects (font (size 1 1))) {cache}))''')
    owner = source.fp_texts[0] if kind == "fp_text" else source.properties[0]
    assert (owner.at_x, owner.at_y, owner.layer, owner.knockout) == (1, 2, "F.SilkS", True)
    assert owner.render_cache is None and owner.render_cache_error
    assert find_element(owner.to_sexp(), "render_cache") == find_element(owner._raw_sexp, "render_cache")
    with pytest.raises((ValueError, TypeError, OverflowError)):
        RenderCache.from_sexp(owner._raw_sexp)


def test_absent_and_present_empty_cache_are_distinct():
    source = KiCadFootprint.from_string('''(footprint "cache" (layer "F.Cu")
      (fp_text user "X" (at 0 0) (layer "F.SilkS"))
      (fp_text user "X" (at 0 0) (layer "F.SilkS") (render_cache "X" 0)))''')
    absent, empty = source.fp_texts
    assert absent.render_cache is None and absent.render_cache_error is None
    assert empty.render_cache is not None and empty.render_cache_error is None
    assert empty.render_cache.polygons == []


@pytest.mark.parametrize("cache", [
    '(render_cache "X" bad)', '(render_cache "X")', '(render_cache "X" 0 (junk))',
])
def test_malformed_footprint_request_never_turns_into_generated_cache(monkeypatch, cache):
    from kicad_monkey.kicad_render_cache import (
        RenderCacheResolver,
        RenderCacheSource,
        render_cache_request_for_footprint_text,
    )
    source = KiCadFootprint.from_string(f'''(footprint "cache" (layer "F.Cu")
      (fp_text user "X" (at 0 0) (layer "F.SilkS")
        (effects (font (face "NoInstalledFont") (size 1 1))) {cache}))''')
    request = render_cache_request_for_footprint_text(source.fp_texts[0], source, include_text_params=True)
    assert request.render_cache_error and request.text_params is not None
    resolver = RenderCacheResolver()
    def unexpected_generation(_request):
        raise AssertionError("malformed authored cache must not invoke generation")
    monkeypatch.setattr(resolver, "generate_cache", unexpected_generation)
    for result in [resolver.ensure_cache(request), RenderCacheResolver().generate_cache(request)]:
        assert result.source is RenderCacheSource.INVALID_EXISTING_CACHE
        assert result.validation.reasons == ["malformed_source_cache"]
        assert result.cache is None and not result.usable


@pytest.mark.parametrize("expression,expected", [("%R", "U2"), ("%V", "V2"), ("${REFERENCE}", "U2"), ("${VALUE}", "V2")])
def test_whole_field_alias_plot_and_existing_cache_request_agree_without_source_rewrite(expression, expected):
    from kicad_monkey.kicad_footprint_to_ir import fp_text_to_op
    from kicad_monkey.kicad_render_cache import (
        RenderCacheResolver,
        RenderCacheSource,
        render_cache_request_for_footprint_text,
    )
    from kicad_monkey.kicad_text_variables import footprint_text_variables
    source = KiCadFootprint.from_string(f'''(footprint "alias" (layer "F.Cu")
      (property "Reference" "U2") (property "Value" "V2")
      (fp_text user "{expression}" (at 0 0) (layer "F.SilkS")
        (effects (font (face "NoInstalledFont") (size 1 1)))
        (render_cache "{expected}" 0 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))))''')
    owner = source.fp_texts[0]
    op = fp_text_to_op(owner, variables=footprint_text_variables(source))
    request = render_cache_request_for_footprint_text(owner, source, include_text_params=True)
    assert op.payload["text"] == request.text == expected
    result = RenderCacheResolver().ensure_cache(request)
    assert result.usable and result.source is RenderCacheSource.EXISTING_FILE_CACHE
    assert owner.text == expression and owner.render_cache.text == expected
    assert owner.to_sexp()[2] == expression
