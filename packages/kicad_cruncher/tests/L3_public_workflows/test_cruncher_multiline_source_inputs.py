"""Public Source inputs survive the Cruncher consumer boundary unchanged."""

import copy

from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_graphic_source import graphic_source_options
from kicad_monkey.kicad_pcb_to_ir import gr_text_to_op


def test_actual_pcb_multiline_literal_style_and_placement_reach_public_text_operation():
    board = KiCadPcb.from_string('''(kicad_pcb (version 20260101)
      (gr_text "W\\tM\\nA\\n" (at 2 3 150) (layer "B.SilkS")
        (effects (font (size 1.2 1.5) (thickness .18) bold italic)
          (justify right bottom mirror))))''')
    before = copy.deepcopy(board.__dict__)
    text = board.gr_texts[0]
    operation = gr_text_to_op(text, board=board)
    assert operation.payload["text"] == "W\tM\nA\n"
    assert tuple(operation.payload[key] for key in ("x", "y", "orient_deg")) == (
        2_000_000, 3_000_000, 150,
    )
    # Source font size is authored in height/width order.
    assert tuple(operation.payload[key] for key in (
        "size_x_nm", "size_y_nm", "pen_width_nm",
    )) == (1_500_000, 1_200_000, 180_000)
    assert operation.payload["mirror"] and operation.payload["bold"] and operation.payload["italic"]
    assert not graphic_source_options(text).extra_declarations
    assert board.__dict__ == before


def test_unknown_nested_font_option_is_retained_by_public_source_acquisition():
    board = KiCadPcb.from_string('''(kicad_pcb (version 20260101)
      (gr_text "A\\nB" (at 1 2) (layer "F.SilkS")
        (effects (font (size 1 1) (future 1)))))''')
    assert graphic_source_options(board.gr_texts[0]).extra_declarations == ("effects.font.future",)
    assert board.gr_texts[0].text == "A\nB"
