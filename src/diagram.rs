//! The FerrumFlow diagram canvas, node renderer, edge labels and layout edit commands.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

use ferrum_flow::{
    AlignPlugin, BackgroundPlugin, Command, CommandContext, EdgeId, EventResult, FitAllGraphPlugin,
    FlowCanvas, FlowEvent, FlowTheme, Graph, GraphPlugin, HistoryPlugin, InputEvent, Interaction,
    InteractionResult, MinimapPlugin, NestedNodeDragPlugin, NodeCardVariant, NodeDragEvent, NodeId,
    NodeRenderer, Plugin, PluginContext, RenderContext, RenderLayer, SelectionPlugin,
    SnapGuidesPlugin, ToastPlugin, ViewportPlugin, ZoomControlsPlugin,
};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, Pixels, Point, Window, div,
    prelude::*, px, rgb,
};
use serde_json::json;

use crate::{
    layout,
    model::{ResolvedRelationship, ResolvedView},
};

const NODE_RENDERER: &str = "structurizr";
const ACCENT_LIGHT: u32 = 0x2863ab;
const ACCENT_DARK: u32 = 0x7fa7e0;

/// Cursor state for Space-drag panning; shared with the app so Space works without prior canvas focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum SpacePanCursor {
    #[default]
    Default = 0,
    Grab = 1,
    Grabbing = 2,
}

impl SpacePanCursor {
    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Grab,
            2 => Self::Grabbing,
            _ => Self::Default,
        }
    }

    pub fn cursor_style(self) -> Option<CursorStyle> {
        match self {
            Self::Default => None,
            Self::Grab => Some(CursorStyle::OpenHand),
            Self::Grabbing => Some(CursorStyle::ClosedHand),
        }
    }
}

/// Shared Space-held, panning and cursor state for a diagram canvas.
#[derive(Debug)]
pub struct SpacePanState {
    space_held: AtomicBool,
    panning: AtomicBool,
    cursor: AtomicU8,
}

impl Default for SpacePanState {
    fn default() -> Self {
        Self {
            space_held: AtomicBool::new(false),
            panning: AtomicBool::new(false),
            cursor: AtomicU8::new(SpacePanCursor::Default as u8),
        }
    }
}

impl SpacePanState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cursor(&self) -> SpacePanCursor {
        SpacePanCursor::from_u8(self.cursor.load(Ordering::Relaxed))
    }

    pub fn is_space_held(&self) -> bool {
        self.space_held.load(Ordering::Relaxed)
    }

    pub fn set_space_held(&self, held: bool) {
        self.space_held.store(held, Ordering::Relaxed);
        self.refresh_cursor();
    }

    fn begin_pan(&self) {
        self.panning.store(true, Ordering::Relaxed);
        self.refresh_cursor();
    }

    fn end_pan(&self) {
        self.panning.store(false, Ordering::Relaxed);
        self.refresh_cursor();
    }

    fn refresh_cursor(&self) {
        let cursor = if self.panning.load(Ordering::Relaxed) {
            SpacePanCursor::Grabbing
        } else if self.space_held.load(Ordering::Relaxed) {
            SpacePanCursor::Grab
        } else {
            SpacePanCursor::Default
        };
        self.cursor.store(cursor as u8, Ordering::Relaxed);
    }
}

fn is_plain_space(keystroke: &gpui::Keystroke) -> bool {
    keystroke.key == "space" && !keystroke.modifiers.modified()
}

/// Space + left drag pans the canvas above scene plugins and below canvas overlays.
struct SpacePanPlugin {
    state: Arc<SpacePanState>,
}

impl SpacePanPlugin {
    fn new(state: Arc<SpacePanState>) -> Self {
        Self { state }
    }
}

