//! Diagram layout: automatic rank layout, unplaced-element placement and calculate layout.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde_json::Value;

use crate::model::{ResolvedElement, ResolvedLayout, ResolvedRelationship};

/// The layout settings stored on a view's `automaticLayout`.
#[derive(Debug, Clone)]
pub struct AutomaticLayoutSettings {
    pub rank_direction: String,
    pub rank_separation: f64,
    pub node_separation: f64,
    pub edge_separation: f64,
    pub vertices: bool,
}

impl Default for AutomaticLayoutSettings {
    fn default() -> Self {
        Self {
            rank_direction: "LeftRight".into(),
            rank_separation: 100.0,
            node_separation: 50.0,
            edge_separation: 50.0,
            vertices: true,
        }
    }
}

impl AutomaticLayoutSettings {
    pub fn from_value(value: Option<&Value>) -> Self {
        let mut settings = Self::default();
        let Some(object) = value.and_then(Value::as_object) else {
            return settings;
        };
        if let Some(direction) = object
            .get("rankDirection")
            .and_then(Value::as_str)
            .filter(|direction| !direction.trim().is_empty())
        {
            settings.rank_direction = direction.to_string();
        }
        if let Some(number) = object.get("rankSeparation").and_then(Value::as_f64) {
            settings.rank_separation = number.max(20.0);
        }
        if let Some(number) = object.get("nodeSeparation").and_then(Value::as_f64) {
            settings.node_separation = number.max(10.0);
        }
        if let Some(number) = object.get("edgeSeparation").and_then(Value::as_f64) {
            settings.edge_separation = number.max(10.0);
        }
        if let Some(vertices) = object.get("vertices").and_then(Value::as_bool) {
            settings.vertices = vertices;
        }
        settings
    }
}

/// Arranges elements according to their stored coordinates, or automatically
/// when every placement is still at the origin.
pub fn arrange(
    elements: &mut [ResolvedElement],
    relationships: &[ResolvedRelationship],
    settings: &AutomaticLayoutSettings,
) -> ResolvedLayout {
    if elements.is_empty() {
        return ResolvedLayout::Stored;
    }
    let at_origin: Vec<usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, element)| element.x.abs() < 0.001 && element.y.abs() < 0.001)
        .map(|(index, _)| index)
        .collect();
    if at_origin.len() == elements.len() {
        apply_positions(
            elements,
            &automatic_positions(elements, relationships, settings),
        );
        ResolvedLayout::Automatic
    } else if at_origin.is_empty() {
        ResolvedLayout::Stored
    } else {
        place_unplaced(elements, &at_origin, settings);
        ResolvedLayout::Unplaced
    }
}

/// Calculates a complete automatic layout, for edit mode's "Calculate layout".
pub fn calculate_positions(
    elements: &[ResolvedElement],
    relationships: &[ResolvedRelationship],
    settings: &AutomaticLayoutSettings,
) -> HashMap<String, (f64, f64)> {
    automatic_positions(elements, relationships, settings)
}

fn apply_positions(elements: &mut [ResolvedElement], positions: &HashMap<String, (f64, f64)>) {
    for element in elements {
        if let Some((x, y)) = positions.get(&element.id) {
            element.x = *x;
            element.y = *y;
        }
    }
}

