//! Explicit-input retained page-plot inventory; no platform/font discovery.

use cad_text_realization::ShapingInput;
use kicad_monkey_core::{
    KiCadContactSource, KiCadPagePlotOptions, KiCadPageSource, KiCadSchematicCompilation,
    PLOTTER_TEXT_MAX_ERROR, PlotterTextCacheResources, PlotterTextFont, SourceBundle,
    schematic_plot_document_json,
};
use sha2::{Digest, Sha256};
use std::error::Error;
use std::path::PathBuf;

struct FontInput {
    face: String,
    bold: bool,
    italic: bool,
    bytes: Vec<u8>,
    shaping: ShapingInput,
}

#[allow(
    clippy::too_many_lines,
    reason = "standalone example binary parses CLI flags and renders retained pages in main"
)]
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let manifest_path = args.next().ok_or("usage: inventory_retained_page_plot MANIFEST.json SOURCE_SLOT_0 ... [--font FACE FONT.ttf] [--font-bold FACE FONT.ttf] [--font-italic FACE FONT.ttf] [--font-bold-italic FACE FONT.ttf] [--out DIRECTORY]")?;
    let manifest = serde_json::from_slice(&std::fs::read(manifest_path)?)?;
    let mut buffers = Vec::new();
    let mut fonts = Vec::new();
    let mut output = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => {
                output = Some(PathBuf::from(
                    args.next().ok_or("--out requires a directory")?,
                ))
            }
            "--font" | "--font-bold" | "--font-italic" | "--font-bold-italic" => {
                let face = args.next().ok_or("font option requires FACE FONT.ttf")?;
                let path = args.next().ok_or("font option requires FONT.ttf")?;
                fonts.push(font(
                    face,
                    arg.contains("bold"),
                    arg.contains("italic"),
                    std::fs::read(path)?,
                    fonts.len(),
                )?);
            }
            _ if arg.starts_with("--") => return Err(format!("unknown option {arg}").into()),
            _ => buffers.push(std::fs::read(arg)?),
        }
    }
    fonts.sort_by(|left, right| {
        (&left.face, left.bold, left.italic).cmp(&(&right.face, right.bold, right.italic))
    });
    let font_views = fonts
        .iter()
        .map(|font| PlotterTextFont {
            face: &font.face,
            bold: font.bold,
            italic: font.italic,
            font_bytes: &font.bytes,
            shaping: font.shaping.clone(),
            fake_bold: false,
            fake_italic: false,
        })
        .collect::<Vec<_>>();
    let resources = PlotterTextCacheResources {
        fonts: &font_views,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let bundle = SourceBundle::from_manifest(manifest, buffers)?;
    let owner = KiCadSchematicCompilation::build(bundle)?;
    if let Some(path) = &output {
        std::fs::create_dir_all(path)?;
    }
    for occurrence in owner.index().occurrences() {
        let page = owner.page_plot(
            occurrence.index,
            KiCadPagePlotOptions {
                text_resources: (!font_views.is_empty()).then_some(&resources),
                ..Default::default()
            },
        )?;
        println!(
            "{} {} {:?}: {} records; {} source bindings; {} coverage issues",
            occurrence.index,
            occurrence.occurrence_address,
            page.source_path(),
            page.document().records.len(),
            page.source_bindings().len(),
            page.issues().len()
        );
        for binding in page.source_bindings() {
            if let KiCadPageSource::Contact(KiCadContactSource::NamingField { field, .. }) =
                &binding.source
            {
                let source = owner.naming_field(field)?;
                if source.raw_value == "BLUE" {
                    println!(
                        "  BLUE source {:?} UUID {:?} record {} block {:?}",
                        field, source.object_uuid, binding.record_index, binding.block
                    );
                }
            }
        }
        if let Some(path) = &output {
            let json = schematic_plot_document_json(page.document())?;
            let destination = std::fs::File::create(
                path.join(format!("page_{:04}.plotter.json", occurrence.index)),
            )?;
            serde_json::to_writer_pretty(destination, &json)?;
            std::fs::write(
                path.join(format!("page_{:04}.sources.txt", occurrence.index)),
                format!(
                    "occurrence {}\nsource {:?}\n{:#?}\nissues {:#?}\n",
                    occurrence.occurrence_address,
                    page.source_path(),
                    page.source_bindings(),
                    page.issues()
                ),
            )?;
        }
    }
    Ok(())
}

fn font(
    face: String,
    bold: bool,
    italic: bool,
    bytes: Vec<u8>,
    index: usize,
) -> Result<FontInput, Box<dyn Error>> {
    // Explicit, ordinary Latin shaping context for this example. The renderer
    // replaces only text; the selected buffer digest/style remain exact.
    let shaping = serde_json::from_value(serde_json::json!({
        "font_id":format!("inventory_font_{index}"), "font_sha256":Sha256::digest(&bytes).iter().map(|byte|format!("{byte:02x}")).collect::<String>(),
        "face_index":0,"variations":[],"text":"","text_index_unit":"utf8_byte_offset",
        "scale_x":1000,"scale_y":1000,"direction":"left_to_right","script":"Latn","language":"en","features":[],
        "buffer_properties":{"cluster_level":"monotone_graphemes","beginning_of_text":true,"end_of_text":true,
            "default_ignorables":"normal","do_not_insert_dotted_circle":false,"produce_unsafe_to_concat":false,"produce_safe_to_insert_tatweel":false}
    }))?;
    Ok(FontInput {
        face,
        bold,
        italic,
        bytes,
        shaping,
    })
}