impl Plugin for SpacePanPlugin {
    fn name(&self) -> &'static str {
        "repotics_space_pan"
    }

    fn priority(&self) -> i32 {
        127
    }

    fn on_event(&mut self, event: &FlowEvent, ctx: &mut PluginContext) -> EventResult {
        match event {
            FlowEvent::Input(InputEvent::KeyDown(ev)) if is_plain_space(&ev.keystroke) => {
                if !self.state.is_space_held() {
                    self.state.set_space_held(true);
                    ctx.notify();
                }
                EventResult::Stop
            }
            FlowEvent::Input(InputEvent::KeyUp(ev)) if ev.keystroke.key == "space" => {
                if self.state.is_space_held() {
                    self.state.set_space_held(false);
                    ctx.notify();
                }
                EventResult::Stop
            }
            FlowEvent::Input(InputEvent::MouseDown(ev))
                if ev.button == MouseButton::Left && self.state.is_space_held() =>
            {
                self.state.begin_pan();
                ctx.start_interaction(SpacePanning {
                    start_mouse: ev.position,
                    start_offset: ctx.offset(),
                    state: Arc::clone(&self.state),
                });
                ctx.notify();
                EventResult::Stop
            }
            _ => EventResult::Continue,
        }
    }
}

struct SpacePanning {
    start_mouse: Point<Pixels>,
    start_offset: Point<Pixels>,
    state: Arc<SpacePanState>,
}

impl Interaction for SpacePanning {
    fn on_mouse_move(
        &mut self,
        ev: &gpui::MouseMoveEvent,
        ctx: &mut PluginContext,
    ) -> InteractionResult {
        let dx = ev.position.x - self.start_mouse.x;
        let dy = ev.position.y - self.start_mouse.y;
        ctx.set_offset(Point::new(
            self.start_offset.x + dx,
            self.start_offset.y + dy,
        ));
        ctx.notify();
        InteractionResult::Continue
    }

    fn on_mouse_up(
        &mut self,
        _ev: &gpui::MouseUpEvent,
        ctx: &mut PluginContext,
    ) -> InteractionResult {
        self.state.end_pan();
        ctx.execute_command(SpacePanCommand {
            from: self.start_offset,
            to: ctx.offset(),
        });
        ctx.cancel_interaction();
        ctx.notify();
        InteractionResult::End
    }
}

struct SpacePanCommand {
    from: Point<Pixels>,
    to: Point<Pixels>,
}

impl Command for SpacePanCommand {
    fn name(&self) -> &'static str {
        "space_panning"
    }

    fn execute(&mut self, ctx: &mut CommandContext) {
        ctx.set_offset(self.to);
    }

    fn undo(&mut self, ctx: &mut CommandContext) {
        ctx.set_offset(self.from);
    }
}

/// What edit mode buttons do to the selected nodes.
#[derive(Debug, Clone, Copy)]
pub enum AlignKind {
    Left,
    CenterHorizontal,
    Right,
    Top,
    CenterVertical,
    Bottom,
}

/// Even spacing between the first and last selected node.
#[derive(Debug, Clone, Copy)]
pub enum DistributeKind {
    Horizontal,
    Vertical,
}

/// Creates the FerrumFlow canvas for one resolved view.
pub fn create_canvas(
    view: &ResolvedView,
    edit: bool,
    dark: bool,
    dirty: Arc<AtomicBool>,
    space_pan: Arc<SpacePanState>,
    window: &mut Window,
    cx: &mut Context<FlowCanvas>,
) -> FlowCanvas {
    let mut labels = HashMap::new();
    let graph = build_graph(view, &mut labels);
    let mut theme = FlowTheme::default();
    apply_theme(&mut theme, dark);
    let accent = if dark { ACCENT_DARK } else { ACCENT_LIGHT };

    let dirty_outbound = dirty.clone();
    let outbound = move |event: &FlowEvent| {
        if event
            .as_custom::<NodeDragEvent>()
            .is_some_and(|event| matches!(event, NodeDragEvent::End))
        {
            dirty_outbound.store(true, Ordering::Relaxed);
        }
    };

    let mut builder = FlowCanvas::builder(graph, cx, window)
        .theme(theme)
        .outbound(outbound)
        .node_renderer(NODE_RENDERER, NodeCardRenderer { selected: accent })
        .plugin(BackgroundPlugin::new())
        .plugin(SelectionPlugin::new())
        .plugin(ViewportPlugin::new())
        .plugin(SpacePanPlugin::new(space_pan))
        .plugin(GraphPlugin::new())
        .plugin(FitAllGraphPlugin::new())
        .plugin(ZoomControlsPlugin::new())
        .plugin(MinimapPlugin::new())
        .plugin(ToastPlugin::new())
        .plugin(RelationshipLabelPlugin::new(labels, dark));
    if edit {
        builder = builder
            .plugin(NestedNodeDragPlugin::new())
            .plugin(SnapGuidesPlugin::new())
            .plugin(HistoryPlugin::new())
            .plugin(AlignPlugin::new());
    }
    builder.build()
}