fn automatic_positions(
    elements: &[ResolvedElement],
    relationships: &[ResolvedRelationship],
    settings: &AutomaticLayoutSettings,
) -> HashMap<String, (f64, f64)> {
    if elements.is_empty() {
        return HashMap::new();
    }
    let index: HashMap<&str, usize> = elements
        .iter()
        .enumerate()
        .map(|(index, element)| (element.id.as_str(), index))
        .collect();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for relationship in relationships {
        if let (Some(&source), Some(&target)) = (
            index.get(relationship.source_id.as_str()),
            index.get(relationship.destination_id.as_str()),
        ) && source != target
            && seen.insert((source, target))
        {
            edges.push((source, target));
        }
    }

    if edges.is_empty() {
        return grid_positions(elements, settings);
    }

    let mut adjacency = vec![Vec::new(); elements.len()];
    let mut indegree = vec![0usize; elements.len()];
    for &(source, target) in &edges {
        adjacency[source].push(target);
        indegree[target] += 1;
    }
    let mut queue: VecDeque<usize> = indegree
        .iter()
        .enumerate()
        .filter(|(_, degree)| **degree == 0)
        .map(|(index, _)| index)
        .collect();
    let mut layers = vec![0i64; elements.len()];
    let mut visited = vec![false; elements.len()];
    while let Some(node) = queue.pop_front() {
        visited[node] = true;
        for &next in &adjacency[node] {
            layers[next] = layers[next].max(layers[node] + 1);
            indegree[next] -= 1;
            if indegree[next] == 0 {
                queue.push_back(next);
            }
        }
    }
    // Cycles have no zero-indegree start; spread what remains into layers.
    let mut next_layer = layers.iter().copied().max().unwrap_or(-1) + 1;
    for node in 0..elements.len() {
        if visited[node] {
            continue;
        }
        let mut stack = vec![node];
        let mut component = Vec::new();
        let mut marks = HashSet::new();
        while let Some(current) = stack.pop() {
            if visited[current] || !marks.insert(current) {
                continue;
            }
            visited[current] = true;
            component.push(current);
            for &next in &adjacency[current] {
                if !visited[next] {
                    stack.push(next);
                }
            }
        }
        component.sort_unstable();
        let component_len = component.len();
        for (offset, current) in component.into_iter().enumerate() {
            layers[current] = next_layer + (offset as i64 / 4);
        }
        next_layer += ((component_len.max(1) - 1) / 4 + 1) as i64;
    }

    let mut by_layer: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (node, layer) in layers.iter().enumerate() {
        by_layer.entry(*layer).or_default().push(node);
    }

    let horizontal = matches!(settings.rank_direction.as_str(), "LeftRight" | "RightLeft");
    let reverse = matches!(settings.rank_direction.as_str(), "RightLeft" | "BottomTop");
    let rank_gap = settings.rank_separation;
    let node_gap = settings.node_separation;

    let layer_count = by_layer.len();
    let mut primary = 0.0f64;
    let layer_sizes: Vec<f64> = by_layer
        .values()
        .map(|nodes| {
            if horizontal {
                nodes
                    .iter()
                    .map(|&node| elements[node].height)
                    .fold(0.0f64, f64::max)
            } else {
                nodes
                    .iter()
                    .map(|&node| elements[node].width)
                    .fold(0.0f64, f64::max)
            }
        })
        .collect();
    let mut layer_offsets = Vec::with_capacity(layer_count);
    for layer in by_layer.values() {
        let thickness = if horizontal {
            layer
                .iter()
                .map(|&node| elements[node].width)
                .fold(0.0f64, f64::max)
        } else {
            layer
                .iter()
                .map(|&node| elements[node].height)
                .fold(0.0f64, f64::max)
        };
        layer_offsets.push(primary);
        primary += thickness + rank_gap;
    }
    if !layer_offsets.is_empty() {
        primary -= rank_gap;
    }
    let total_primary = primary;

    let mut positions = HashMap::new();
    for (layer_index, nodes) in by_layer.values().enumerate() {
        let cross_total = nodes
            .iter()
            .map(|&node| {
                if horizontal {
                    elements[node].height
                } else {
                    elements[node].width
                }
            })
            .sum::<f64>()
            + node_gap * (nodes.len().saturating_sub(1)) as f64;
        let max_cross = layer_sizes.iter().copied().fold(0.0f64, f64::max);
        let mut cross = (max_cross - cross_total) / 2.0;
        for &node in nodes {
            let (w, h) = (elements[node].width, elements[node].height);
            let (mut x, mut y) = if horizontal {
                (layer_offsets[layer_index], cross)
            } else {
                (cross, layer_offsets[layer_index])
            };
            if reverse {
                if horizontal {
                    x = total_primary - x - w;
                } else {
                    y = total_primary - y - h;
                }
            }
            positions.insert(elements[node].id.clone(), (x, y));
            cross += (if horizontal { h } else { w }) + node_gap;
        }
    }
    positions
}

