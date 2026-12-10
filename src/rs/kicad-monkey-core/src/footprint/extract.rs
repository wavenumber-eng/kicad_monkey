//! Standalone footprint extraction for bare `.kicad_mod` and KiCad v11 `kicad_footprint_lib` files.

use std::collections::BTreeSet;

use super::*;
use crate::sexpr::ErrorKind;

/// Extract one named footprint as a standalone `.kicad_mod` document.
///
/// Accepts both bare `(footprint ...)` / legacy `(module ...)` files and KiCad v11
/// `(kicad_footprint_lib ...)` multi-footprint library files.
pub fn extract_standalone_footprint(
    source: &str,
    footprint_name: &str,
    max_output_bytes: usize,
) -> Result<String, Error> {
    let roots = scan_form_spans(
        source,
        &Selector {
            min_depth: Some(0),
            max_depth: Some(0),
            ..Selector::default()
        },
    )?;
    let [outer]: [FormSpan; 1] = roots.try_into().map_err(|_| {
        source_error(
            "Expected exactly one top-level footprint or library form",
            Position::START,
        )
    })?;
    match outer.head.as_deref() {
        Some("footprint" | "module") => {
            let declared = source_footprint_name(source)?;
            if declared != footprint_name {
                return Err(source_error("Footprint was not found", outer.start));
            }
            if source.len() > max_output_bytes {
                return Err(Error::build(
                    ErrorKind::ResourceLimit,
                    "Extracted footprint exceeds max_output_bytes",
                ));
            }
            Ok(source.to_owned())
        }
        Some("kicad_footprint_lib") => {
            extract_from_footprint_lib(source, &outer, footprint_name, max_output_bytes)
        }
        _ => Err(source_error(
            "Expected a footprint, module, or kicad_footprint_lib root",
            outer.start,
        )),
    }
}

fn extract_from_footprint_lib(
    source: &str,
    outer: &FormSpan,
    footprint_name: &str,
    max_output_bytes: usize,
) -> Result<String, Error> {
    let fps = scan_form_spans(
        source,
        &Selector {
            paths: Some(BTreeSet::from([
                vec!["kicad_footprint_lib".to_owned(), "footprint".to_owned()],
                vec!["kicad_footprint_lib".to_owned(), "module".to_owned()],
            ])),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
    let mut matched: Option<&FormSpan> = None;
    for fp in &fps {
        let text = fp.text(source)?;
        let declared = source_footprint_name(text)?;
        if declared == footprint_name {
            if matched.is_some() {
                return Err(source_error("Footprint name is ambiguous", fp.start));
            }
            matched = Some(fp);
        }
    }
    let target = matched.ok_or_else(|| source_error("Footprint was not found", outer.start))?;
    let fp_text = target.text(source)?;
    let output = ensure_footprint_header(source, fp_text)?;
    if output.len() > max_output_bytes {
        return Err(Error::build(
            ErrorKind::ResourceLimit,
            "Extracted footprint exceeds max_output_bytes",
        ));
    }
    Ok(output)
}

fn ensure_footprint_header(lib_source: &str, fp_text: &str) -> Result<String, Error> {
    let fp_meta = scan_form_spans(
        fp_text,
        &Selector {
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
    let has_version = fp_meta.iter().any(|s| s.head.as_deref() == Some("version"));
    let has_generator = fp_meta
        .iter()
        .any(|s| s.head.as_deref() == Some("generator"));
    if has_version && has_generator {
        return Ok(fp_text.to_owned());
    }
    let lib_meta = scan_form_spans(
        lib_source,
        &Selector {
            paths: Some(BTreeSet::from([
                vec!["kicad_footprint_lib".to_owned(), "version".to_owned()],
                vec!["kicad_footprint_lib".to_owned(), "generator".to_owned()],
            ])),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
    let mut inject = String::new();
    if !has_version {
        let ver = lib_meta
            .iter()
            .find(|s| s.head.as_deref() == Some("version"))
            .and_then(|s| s.text(lib_source).ok())
            .unwrap_or("(version 20241229)");
        inject.push_str("\n  ");
        inject.push_str(ver);
    }
    if !has_generator {
        let gen_form = lib_meta
            .iter()
            .find(|s| s.head.as_deref() == Some("generator"))
            .and_then(|s| s.text(lib_source).ok())
            .unwrap_or("(generator \"kicad_monkey\")");
        inject.push_str("\n  ");
        inject.push_str(gen_form);
    }
    let (_, name_token) = source_footprint_header(fp_text)?;
    let insert_at = name_token.position.offset + name_token.lexeme.len();
    let mut out = String::with_capacity(fp_text.len() + inject.len());
    out.push_str(&fp_text[..insert_at]);
    out.push_str(&inject);
    out.push_str(&fp_text[insert_at..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_bare_and_v11_library_footprints() {
        let bare = r#"(footprint "R_0603" (version 20241229) (generator "pcbnew") (layer "F.Cu"))"#;
        let out = extract_standalone_footprint(bare, "R_0603", 1024 * 1024).unwrap();
        assert_eq!(out, bare);
        assert!(extract_standalone_footprint(bare, "Missing", 1024 * 1024).is_err());

        let v11 = r#"(kicad_footprint_lib
          (version 20261031)
          (generator "pcbnew")
          (footprint "FP_A" (layer "F.Cu") (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu")))
          (footprint "FP_B" (layer "F.Cu") (pad "1" smd rect (at 0 0) (size 2 1) (layers "F.Cu")))
        )"#;
        let fp_b = extract_standalone_footprint(v11, "FP_B", 1024 * 1024).unwrap();
        assert!(fp_b.contains("(version 20261031)"));
        assert!(fp_b.contains("(generator \"pcbnew\")"));
        assert_eq!(source_footprint_name(&fp_b).unwrap(), "FP_B");
        let parsed = FootprintView::parse(&fp_b, FootprintLimits::default()).unwrap();
        assert_eq!(parsed.name().unwrap(), "FP_B");
        assert_eq!(parsed.pad_count(), 1);
    }
}