fn apply_theme(theme: &mut FlowTheme, dark: bool) {
    if dark {
        theme.background = 0x151412;
        theme.background_grid_dot = 0x35322e;
        theme.node_card_background = 0x22201d;
        theme.node_card_border = 0x4a4540;
        theme.node_card_border_selected = ACCENT_DARK;
        theme.node_caption_text = 0xf2efea;
        theme.edge_stroke = 0x77716a;
        theme.edge_stroke_selected = ACCENT_DARK;
        theme.default_port_fill = 0x77716a;
        theme.selection_rect_border = 0x6f9ada;
        theme.selection_rect_fill_rgba = 0x6f9ada33;
        theme.snap_guide_stroke = 0x6f9ada;
        theme.port_preview_line = 0x77716a;
        theme.port_preview_dot = 0x6f9ada;
        theme.minimap_background = 0x1c1a17;
        theme.minimap_border = 0x4a4540;
        theme.minimap_edge = 0x77716a;
        theme.minimap_node_fill = 0x22201d;
        theme.minimap_node_stroke = 0x77716a;
        theme.minimap_viewport_stroke = 0x6f9ada;
        theme.zoom_controls_background = 0x22201d;
        theme.zoom_controls_border = 0x4a4540;
        theme.zoom_controls_text = 0xf2efea;
    } else {
        theme.background = 0xfcfaf7;
        theme.background_grid_dot = 0xdedbd7;
        theme.node_card_background = 0xffffff;
        theme.node_card_border = 0xcccac8;
        theme.node_card_border_selected = ACCENT_LIGHT;
        theme.node_caption_text = 0x181613;
        theme.edge_stroke = 0x8a8580;
        theme.edge_stroke_selected = ACCENT_LIGHT;
        theme.default_port_fill = 0x8a8580;
        theme.selection_rect_border = 0x3772bb;
        theme.selection_rect_fill_rgba = 0x3772bb33;
        theme.snap_guide_stroke = 0x3772bb;
        theme.port_preview_line = 0x8a8580;
        theme.port_preview_dot = 0x3772bb;
        theme.minimap_background = 0xffffff;
        theme.minimap_border = 0xcccac8;
        theme.minimap_edge = 0x8a8580;
        theme.minimap_node_fill = 0xffffff;
        theme.minimap_node_stroke = 0x8a8580;
        theme.minimap_viewport_stroke = ACCENT_LIGHT;
        theme.zoom_controls_background = 0xffffff;
        theme.zoom_controls_border = 0xcccac8;
        theme.zoom_controls_text = 0x181613;
    }
}

fn build_graph(view: &ResolvedView, labels: &mut HashMap<EdgeId, EdgeLabel>) -> Graph {
    Graph::build(|graph| {
        let mut ports: HashMap<String, (ferrum_flow::PortId, ferrum_flow::PortId)> = HashMap::new();
        for element in &view.elements {
            let kind = element.kind.label();
            let data = json!({
                "element_id": element.id,
                "label": element.name,
                "description": element.description,
                "technology": element.technology,
                "kind": kind,
                "shape": element.visual.shape,
                "background": element.visual.background,
                "foreground": element.visual.foreground,
                "border": element.visual.border,
            });
            let (_, inputs, outputs) = graph
                .create_node(NODE_RENDERER)
                .position(element.x as f32, element.y as f32)
                .size(element.width as f32, element.height as f32)
                .input()
                .output()
                .data(data)
                .build_with_ports();
            if let (Some(input), Some(output)) = (inputs.first(), outputs.first()) {
                ports.insert(element.id.clone(), (*input, *output));
            }
        }
        for relationship in &view.relationships {
            let (Some((_, source_port)), Some((target_port, _))) = (
                ports.get(&relationship.source_id),
                ports.get(&relationship.destination_id),
            ) else {
                continue;
            };
            let edge = graph
                .create_edge()
                .source(*source_port)
                .target(*target_port)
                .build();
            labels.insert(
                edge,
                EdgeLabel {
                    text: relationship_label(relationship),
                },
            );
        }
    })
}