fn grid_positions(
    elements: &[ResolvedElement],
    settings: &AutomaticLayoutSettings,
) -> HashMap<String, (f64, f64)> {
    let count = elements.len();
    let columns = (count as f64).sqrt().ceil().max(1.0) as usize;
    let max_width = elements
        .iter()
        .map(|element| element.width)
        .fold(0.0f64, f64::max);
    let max_height = elements
        .iter()
        .map(|element| element.height)
        .fold(0.0f64, f64::max);
    let mut positions = HashMap::new();
    for (index, element) in elements.iter().enumerate() {
        let col = index % columns;
        let row = index / columns;
        positions.insert(
            element.id.clone(),
            (
                col as f64 * (max_width + settings.node_separation),
                row as f64 * (max_height + settings.node_separation),
            ),
        );
    }
    positions
}

fn place_unplaced(
    elements: &mut [ResolvedElement],
    unplaced: &[usize],
    settings: &AutomaticLayoutSettings,
) {
    let placed: Vec<&ResolvedElement> = elements
        .iter()
        .enumerate()
        .filter(|(index, _)| !unplaced.contains(index))
        .map(|(_, element)| element)
        .collect();
    let min_x = placed
        .iter()
        .map(|element| element.x)
        .fold(f64::INFINITY, f64::min);
    let min_y = placed
        .iter()
        .map(|element| element.y)
        .fold(f64::INFINITY, f64::min);
    let max_x = placed
        .iter()
        .map(|element| element.x + element.width)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_height = elements
        .iter()
        .map(|element| element.height)
        .fold(0.0f64, f64::max);
    let start_x = if max_x.is_finite() {
        max_x + settings.node_separation
    } else {
        0.0
    };
    let start_y = if min_y.is_finite() { min_y } else { 0.0 };
    let max_width = elements
        .iter()
        .map(|element| element.width)
        .fold(0.0f64, f64::max);
    let columns = (unplaced.len() as f64).sqrt().ceil().max(1.0) as usize;
    for (slot, &index) in unplaced.iter().enumerate() {
        let col = slot % columns;
        let row = slot / columns;
        let element = &mut elements[index];
        element.x = start_x + col as f64 * (max_width + settings.node_separation);
        element.y = start_y + row as f64 * (max_height + settings.node_separation);
    }
    let _ = min_x;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::ElementVisual;

    fn element(id: &str, x: f64, y: f64) -> ResolvedElement {
        ResolvedElement {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            technology: String::new(),
            kind: crate::model::ElementKind::Container,
            tags: Vec::new(),
            x,
            y,
            width: 200.0,
            height: 100.0,
            visual: ElementVisual {
                background: 0,
                foreground: 0,
                border: 0,
                shape: "Box".into(),
            },
        }
    }

    fn edge(source: &str, target: &str) -> ResolvedRelationship {
        ResolvedRelationship {
            key: format!("{source}-{target}"),
            id: "r".into(),
            description: String::new(),
            technology: String::new(),
            source_id: source.into(),
            destination_id: target.into(),
            tags: Vec::new(),
            order: None,
            response: false,
            visual: crate::style::RelationshipVisual { color: 0 },
        }
    }

    #[test]
    fn auto_layout_ranks_left_to_right() {
        let mut elements = vec![element("a", 0.0, 0.0), element("b", 0.0, 0.0)];
        let relationships = vec![edge("a", "b")];
        let settings = AutomaticLayoutSettings::default();
        let layout = arrange(&mut elements, &relationships, &settings);
        assert_eq!(layout, ResolvedLayout::Automatic);
        let a = &elements[0];
        let b = &elements[1];
        assert!(b.x > a.x);
    }

    #[test]
    fn stored_layout_stays_put() {
        let mut elements = vec![element("a", 5.0, 7.0), element("b", 300.0, 7.0)];
        let layout = arrange(&mut elements, &[], &AutomaticLayoutSettings::default());
        assert_eq!(layout, ResolvedLayout::Stored);
        assert_eq!((elements[0].x, elements[0].y), (5.0, 7.0));
    }

    #[test]
    fn unplaced_elements_move_beside_the_rest() {
        let mut elements = vec![element("a", 10.0, 10.0), element("b", 0.0, 0.0)];
        let layout = arrange(&mut elements, &[], &AutomaticLayoutSettings::default());
        assert_eq!(layout, ResolvedLayout::Unplaced);
        assert!(elements[1].x > elements[0].x);
        assert_eq!(elements[0].x, 10.0);
    }
}
