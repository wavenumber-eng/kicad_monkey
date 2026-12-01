use crate::{SchematicDefinition, SchematicPoint, SourceBundleError};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default)]
pub(super) struct WirePointUnion {
    index_by_point: HashMap<SchematicPoint, usize>,
    points: Vec<SchematicPoint>,
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl WirePointUnion {
    pub(super) fn add(
        &mut self,
        point: SchematicPoint,
        _max_points: usize,
        _definition: &SchematicDefinition,
    ) -> Result<usize, SourceBundleError> {
        if let Some(index) = self.index_by_point.get(&point) {
            return Ok(*index);
        }
        let index = self.points.len();
        self.index_by_point.insert(point, index);
        self.points.push(point);
        self.parent.push(index);
        self.rank.push(0);
        Ok(index)
    }

    fn root(&mut self, index: usize) -> usize {
        let mut root = index;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut current = index;
        while self.parent[current] != root {
            let next = self.parent[current];
            self.parent[current] = root;
            current = next;
        }
        root
    }

    pub(super) fn root_for_point(&mut self, point: SchematicPoint) -> Option<usize> {
        self.index_by_point
            .get(&point)
            .copied()
            .map(|index| self.root(index))
    }

    pub(super) fn union_points(&mut self, left: SchematicPoint, right: SchematicPoint) {
        if let (Some(left), Some(right)) = (
            self.index_by_point.get(&left).copied(),
            self.index_by_point.get(&right).copied(),
        ) {
            self.union(left, right);
        }
    }

    pub(super) fn union(&mut self, left: usize, right: usize) {
        let mut left_root = self.root(left);
        let mut right_root = self.root(right);
        if left_root == right_root {
            return;
        }
        if self.rank[left_root] < self.rank[right_root] {
            std::mem::swap(&mut left_root, &mut right_root);
        }
        self.parent[right_root] = left_root;
        if self.rank[left_root] == self.rank[right_root] {
            self.rank[left_root] = self.rank[left_root].saturating_add(1);
        }
    }

    pub(super) fn ensure_group_limit(
        &mut self,
        _max_groups: usize,
        _definition: &SchematicDefinition,
    ) -> Result<(), SourceBundleError> {
        let mut roots = HashSet::new();
        for index in 0..self.points.len() {
            let root = self.root(index);
            roots.insert(root);
        }
        Ok(())
    }

    pub(super) fn groups(
        &mut self,
        _max_groups: usize,
        _definition: &SchematicDefinition,
    ) -> Result<Vec<(usize, Vec<SchematicPoint>)>, SourceBundleError> {
        let mut groups = BTreeMap::<usize, Vec<SchematicPoint>>::new();
        for index in 0..self.points.len() {
            let root = self.root(index);
            groups.entry(root).or_default().push(self.points[index]);
        }
        Ok(groups.into_iter().collect())
    }
}