fn relationship_label(relationship: &ResolvedRelationship) -> String {
    let description = if let Some(order) = relationship.order {
        if relationship.description.is_empty() {
            order.to_string()
        } else {
            format!("{order}: {}", relationship.description)
        }
    } else {
        relationship.description.clone()
    };
    if relationship.technology.trim().is_empty() {
        description
    } else if description.is_empty() {
        format!("[{}]", relationship.technology)
    } else {
        format!("{description} [{}]", relationship.technology)
    }
}

struct NodeCardRenderer {
    selected: u32,
}

impl NodeRenderer for NodeCardRenderer {
    fn render(&self, node: &ferrum_flow::Node, ctx: &mut RenderContext) -> AnyElement {
        let data = node.data_ref();
        let is_selected = ctx.graph.selected_node().contains(&node.id());
        let background = data_u32(data, "background", 0xffffff);
        let foreground = data_u32(data, "foreground", 0x181613);
        let border = if is_selected {
            self.selected
        } else {
            data_u32(data, "border", 0xcccac8)
        };
        let shape = data
            .get("shape")
            .and_then(|value| value.as_str())
            .unwrap_or("Box");
        let radius = match shape {
            "Person" | "Robot" => 18.0,
            "Cylinder" | "Pipe" => 12.0,
            _ => 9.0,
        };
        let label = data
            .get("label")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let kind = data
            .get("kind")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let description = data
            .get("description")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let technology = data
            .get("technology")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let zoom = ctx.zoom();
        let scaled = |value: f32| px(value * zoom);

        let mut card = ctx
            .node_card_shell(node, is_selected, NodeCardVariant::Custom)
            .rounded(scaled(radius))
            .bg(rgb(background))
            .border(scaled(if is_selected { 2.0 } else { 1.25 }))
            .border_color(rgb(border));
        if shape == "Person" || shape == "Robot" {
            card = card.rounded(scaled(18.0));
        }

        let body = div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(scaled(2.0))
            .size_full()
            .px(scaled(10.0))
            .py(scaled(7.0))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(scaled(6.0))
                    .child(
                        div()
                            .flex_none()
                            .w(scaled(4.0))
                            .h(scaled(16.0))
                            .rounded_full()
                            .bg(rgb(foreground)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(scaled(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(foreground))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(label),
                    ),
            )
            .child(
                div()
                    .pl(scaled(10.0))
                    .text_size(scaled(10.0))
                    .text_color(rgb(foreground))
                    .opacity(0.8)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(if technology.is_empty() {
                        kind
                    } else {
                        format!("{kind} · {technology}")
                    }),
            )
            .when(!description.trim().is_empty(), |body| {
                body.child(
                    div()
                        .pl(scaled(10.0))
                        .text_size(scaled(10.0))
                        .text_color(rgb(foreground))
                        .opacity(0.72)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(description),
                )
            });
        card.child(body).into_any()
    }

    fn port_render(
        &self,
        _node: &ferrum_flow::Node,
        _port: &ferrum_flow::Port,
        _ctx: &mut RenderContext,
    ) -> Option<AnyElement> {
        // Relationship endpoints are not editable in this application.
        None
    }
}

fn data_u32(data: &serde_json::Value, key: &str, default: u32) -> u32 {
    data.get(key)
        .and_then(|value| value.as_u64())
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(default)
}

struct EdgeLabel {
    text: String,
}

struct RelationshipLabelPlugin {
    labels: HashMap<EdgeId, String>,
    foreground: u32,
    background: u32,
    border: u32,
}

impl RelationshipLabelPlugin {
    fn new(labels: HashMap<EdgeId, EdgeLabel>, dark: bool) -> Self {
        Self {
            labels: labels
                .into_iter()
                .map(|(id, label)| (id, label.text))
                .collect(),
            foreground: if dark { 0xe9e6e1 } else { 0x3a3733 },
            background: if dark { 0x1f1d1a } else { 0xfcfaf7 },
            border: if dark { 0x4a4540 } else { 0xd6d2cc },
        }
    }
}

impl Plugin for RelationshipLabelPlugin {
    fn name(&self) -> &'static str {
        "repotics_relationship_labels"
    }

    fn priority(&self) -> i32 {
        130
    }

    fn render_layer(&self) -> RenderLayer {
        RenderLayer::Overlay
    }

    fn on_event(&mut self, _event: &FlowEvent, _ctx: &mut PluginContext) -> EventResult {
        EventResult::Continue
    }

