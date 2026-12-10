use super::*;

impl Validation {
    pub(super) fn groups(&mut self, board: &AuthoredPcb) -> Result<(), Error> {
        if board.groups.is_empty() {
            return Ok(());
        }
        let roots = root_identities(board);
        let mut groups = BTreeSet::new();
        for group in &board.groups {
            self.object()?;
            self.identity(&group.uuid, "group")?;
            self.text(&group.name)?;
            self.custom_properties(&group.custom_properties)?;
            if group.members.is_empty() {
                return Err(invalid("KiCad discards empty editor groups"));
            }
            if group.members.len() > self.limits.pcb_limits.max_members {
                return Err(limit());
            }
            groups.insert(group.uuid.to_ascii_lowercase());
        }
        // A group whose own UUID repeats, or that names a repeated UUID, is
        // written as given and reported. KiCad 10.0.8 resolves a group and
        // its members through the board's item cache (pcbnew/pcb_io/
        // kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp:1548-1565, 1629-1646),
        // which keeps only the last item cached with a UUID
        // (pcbnew/board.cpp:2050), and drops a member that resolves into a
        // footprint. Which items the group holds is ambiguous in the source
        // itself; one such group does not fail the board.
        let mut parents = BTreeMap::new();
        for group in &board.groups {
            let repeated_group = self.repeated_identity(&group.uuid);
            if repeated_group {
                self.group_warning(
                    "group",
                    &group.uuid,
                    format!(
                        "the group's KiCad UUID {:?} is repeated; it was written as given, but KiCad binds every group with that UUID to the last item loaded with it, which takes all their members; the source is already ambiguous",
                        group.uuid
                    ),
                );
            }
            let parent = group.uuid.to_ascii_lowercase();
            for member in &group.members {
                self.text(member)?;
                let repeated_member = self.repeated_identity(member);
                if repeated_member {
                    self.group_warning(
                        "group member",
                        member,
                        format!(
                            "group {:?} names the repeated KiCad UUID {member:?}; it was written as given, but KiCad binds the member to only the last item loaded with that UUID; the source is already ambiguous",
                            group.uuid
                        ),
                    );
                }
                let member = member.to_ascii_lowercase();
                if !roots.contains(&member) && !groups.contains(&member) {
                    return Err(invalid(
                        "group member must identify a board-root item or group",
                    ));
                }
                // A repeated UUID names several items, and groups sharing a
                // UUID are bound as one, so neither repeats one item.
                let previous = parents.insert(member, parent.clone());
                if previous.is_some_and(|previous| {
                    !repeated_member && !(repeated_group && previous == parent)
                }) {
                    return Err(invalid("an item may occur in only one group, once"));
                }
            }
        }
        reject_cycles(&groups, &parents)
    }

    fn group_warning(&mut self, kind: &str, uuid: &str, message: String) {
        self.warnings.push(PcbAuthoringWarning {
            code: PcbAuthoringWarningCode::GroupMembershipAmbiguous,
            object_kind: kind.to_owned(),
            uuid: Some(uuid.to_owned()),
            message,
        });
    }
}

fn root_identities(board: &AuthoredPcb) -> BTreeSet<String> {
    board
        .profile
        .iter()
        .chain(&board.graphics)
        .map(|v| &v.uuid)
        .chain(board.texts.iter().map(|v| &v.uuid))
        .chain(board.text_boxes.iter().map(|v| &v.uuid))
        .chain(board.footprints.iter().map(|v| &v.uuid))
        .chain(board.vias.iter().map(|v| &v.uuid))
        .chain(board.segments.iter().map(|v| &v.uuid))
        .chain(board.arcs.iter().map(|v| &v.uuid))
        .chain(board.zones.iter().map(|v| &v.uuid))
        .chain(board.rule_areas.iter().map(|v| &v.uuid))
        .chain(board.dimensions.iter().map(|v| &v.uuid))
        .map(|id| id.to_ascii_lowercase())
        .collect()
}

// Every item has at most one parent. Walk that forest without recursion and
// memoize completed paths, avoiding repeated walks of shared ancestry.
fn reject_cycles(
    groups: &BTreeSet<String>,
    parents: &BTreeMap<String, String>,
) -> Result<(), Error> {
    let mut done = BTreeSet::new();
    for group in groups {
        let mut path = BTreeSet::new();
        let mut current = group;
        while !done.contains(current) {
            if !path.insert(current) {
                return Err(invalid("editor group membership must not contain cycles"));
            }
            let Some(parent) = parents.get(current) else {
                break;
            };
            current = parent;
        }
        done.extend(path);
    }
    Ok(())
}
