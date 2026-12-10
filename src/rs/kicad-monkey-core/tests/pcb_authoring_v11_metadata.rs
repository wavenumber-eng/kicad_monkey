//! KiCad 11 (`20261031`) metadata, constraints, linked placement, non-component pads,
//! custom properties, and net chains authoring tests (S4) + live 10.99 CLI oracle.

#[path = "support/source_authoring/fixtures.rs"]
mod fixtures;

use kicad_monkey_core::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

fn props(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn pt(x_mm: f64, y_mm: f64) -> AuthoredPoint {
    AuthoredPoint { x_mm, y_mm }
}

fn non_component_pad(uuid: &str) -> AuthoredPad {
    AuthoredPad {
        padstack: None,
        number: "FID1".into(),
        pin_function: None,
        pin_type: None,
        die_length_mm: None,
        kind: AuthoredPadKind::NonComponent,
        shape: AuthoredPadShape::Circle,
        at: pt(4.0, 0.0),
        angle_degrees: 0.0,
        size_x_mm: 1.0,
        size_y_mm: 1.0,
        drill: None,
        layers: vec!["F.Cu".into(), "F.Mask".into()],
        net: None,
        uuid: uuid.into(),
        solder_mask_margin_mm: None,
        solder_paste_margin_mm: None,
        solder_paste_margin_ratio: None,
        clearance_mm: None,
        thermal_bridge_width_mm: None,
        thermal_bridge_angle_degrees: None,
        thermal_gap_mm: None,
        zone_connect: None,
        zone_layer_connections: Vec::new(),
        remove_unused_layers: None,
        keep_end_layers: None,
        custom_properties: props(&[("pad_role", "fiducial")]),
    }
}

fn linked_rule_area(anchor_uuid: &str) -> AuthoredRuleArea {
    AuthoredRuleArea {
        layers: vec!["F.Cu".into()],
        locked: false,
        uuid: "00000000-0000-4000-8000-000000012040".into(),
        name: Some("LINKED_ROOM".into()),
        hatch: AuthoredZoneHatch::Edge,
        hatch_pitch_mm: 0.5,
        keepout: AuthoredKeepout {
            tracks: AuthoredRestriction::Allowed,
            vias: AuthoredRestriction::Allowed,
            pads: AuthoredRestriction::Allowed,
            copperpour: AuthoredRestriction::Allowed,
            footprints: AuthoredRestriction::Allowed,
        },
        placement: Some(AuthoredPlacementConstraint {
            enabled: true,
            source: AuthoredPlacementSource::SheetName("Power".into()),
            link: Some(AuthoredPlacementLink {
                uuid: "00000000-0000-4000-8000-000000012041".into(),
                placement: true,
                routing: true,
                connected_routing: false,
                other_items: true,
                group_items: false,
                locked_items: false,
                anchor: Some(anchor_uuid.into()),
            }),
        }),
        outlines: vec![AuthoredZonePolygon {
            points: vec![pt(5.0, 5.0), pt(25.0, 5.0), pt(25.0, 25.0), pt(5.0, 25.0)],
            arc_mids: Vec::new(),
        }],
        custom_properties: props(&[("room", "psu")]),
    }
}

fn v11_metadata_board() -> AuthoredPcb {
    let mut board = fixtures::authored_board();
    board.version = KICAD_SOURCE_VERSION_2026_10_31;
    board.nets.push(AuthoredNet {
        code: 2,
        name: "VCC".into(),
    });
    let pad1_uuid = board.footprints[0].footprint.pads[0].uuid.clone();
    let pad2_uuid = board.footprints[1].footprint.pads[0].uuid.clone();
    let fp0_uuid = board.footprints[0].uuid.clone();
    let fp0_line_uuid = board.footprints[0].footprint.graphics[0].uuid.clone();
    let seg_uuid = board.segments[0].uuid.clone();
    let arc_uuid = board.arcs[0].uuid.clone();

    let fp0 = &mut board.footprints[0].footprint;
    fp0.height_mm = Some(3.25);
    fp0.attributes.push("exclude_from_sim".into());
    fp0.custom_properties = props(&[("owner", "hw"), ("rev", "11")]);
    fp0.properties[0].custom_properties = props(&[("prop_tag", "ref")]);
    fp0.pads
        .push(non_component_pad("00000000-0000-4000-8000-000000012010"));
    fp0.constraints.push(AuthoredConstraint {
        kind: AuthoredConstraintType::FixedLength,
        uuid: "00000000-0000-4000-8000-000000012020".into(),
        members: vec![AuthoredConstraintMember {
            item_uuid: fp0_line_uuid,
            anchor: AuthoredConstraintAnchor::Whole,
        }],
        value: Some(2.0),
        driving: false,
        custom_properties: props(&[("fp_c", "yes")]),
    });

    board.segments[0].custom_properties = props(&[("imp", "50ohm")]);
    board.arcs[0].custom_properties = props(&[("arc_tag", "curved")]);
    board.groups[0].custom_properties = props(&[("grp_tag", "g1")]);
    board.rule_areas.push(linked_rule_area(&fp0_uuid));
    board.constraints.extend([
        AuthoredConstraint {
            kind: AuthoredConstraintType::Coincident,
            uuid: "00000000-0000-4000-8000-000000012030".into(),
            members: vec![
                AuthoredConstraintMember {
                    item_uuid: seg_uuid.clone(),
                    anchor: AuthoredConstraintAnchor::End,
                },
                AuthoredConstraintMember {
                    item_uuid: arc_uuid,
                    anchor: AuthoredConstraintAnchor::Start,
                },
            ],
            value: None,
            driving: true,
            custom_properties: props(&[("board_c", "join")]),
        },
        AuthoredConstraint {
            kind: AuthoredConstraintType::PointOnLine,
            uuid: "00000000-0000-4000-8000-000000012031".into(),
            members: vec![
                AuthoredConstraintMember {
                    item_uuid: board.profile[0].uuid.clone(),
                    anchor: AuthoredConstraintAnchor::Vertex(0),
                },
                AuthoredConstraintMember {
                    item_uuid: seg_uuid,
                    anchor: AuthoredConstraintAnchor::Whole,
                },
            ],
            value: None,
            driving: true,
            custom_properties: BTreeMap::new(),
        },
    ]);
    board.net_chains.push(AuthoredNetChain {
        name: "PWR_CHAIN".into(),
        members: vec!["GND".into(), "VCC".into()],
        terminal_pads: vec![pad1_uuid, pad2_uuid],
    });
    board
}

fn assert_s4_footprints_and_pads(view: &PcbView<'_>) {
    let fps: Vec<_> = view
        .footprints()
        .collect::<Result<Vec<_>, _>>()
        .expect("footprints");
    assert_eq!(fps[0].height, Some(3.25));
    assert!(fps[0].attributes.iter().any(|a| a == "exclude_from_sim"));
    assert_eq!(
        fps[0].custom_properties,
        props(&[("owner", "hw"), ("rev", "11")])
    );

    let pads: Vec<_> = view.pads().collect::<Result<Vec<_>, _>>().expect("pads");
    let fid = pads.iter().find(|p| p.number == "FID1").expect("fid pad");
    assert_eq!(fid.kind, "non_component");
    assert_eq!(fid.custom_properties, props(&[("pad_role", "fiducial")]));
}

fn assert_s4_constraints(view: &PcbView<'_>) {
    let board_constraints: Vec<_> = view
        .constraints()
        .collect::<Result<Vec<_>, _>>()
        .expect("board constraints");
    assert_eq!(board_constraints.len(), 2);
    assert_eq!(board_constraints[0].constraint_type, "coincident");
    assert!(board_constraints[0].driving);
    assert_eq!(
        board_constraints[0].custom_properties,
        props(&[("board_c", "join")])
    );
    assert_eq!(board_constraints[1].members[0].anchor, "vertex");
    assert_eq!(board_constraints[1].members[0].index, Some(0));

    let fp_constraints: Vec<_> = view
        .footprint_constraints()
        .collect::<Result<Vec<_>, _>>()
        .expect("fp constraints");
    assert_eq!(fp_constraints.len(), 1);
    assert_eq!(fp_constraints[0].constraint.constraint_type, "fixed_length");
    assert_eq!(fp_constraints[0].constraint.value, Some(2.0));
    assert!(!fp_constraints[0].constraint.driving);
    assert_eq!(
        fp_constraints[0].constraint.custom_properties,
        props(&[("fp_c", "yes")])
    );
}

fn assert_s4_links_and_chains(view: &PcbView<'_>) {
    let zones: Vec<_> = view.zones().collect::<Result<Vec<_>, _>>().expect("zones");
    let room = zones
        .iter()
        .find(|z| z.name.as_deref() == Some("LINKED_ROOM"))
        .expect("linked room");
    let link = room
        .placement
        .as_ref()
        .and_then(|p| p.link.as_ref())
        .expect("placement link");
    assert_eq!(link.uuid, "00000000-0000-4000-8000-000000012041");
    assert_eq!(link.placement, Some(true));
    assert_eq!(link.connected_routing, Some(false));
    assert!(link.anchor.is_some());
    assert_eq!(room.custom_properties, props(&[("room", "psu")]));

    let chains: Vec<_> = view
        .net_chains()
        .collect::<Result<Vec<_>, _>>()
        .expect("net chains");
    assert_eq!(chains.len(), 1);
    assert_eq!(chains[0].name, "PWR_CHAIN");
    assert_eq!(chains[0].members, vec!["GND", "VCC"]);
    assert_eq!(chains[0].terminal_pads.len(), 2);
}

#[test]
fn v11_metadata_constraints_links_and_net_chains_round_trip() {
    let doc = v11_metadata_board()
        .to_document(PcbAuthoringLimits::default())
        .expect("v11 S4 board");
    let view = doc.view().expect("v11 S4 view");
    assert_s4_footprints_and_pads(&view);
    assert_s4_constraints(&view);
    assert_s4_links_and_chains(&view);

    let segments: Vec<_> = view
        .segments()
        .collect::<Result<Vec<_>, _>>()
        .expect("segments");
    assert_eq!(segments[0].custom_properties, props(&[("imp", "50ohm")]));

    // Standalone footprint round-trip with height, exclude_from_sim, non_component, constraint, custom_property.
    let mut fp = v11_metadata_board().footprints.remove(0).footprint;
    fp.name = "V11_Meta_Fp".into();
    for pad in &mut fp.pads {
        pad.net = None;
        pad.pin_function = None;
        pad.pin_type = None;
    }
    let mut standalone = AuthoredStandaloneFootprint::with_version(
        fp.name.clone(),
        "F.Cu",
        KICAD_SOURCE_VERSION_2026_10_31,
    );
    standalone.footprint = fp;
    let fp_doc = standalone
        .to_document(PcbAuthoringLimits::default())
        .expect("v11 standalone fp");
    let fp_view = fp_doc.view().expect("fp view");
    let meta = fp_view.metadata().expect("fp meta");
    assert_eq!(meta.height, Some(3.25));
    assert!(meta.attributes.iter().any(|a| a == "exclude_from_sim"));
    assert_eq!(fp_view.constraint_count(), 1);
}

#[test]
fn v11_metadata_and_connectivity_rejected_on_v9_and_v10_targets() {
    let limits = PcbAuthoringLimits::default();
    for version in [
        KICAD_SOURCE_VERSION_2024_12_29,
        KICAD_SOURCE_VERSION_2026_02_06,
    ] {
        let mut h = fixtures::authored_board();
        h.version = version;
        h.footprints[0].footprint.height_mm = Some(2.0);
        assert!(h.canonical_text(limits).is_err());

        let mut sim = fixtures::authored_board();
        sim.version = version;
        sim.footprints[0]
            .footprint
            .attributes
            .push("exclude_from_sim".into());
        assert!(sim.canonical_text(limits).is_err());

        let mut cp = fixtures::authored_board();
        cp.version = version;
        cp.segments[0].custom_properties = props(&[("k", "v")]);
        assert!(cp.canonical_text(limits).is_err());

        let mut nc = fixtures::authored_board();
        nc.version = version;
        nc.footprints[0]
            .footprint
            .pads
            .push(non_component_pad("00000000-0000-4000-8000-000000012901"));
        assert!(nc.canonical_text(limits).is_err());

        let mut chains = fixtures::authored_board();
        chains.version = version;
        chains.net_chains.push(AuthoredNetChain {
            name: "C1".into(),
            members: vec!["GND".into()],
            terminal_pads: Vec::new(),
        });
        assert!(chains.canonical_text(limits).is_err());

        let mut linked = fixtures::authored_board();
        linked.version = version;
        let anchor = linked.footprints[0].uuid.clone();
        linked.rule_areas.push(linked_rule_area(&anchor));
        assert!(linked.canonical_text(limits).is_err());
    }
}

#[test]
fn v11_metadata_validation_rejects_malformed_values() {
    let limits = PcbAuthoringLimits::default();

    let mut bad_pad = v11_metadata_board();
    let mut drilled = non_component_pad("00000000-0000-4000-8000-000000012910");
    drilled.drill = Some(AuthoredDrill {
        width_mm: 0.5,
        height_mm: None,
        offset: pt(0.0, 0.0),
    });
    bad_pad.footprints[0].footprint.pads.push(drilled);
    assert!(bad_pad.canonical_text(limits).is_err());

    let mut empty_members = v11_metadata_board();
    empty_members.constraints[0].members.clear();
    assert!(empty_members.canonical_text(limits).is_err());

    let mut neg_vertex = v11_metadata_board();
    neg_vertex.constraints[1].members[0].anchor = AuthoredConstraintAnchor::Vertex(-1);
    assert!(neg_vertex.canonical_text(limits).is_err());

    let mut empty_key = v11_metadata_board();
    empty_key.segments[0].custom_properties = props(&[("", "bad")]);
    assert!(empty_key.canonical_text(limits).is_err());

    let mut three_pads = v11_metadata_board();
    three_pads.net_chains[0]
        .terminal_pads
        .push("00000000-0000-4000-8000-000000012911".into());
    assert!(three_pads.canonical_text(limits).is_err());

    let mut unnamed_chain = v11_metadata_board();
    unnamed_chain.net_chains[0].name.clear();
    unnamed_chain.net_chains[0].terminal_pads.clear();
    assert!(unnamed_chain.canonical_text(limits).is_err());

    let mut unknown_net = v11_metadata_board();
    unknown_net.net_chains[0].members.push("NO_SUCH_NET".into());
    assert!(unknown_net.canonical_text(limits).is_err());

    let mut nil_link = v11_metadata_board();
    nil_link.rule_areas[0]
        .placement
        .as_mut()
        .unwrap()
        .link
        .as_mut()
        .unwrap()
        .uuid = "00000000-0000-0000-0000-000000000000".into();
    assert!(nil_link.canonical_text(limits).is_err());
}

#[test]
fn v11_full_metadata_board_and_footprint_qualify_with_live_kicad_1099_cli() {
    let cli = PathBuf::from(r"C:\Program Files\KiCad\10.99\bin\kicad-cli.exe");
    if !cli.exists() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("km_v11_s4_qual_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let text = v11_metadata_board()
        .canonical_text(PcbAuthoringLimits::default())
        .expect("v11 S4 canonical text");
    let pcb_path = dir.join("authored_v11_s4.kicad_pcb");
    std::fs::write(&pcb_path, &text).expect("write v11 pcb");

    let svg_path = dir.join("authored_v11_s4.svg");
    let svg_out = Command::new(&cli)
        .args([
            "pcb",
            "export",
            "svg",
            "--layers",
            "F.Cu,B.Cu,F.SilkS,Edge.Cuts",
            "--output",
        ])
        .arg(&svg_path)
        .arg(&pcb_path)
        .output()
        .expect("run kicad-cli 10.99 pcb export svg");
    assert!(
        svg_out.status.success(),
        "kicad-cli 10.99 svg failed: {}",
        String::from_utf8_lossy(&svg_out.stderr)
    );
    assert!(
        std::fs::read_to_string(&svg_path)
            .expect("read svg")
            .contains("<svg")
    );

    let drc_path = dir.join("drc.json");
    let drc_out = Command::new(&cli)
        .args(["pcb", "drc", "--format", "json", "--output"])
        .arg(&drc_path)
        .arg(&pcb_path)
        .output()
        .expect("run kicad-cli 10.99 pcb drc");
    assert!(
        drc_out.status.success(),
        "kicad-cli 10.99 drc failed: {}",
        String::from_utf8_lossy(&drc_out.stderr)
    );
    assert!(
        std::fs::read_to_string(&drc_path)
            .expect("read drc")
            .contains("\"kicad_version\"")
    );

    let gerber_dir = dir.join("gerbers");
    std::fs::create_dir_all(&gerber_dir).expect("gerber dir");
    let gerber_out = Command::new(&cli)
        .args([
            "pcb",
            "export",
            "gerbers",
            "--layers",
            "F.Cu,Edge.Cuts",
            "--output",
        ])
        .arg(&gerber_dir)
        .arg(&pcb_path)
        .output()
        .expect("run kicad-cli 10.99 gerbers");
    assert!(
        gerber_out.status.success(),
        "kicad-cli 10.99 gerbers failed: {}",
        String::from_utf8_lossy(&gerber_out.stderr)
    );

    qualify_v11_standalone_fp(&cli, &dir);
    let _ = std::fs::remove_dir_all(&dir);
}

fn qualify_v11_standalone_fp(cli: &PathBuf, dir: &std::path::Path) {
    let mut fp = v11_metadata_board().footprints.remove(0).footprint;
    fp.name = "V11_Meta_Fp".into();
    for pad in &mut fp.pads {
        pad.net = None;
        pad.pin_function = None;
        pad.pin_type = None;
    }
    let mut standalone = AuthoredStandaloneFootprint::with_version(
        fp.name.clone(),
        "F.Cu",
        KICAD_SOURCE_VERSION_2026_10_31,
    );
    standalone.footprint = fp;
    let fp_dir = dir.join("v11_meta.pretty");
    let fp_svg_dir = dir.join("fp_svg");
    std::fs::create_dir_all(&fp_dir).expect("fp dir");
    std::fs::create_dir_all(&fp_svg_dir).expect("fp svg dir");
    std::fs::write(
        fp_dir.join("V11_Meta_Fp.kicad_mod"),
        standalone
            .canonical_text(PcbAuthoringLimits::default())
            .expect("v11 standalone fp"),
    )
    .expect("write fp");
    let fp_out = Command::new(cli)
        .args(["fp", "export", "svg", "--output"])
        .arg(&fp_svg_dir)
        .arg(&fp_dir)
        .output()
        .expect("run kicad-cli 10.99 fp export svg");
    assert!(
        fp_out.status.success(),
        "kicad-cli 10.99 fp export svg failed: {}",
        String::from_utf8_lossy(&fp_out.stderr)
    );
}