    fn render(&mut self, ctx: &mut RenderContext) -> Option<AnyElement> {
        if self.labels.is_empty() || ctx.zoom() < 0.32 {
            return None;
        }
        let mut children = Vec::new();
        let mut placed: Vec<(f32, f32, f32, f32)> = Vec::new();
        let mut labels: Vec<_> = self.labels.iter().collect();
        labels.sort_by_key(|(edge_id, _)| edge_id.to_string());
        for (edge_id, text) in labels {
            if text.trim().is_empty() {
                continue;
            }
            let Some(edge) = ctx.graph.get_edge(edge_id) else {
                continue;
            };
            ctx.cache_port_offset_with_edge(edge_id);
            let (Some(start), Some(end)) = (
                ctx.port_screen_center_by_port_id(edge.source_port),
                ctx.port_screen_center_by_port_id(edge.target_port),
            ) else {
                continue;
            };
            let start_x: f32 = start.x.into();
            let start_y: f32 = start.y.into();
            let end_x: f32 = end.x.into();
            let end_y: f32 = end.y.into();
            let mid_x = (start_x + end_x) * 0.5;
            let mid_y = (start_y + end_y) * 0.5;
            let width = ((text.chars().count() as f32) * 6.2 + 18.0).clamp(48.0, 260.0);
            let height = 20.0;
            let left = mid_x - width * 0.5;
            let mut top = mid_y - height * 0.5;
            let step = height + 3.0;
            for attempt in 0..7 {
                let overlaps =
                    placed
                        .iter()
                        .any(|(other_left, other_top, other_right, other_bottom)| {
                            left < *other_right + 4.0
                                && left + width + 4.0 > *other_left
                                && top < *other_bottom + 2.0
                                && top + height + 2.0 > *other_top
                        });
                if !overlaps {
                    placed.push((left, top, left + width, top + height));
                    break;
                }
                let offset = ((attempt / 2 + 1) as f32) * step;
                top = mid_y - height * 0.5 + if attempt % 2 == 0 { offset } else { -offset };
            }
            children.push(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .h(px(height))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .max_w(px(width))
                            .px(px(5.0))
                            .rounded(px(4.0))
                            .bg(gpui::rgba((self.background << 8) | 0xee))
                            .border(px(1.0))
                            .border_color(rgb(self.border))
                            .text_size(px(10.0))
                            .text_color(rgb(self.foreground))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(text.clone()),
                    )
                    .into_any_element(),
            );
        }
        if children.is_empty() {
            None
        } else {
            Some(
                div()
                    .absolute()
                    .size_full()
                    .children(children)
                    .into_any_element(),
            )
        }
    }
}

struct MoveNodesCommand {
    from: Vec<(NodeId, Point<Pixels>)>,
    to: Vec<(NodeId, Point<Pixels>)>,
}

impl MoveNodesCommand {
    fn new(from: Vec<(NodeId, Point<Pixels>)>, to: Vec<(NodeId, Point<Pixels>)>) -> Self {
        Self { from, to }
    }
}

impl Command for MoveNodesCommand {
    fn name(&self) -> &'static str {
        "move_nodes"
    }

    fn execute(&mut self, ctx: &mut CommandContext) {
        for (id, position) in &self.to {
            if let Some(node) = ctx.get_node_mut(id) {
                node.set_position_with_point(*position);
            }
        }
    }

    fn undo(&mut self, ctx: &mut CommandContext) {
        for (id, position) in &self.from {
            if let Some(node) = ctx.get_node_mut(id) {
                node.set_position_with_point(*position);
            }
        }
    }
}

/// Current positions of the canvas nodes keyed by Structurizr element id.
pub fn graph_positions(canvas: &FlowCanvas) -> HashMap<String, (f64, f64)> {
    let mut positions = HashMap::new();
    for node in canvas.graph().nodes().values() {
        let Some(element_id) = node
            .data_ref()
            .get("element_id")
            .and_then(|value| value.as_str())
        else {
            continue;
        };
        let (x, y) = node.position();
        let x: f32 = x.into();
        let y: f32 = y.into();
        positions.insert(element_id.to_string(), (f64::from(x), f64::from(y)));
    }
    positions
}

fn selected_nodes(canvas: &FlowCanvas) -> Vec<(NodeId, Point<Pixels>)> {
    let graph = canvas.graph();
    graph
        .node_order()
        .iter()
        .filter(|id| graph.selected_node().contains(id))
        .filter_map(|id| graph.get_node(id).map(|node| (*id, node.point())))
        .collect()
}

/// Aligns selected nodes to their shared bounding box."""
pub fn align_selection(canvas: &mut FlowCanvas, cx: &mut Context<FlowCanvas>, kind: AlignKind) {
    let selected = selected_nodes(canvas);
    if selected.len() < 2 {
        return;
    }
    let graph = canvas.graph();
    let mut min_left = f32::INFINITY;
    let mut max_right = f32::NEG_INFINITY;
    let mut min_top = f32::INFINITY;
    let mut max_bottom = f32::NEG_INFINITY;
    for (id, point) in &selected {
        let Some(node) = graph.get_node(id) else {
            continue;
        };
        let size = *node.size_ref();
        let x = f32::from(point.x);
        let y = f32::from(point.y);
        let w = f32::from(size.width);
        let h = f32::from(size.height);
        min_left = min_left.min(x);
        max_right = max_right.max(x + w);
        min_top = min_top.min(y);
        max_bottom = max_bottom.max(y + h);
    }
    let center_x = (min_left + max_right) * 0.5;
    let center_y = (min_top + max_bottom) * 0.5;
    let mut to = Vec::with_capacity(selected.len());
    for (id, point) in &selected {
        let Some(node) = graph.get_node(id) else {
            continue;
        };
        let size = *node.size_ref();
        let x = f32::from(point.x);
        let y = f32::from(point.y);
        let w = f32::from(size.width);
        let h = f32::from(size.height);
        let (nx, ny) = match kind {
            AlignKind::Left => (min_left, y),
            AlignKind::CenterHorizontal => (center_x - w * 0.5, y),
            AlignKind::Right => (max_right - w, y),
            AlignKind::Top => (x, min_top),
            AlignKind::CenterVertical => (x, center_y - h * 0.5),
            AlignKind::Bottom => (x, max_bottom - h),
        };
        to.push((*id, Point::new(px(nx), px(ny))));
    }
    canvas.dispatch_command(MoveNodesCommand::new(selected, to), cx);
}

/// Spaces three or more selected nodes evenly along one axis.
pub fn distribute_selection(
    canvas: &mut FlowCanvas,
    cx: &mut Context<FlowCanvas>,
    kind: DistributeKind,
) {
    let mut selected = selected_nodes(canvas);
    if selected.len() < 3 {
        return;
    }
    let graph = canvas.graph();
    let key = |point: &Point<Pixels>| -> f32 {
        if matches!(kind, DistributeKind::Horizontal) {
            f32::from(point.x)
        } else {
            f32::from(point.y)
        }
    };
    selected.sort_by(|a, b| key(&a.1).total_cmp(&key(&b.1)));
    let first = key(&selected[0].1);
    let last = key(&selected[selected.len() - 1].1);
    let step = (last - first) / (selected.len() - 1) as f32;
    let mut to = Vec::with_capacity(selected.len());
    for (index, (id, point)) in selected.iter().enumerate() {
        let value = first + step * index as f32;
        let next = match kind {
            DistributeKind::Horizontal => Point::new(px(value), point.y),
            DistributeKind::Vertical => Point::new(point.x, px(value)),
        };
        to.push((*id, next));
    }
    let _ = graph;
    canvas.dispatch_command(MoveNodesCommand::new(selected, to), cx);
}

/// Applies a freshly calculated automatic layout to the canvas nodes.
pub fn calculate_layout(
    canvas: &mut FlowCanvas,
    cx: &mut Context<FlowCanvas>,
    view: &ResolvedView,
) {
    let settings = view.automatic_layout.clone();
    let positions = layout::calculate_positions(&view.elements, &view.relationships, &settings);
    let mut from = Vec::new();
    let mut to = Vec::new();
    for node in canvas.graph().nodes().values() {
        let Some(element_id) = node
            .data_ref()
            .get("element_id")
            .and_then(|value| value.as_str())
        else {
            continue;
        };
        let Some((x, y)) = positions.get(element_id) else {
            continue;
        };
        from.push((node.id(), node.point()));
        to.push((node.id(), Point::new(px(*x as f32), px(*y as f32))));
    }
    if !to.is_empty() {
        canvas.dispatch_command(MoveNodesCommand::new(from, to), cx);
    }
}

/// Undoes the last canvas command.
pub fn undo(canvas: &mut FlowCanvas, cx: &mut Context<FlowCanvas>) {
    canvas.dispatch_undo(cx);
}

/// Redoes the last undone canvas command.
pub fn redo(canvas: &mut FlowCanvas, cx: &mut Context<FlowCanvas>) {
    canvas.dispatch_redo(cx);
}

#[cfg(test)]
mod space_pan_tests {
    use std::sync::Arc;

    use ferrum_flow::plugin_testing::PluginTestHarness;
    use ferrum_flow::{EventResult, FlowEvent, InputEvent, Interaction, InteractionResult, Plugin};
    use gpui::{
        KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
        MouseMoveEvent, MouseUpEvent, Point, px,
    };

    use super::{
        GraphPlugin, MinimapPlugin, NestedNodeDragPlugin, SelectionPlugin, SpacePanCursor,
        SpacePanPlugin, SpacePanState, SpacePanning, ZoomControlsPlugin,
    };

    fn keystroke(key: &str) -> Keystroke {
        Keystroke {
            modifiers: Modifiers::default(),
            key: key.to_string(),
            key_char: None,
        }
    }

    fn key_down(key: &str) -> FlowEvent {
        FlowEvent::Input(InputEvent::KeyDown(KeyDownEvent {
            keystroke: keystroke(key),
            is_held: false,
            prefer_character_input: false,
        }))
    }

    fn key_up(key: &str) -> FlowEvent {
        FlowEvent::Input(InputEvent::KeyUp(KeyUpEvent {
            keystroke: keystroke(key),
        }))
    }

    fn key_down_with_modifiers(key: &str, modifiers: Modifiers) -> FlowEvent {
        FlowEvent::Input(InputEvent::KeyDown(KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: key.to_string(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        }))
    }

    fn mouse_down(button: MouseButton, x: f32, y: f32) -> FlowEvent {
        FlowEvent::Input(InputEvent::MouseDown(MouseDownEvent {
            button,
            position: Point::new(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }))
    }

    fn plugin_and_state() -> (SpacePanPlugin, Arc<SpacePanState>) {
        let state = Arc::new(SpacePanState::new());
        (SpacePanPlugin::new(Arc::clone(&state)), state)
    }

    #[test]
    fn space_tracks_held_state_and_sets_grab_cursor() {
        let mut harness = PluginTestHarness::default();
        let (mut plugin, state) = plugin_and_state();

        assert!(matches!(
            harness.run_event(&mut plugin, key_down("space")),
            EventResult::Stop
        ));
        assert!(state.is_space_held());
        assert_eq!(state.cursor(), SpacePanCursor::Grab);
        assert!(!harness.interaction.is_some());
        let notifications = harness.notify_count();

        harness.run_event(&mut plugin, key_down("space"));
        assert_eq!(harness.notify_count(), notifications);

        assert!(matches!(
            harness.run_event(&mut plugin, key_up("space")),
            EventResult::Stop
        ));
        assert!(!state.is_space_held());
        assert_eq!(state.cursor(), SpacePanCursor::Default);
    }

    #[test]
    fn space_left_down_pans_and_space_left_up_does_not() {
        let mut harness = PluginTestHarness::default();
        let (mut plugin, state) = plugin_and_state();
        harness.run_event(&mut plugin, key_down("space"));

        assert!(matches!(
            harness.run_event(&mut plugin, mouse_down(MouseButton::Left, 100.0, 100.0)),
            EventResult::Stop
        ));
        assert!(state.is_space_held());
        assert_eq!(state.cursor(), SpacePanCursor::Grabbing);
        assert!(harness.interaction.is_some());

        harness.run_event(&mut plugin, key_up("space"));
        assert!(!state.is_space_held());
        assert_eq!(state.cursor(), SpacePanCursor::Grabbing);

        let mut harness = PluginTestHarness::default();
        let (mut plugin, state) = plugin_and_state();
        harness.run_event(&mut plugin, key_down("space"));
        harness.run_event(&mut plugin, key_up("space"));
        assert!(matches!(
            harness.run_event(&mut plugin, mouse_down(MouseButton::Left, 100.0, 100.0)),
            EventResult::Continue
        ));
        assert!(!harness.interaction.is_some());
        assert_eq!(state.cursor(), SpacePanCursor::Default);
    }

    #[test]
    fn space_panning_drags_the_viewport_and_undoes() {
        let mut harness = PluginTestHarness::default();
        let (mut plugin, state) = plugin_and_state();
        harness.run_event(&mut plugin, key_down("space"));
        harness.run_event(&mut plugin, mouse_down(MouseButton::Left, 100.0, 100.0));

        let start = harness.viewport.offset();
        let mut panning = SpacePanning {
            start_mouse: Point::new(px(100.0), px(100.0)),
            start_offset: start,
            state: Arc::clone(&state),
        };
        let moved = MouseMoveEvent {
            position: Point::new(px(140.0), px(160.0)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        };
        harness.with_plugin_context(|ctx| {
            assert!(matches!(
                panning.on_mouse_move(&moved, ctx),
                InteractionResult::Continue
            ));
        });
        assert_eq!(
            harness.viewport.offset(),
            Point::new(start.x + px(40.0), start.y + px(60.0))
        );

        let up = MouseUpEvent {
            button: MouseButton::Left,
            position: Point::new(px(140.0), px(160.0)),
            modifiers: Modifiers::default(),
            click_count: 1,
        };
        harness.with_plugin_context(|ctx| {
            assert!(matches!(
                panning.on_mouse_up(&up, ctx),
                InteractionResult::End
            ));
        });
        assert_eq!(state.cursor(), SpacePanCursor::Grab);
        assert_eq!(
            harness.viewport.offset(),
            Point::new(start.x + px(40.0), start.y + px(60.0))
        );

        harness.with_plugin_context(|ctx| ctx.undo());
        assert_eq!(harness.viewport.offset(), start);
    }

    #[test]
    fn hover_suppression_and_modified_space_do_not_disarm_pan() {
        let mut harness = PluginTestHarness::default();
        let (mut plugin, state) = plugin_and_state();
        harness.run_event(&mut plugin, key_down("space"));

        // GPUI reports Hover(false) after a key press (keyboard modality); it must not clear pan.
        assert!(matches!(
            harness.run_event(&mut plugin, FlowEvent::Input(InputEvent::Hover(false))),
            EventResult::Continue
        ));
        assert!(state.is_space_held());
        assert_eq!(state.cursor(), SpacePanCursor::Grab);

        // Right button never pans even while Space is held.
        assert!(matches!(
            harness.run_event(&mut plugin, mouse_down(MouseButton::Right, 50.0, 50.0)),
            EventResult::Continue
        ));
        assert!(!harness.interaction.is_some());

        // Space + left still starts panning after hover was suppressed.
        assert!(matches!(
            harness.run_event(&mut plugin, mouse_down(MouseButton::Left, 50.0, 50.0)),
            EventResult::Stop
        ));
        assert!(harness.interaction.is_some());

        // Modified Space is not a pan modifier.
        let (mut plugin, state) = plugin_and_state();
        assert!(matches!(
            harness.run_event(
                &mut plugin,
                key_down_with_modifiers(
                    "space",
                    Modifiers {
                        shift: true,
                        ..Default::default()
                    }
                )
            ),
            EventResult::Continue
        ));
        assert!(!state.is_space_held());
    }

    #[test]
    fn space_plugin_outranks_scene_plugins_and_defers_to_overlays() {
        let (plugin, _) = plugin_and_state();
        let space_pan = plugin.priority();
        for scene in [
            SelectionPlugin::new().priority(),
            GraphPlugin::new().priority(),
            NestedNodeDragPlugin::new().priority(),
        ] {
            assert!(space_pan > scene);
        }
        assert!(space_pan < ZoomControlsPlugin::new().priority());
        assert!(space_pan < MinimapPlugin::new().priority());
    }

    #[test]
    fn cursor_values_map_to_hand_cursors() {
        assert_eq!(SpacePanCursor::from_u8(0), SpacePanCursor::Default);
        assert_eq!(SpacePanCursor::from_u8(1), SpacePanCursor::Grab);
        assert_eq!(SpacePanCursor::from_u8(2), SpacePanCursor::Grabbing);
        assert_eq!(SpacePanCursor::from_u8(9), SpacePanCursor::Default);
        assert!(SpacePanCursor::Default.cursor_style().is_none());
        assert!(SpacePanCursor::Grab.cursor_style().is_some());
        assert!(SpacePanCursor::Grabbing.cursor_style().is_some());
    }
}
