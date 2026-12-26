//! Local editor for Net2 card templates, laid out like an image editor: a
//! tool strip, the card on a pasteboard, then Layers and Properties panels.
//! Preview values never enter the XML.
use std::{
    cell::RefCell,
    collections::{BTreeSet, VecDeque},
    io::{Cursor, Write},
};

use js_sys::{Function, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    DomException, DragEvent, Element, Event, File, FileSystemFileHandle,
    FileSystemWritableFileStream, HtmlButtonElement, HtmlElement, HtmlFieldSetElement,
    HtmlImageElement, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement, KeyboardEvent,
    MouseEvent, PointerEvent, WheelEvent,
};

use crate::{
    batch_client::{save_file, stem},
    card_art::{self, Fill, Shape, argb, colour, font_family, font_size},
    card_corners::{CornerStyle, Corners, DEFAULT_SIZE},
    card_design::{
        BOUNDS, Kind, Layer, MAX_IMAGE_BYTES, MAX_LAYERS, MAX_SIZE, MAX_XML_BYTES, MIN_SIZE,
        PreviewImage, Template,
    },
    card_tools::{self, FONT_SIZES, TOOLS},
    client::{element, on_click},
};

const BOUND_INPUTS: [&str; 4] = [
    "designer-x",
    "designer-y",
    "designer-width",
    "designer-height",
];
const TEXT_INPUTS: [(&str, &str); 2] = [("designer-text", "Text"), ("designer-font", "FontName")];
const FLAGS: [(&str, &str); 4] = [
    ("designer-bold", "FontBold"),
    ("designer-italic", "FontItalic"),
    ("designer-underline", "FontUnderline"),
    ("designer-lock", "Locked"),
];
const SAMPLE_INPUTS: [&str; 4] = [
    "designer-first",
    "designer-last",
    "designer-position",
    "designer-personnel",
];
const ART_NUMBERS: [(&str, &str, f64, f64, f64); 4] = [
    ("designer-rotation", card_art::ANGLE, -360.0, 360.0, 0.0),
    ("designer-clip-inset", card_art::INSET, 0.0, 49.0, 0.0),
    (
        "designer-gradient-direction",
        card_art::DIRECTION,
        -360.0,
        360.0,
        0.0,
    ),
    ("designer-pattern-size", card_art::TILE, 0.5, 50.0, 4.0),
];
const FRACTAL_INPUTS: [&str; 6] = [
    "designer-fractal-axiom",
    "designer-fractal-rules",
    "designer-fractal-draw",
    "designer-fractal-angle",
    "designer-fractal-iterations",
    "designer-fractal-stroke",
];

/// CSS pixels in a millimetre: zoom levels are multiples of the printed card.
const PX_PER_MM: f64 = 96.0 / 25.4;
const ZOOMS: [f64; 9] = [0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
/// How near, in screen pixels, a dragged edge comes before it snaps.
const SNAP_PX: f64 = 6.0;
/// How far the pointer travels before a press becomes a drag.
const DRAG_PX: f64 = 3.0;
/// Arrow-key nudges closer together than this undo as one step.
const NUDGE_MS: f64 = 1000.0;
/// A pinch or Ctrl+wheel steps one zoom level at most this often.
const WHEEL_MS: f64 = 120.0;
const HISTORY_LIMIT: usize = 30;

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

struct Editor {
    template: Template,
    selection: Selection,
    portrait: Option<PreviewImage>,
    drag: Option<Drag>,
    history: History,
    busy: bool,
    /// "move", or the kind of layer the next press on the card draws.
    tool: &'static str,
    /// None fits the card to the stage; otherwise a multiple of printed size.
    zoom: Option<f64>,
    wheel_at: f64,
    /// The time of the last arrow-key nudge on this selection.
    nudged: Option<f64>,
    /// The text layer being typed into on the card.
    editing: Option<u32>,
    /// The layer being dragged in the Layers panel.
    reordering: Option<u32>,
}

#[derive(Clone, Default)]
struct Selection {
    /// Index zero is the card. It is active only when no layers are selected.
    active: u32,
    anchor: u32,
    focused: u32,
    layers: BTreeSet<u32>,
}

impl Selection {
    fn single(index: u32) -> Self {
        Self {
            active: index,
            anchor: index,
            focused: index,
            layers: (index != 0).then_some(index).into_iter().collect(),
        }
    }

    fn contains(&self, index: u32) -> bool {
        self.active == index || self.layers.contains(&index)
    }

    fn multiple(&self) -> bool {
        self.layers.len() > 1
    }
}

#[derive(Default)]
struct History {
    undo: VecDeque<Checkpoint>,
    redo: Vec<Checkpoint>,
    revision: u64,
    saved: u64,
    next_revision: u64,
}

struct Checkpoint {
    template: Template,
    selection: Selection,
    revision: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Gesture {
    Move,
    /// Per axis, -1 drags the left or top edge, 1 the right or bottom, 0 neither.
    Resize([f64; 2]),
    Create,
}

struct Drag {
    pointer: i32,
    gesture: Gesture,
    angle: f64,
    /// Card millimetres are (client pixels - origin) * scale.
    origin: [f64; 2],
    scale: [f64; 2],
    start: [f64; 2],
    original: [f64; 4],
    visual: [f64; 4],
    pending: [f64; 4],
    /// Original positions for a multi-layer move.
    group: Vec<(u32, [f64; 4])>,
    /// Edges and centres, per axis, that a dragged edge snaps to.
    targets: [Vec<f64>; 2],
    /// Taken before an Alt-drag copied the layer.
    before: Option<Checkpoint>,
    moved: bool,
}

impl Drag {
    fn point(&self, event: &MouseEvent) -> [f64; 2] {
        [
            (event.client_x() - self.origin[0]) * self.scale[0],
            (event.client_y() - self.origin[1]) * self.scale[1],
        ]
    }

    fn group_delta(&self) -> [f64; 2] {
        [
            self.pending[0] - self.original[0],
            self.pending[1] - self.original[1],
        ]
    }
}

enum Placement {
    Default,
    At([f64; 2]),
    Rect([f64; 4]),
}

/// Run `f` on the editor. Focus changes made while it runs can fire events
/// at once; those find the editor in use and are skipped.
fn edit<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR.with(|cell| {
        let mut editor = cell.try_borrow_mut().ok()?;
        editor.as_mut().map(f)
    })
}

pub fn has_unsaved_changes() -> bool {
    EDITOR.with(|cell| {
        cell.try_borrow()
            .is_ok_and(|editor| editor.as_ref().is_some_and(Editor::dirty))
    })
}

pub fn draw_preview() {
    EDITOR.with(|cell| {
        if let Ok(editor) = cell.try_borrow()
            && let Some(editor) = editor.as_ref()
        {
            editor.draw();
        }
    });
}

fn input(id: &str) -> HtmlInputElement {
    element(id).unchecked_into()
}
fn select(id: &str) -> HtmlSelectElement {
    element(id).unchecked_into()
}
fn fractal_rules() -> HtmlTextAreaElement {
    element("designer-fractal-rules").unchecked_into()
}
fn disabled(id: &str, disabled: bool) {
    element(id)
        .unchecked_into::<HtmlButtonElement>()
        .set_disabled(disabled);
}

fn html(tag: &str) -> HtmlElement {
    web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .create_element(tag)
        .unwrap()
        .unchecked_into()
}

fn listen(node: &Element, name: &str, f: impl FnMut(Event) + 'static) {
    let callback = Closure::<dyn FnMut(Event)>::new(f);
    node.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())
        .unwrap();
    // The designer lives for the lifetime of the page.
    callback.forget();
}

fn notice(message: &str, problem: bool) {
    let status = element("designer-notice");
    status.set_text_content(Some(message));
    status
        .set_attribute("data-tone", if problem { "problem" } else { "idle" })
        .unwrap();
    status.set_hidden(message.is_empty());
}

fn style(node: &HtmlElement, property: &str, value: &str) {
    node.style().set_property(property, value).unwrap();
}

fn place(node: &HtmlElement, [x, y, width, height]: [f64; 4], (w, h): (f64, f64)) {
    for (name, value) in
        ["left", "top", "width", "height"]
            .into_iter()
            .zip([x / w, y / h, width / w, height / h])
    {
        style(node, name, &format!("{}%", value * 100.0));
    }
}

fn place_drag_layer(index: u32, bounds: [f64; 4], dimensions: (f64, f64)) {
    let card = element("designer-card");
    for attribute in ["data-layer", "data-corners-for", "data-selection-for"] {
        if let Ok(Some(node)) = card.query_selector(&format!("[{attribute}=\"{index}\"]")) {
            place(&node.unchecked_into(), bounds, dimensions);
        }
    }
}

fn orient(node: &HtmlElement, layer: &Layer) {
    let angle = card_art::rotation(layer);
    let transform = if angle == 0.0 {
        String::new()
    } else {
        format!("rotate({angle}deg)")
    };
    style(node, "transform", &transform);
}

fn clip_layer(node: &HtmlElement, layer: &Layer) {
    if let Some((shape, inset)) = card_art::clip(layer) {
        style(node, "clip-path", &shape.css(inset));
    }
}

fn hundredths(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Finer than the drag grid, so centred and linked sizes stay true.
fn fine(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn clamp_delta(bounds: impl IntoIterator<Item = [f64; 4]>, delta: [f64; 2]) -> [f64; 2] {
    let mut delta = delta.map(hundredths);
    for bounds in bounds {
        for axis in 0..2 {
            delta[axis] = delta[axis].clamp(-MAX_SIZE - bounds[axis], MAX_SIZE - bounds[axis]);
        }
    }
    delta
}

fn translated(mut bounds: [f64; 4], delta: [f64; 2]) -> [f64; 4] {
    for axis in 0..2 {
        bounds[axis] = (bounds[axis] + delta[axis]).clamp(-MAX_SIZE, MAX_SIZE);
    }
    bounds
}

fn moved_bounds(bounds: [f64; 4], delta: [f64; 2], multiple: bool) -> [f64; 4] {
    let mut pending = translated(bounds, delta);
    if !multiple {
        for axis in 0..2 {
            if delta[axis] != 0.0 {
                pending[axis] = hundredths(pending[axis]);
            }
        }
    }
    pending
}

fn update_bounds(layer: &Layer, original: [f64; 4], pending: [f64; 4]) {
    for ((property, original), pending) in BOUNDS.into_iter().zip(original).zip(pending) {
        if original != pending {
            layer.set(property, &pending.to_string());
        }
    }
}

fn enclosing_bounds(mut layers: impl Iterator<Item = [f64; 4]>) -> Option<[f64; 4]> {
    let [x, y, width, height] = layers.next()?;
    let (mut left, mut top, mut right, mut bottom) = (x, y, x + width, y + height);
    for [x, y, width, height] in layers {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + width);
        bottom = bottom.max(y + height);
    }
    Some([left, top, right - left, bottom - top])
}

fn proportional_size(dimensions: [f64; 2], scale: f64) -> [f64; 2] {
    let [width, height] = dimensions;
    let scale = scale.clamp(MIN_SIZE / width.min(height), MAX_SIZE / width.max(height));
    // Keep linked dimensions finer than the free-drag grid to limit ratio drift.
    dimensions.map(|size| fine(size * scale))
}

fn set_dimension(layer: &Layer, axis: usize, value: f64) {
    layer.set(BOUNDS[axis + 2], &value.to_string());
    if layer.kind() == Kind::Card {
        layer.set(BOUNDS[axis], &(-value / 2.0).to_string());
    }
}

/// The offset that brings the nearest of `edges` onto a target within
/// `threshold`, and that target.
fn snap(edges: &[f64], targets: &[f64], threshold: f64) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64)> = None;
    for &edge in edges {
        for &target in targets {
            let offset = target - edge;
            if offset.abs() <= threshold
                && best.is_none_or(|(nearest, _)| offset.abs() < nearest.abs())
            {
                best = Some((offset, target));
            }
        }
    }
    best
}

fn handle_direction(name: &str) -> [f64; 2] {
    let axis = |low: char, high: char| {
        if name.contains(low) {
            -1.0
        } else if name.contains(high) {
            1.0
        } else {
            0.0
        }
    };
    [axis('w', 'e'), axis('n', 's')]
}

fn is_true(layer: &Layer, name: &str) -> bool {
    layer.get(name).eq_ignore_ascii_case("true")
}

fn event_element(event: &Event) -> Option<Element> {
    event.target()?.dyn_into::<Element>().ok()
}

fn index_in(node: &Element, attribute: &str) -> Option<u32> {
    node.closest(&format!("[{attribute}]"))
        .ok()??
        .get_attribute(attribute)?
        .parse()
        .ok()
}

fn kind_of(key: &str) -> (Kind, Option<&'static str>) {
    match key {
        "image" => (Kind::Image, None),
        "ellipse" => (Kind::Image, Some("Ellipse")),
        "rectangle" => (Kind::Image, Some("Rectangle")),
        "fractal" => (Kind::Image, Some("Fractal")),
        "blank" => (Kind::Blank, None),
        "name" => (Kind::LiveText, None),
        "photo" => (Kind::Photo, None),
        _ => (Kind::Text, None),
    }
}

fn kind_name(key: &str) -> &'static str {
    match key {
        "image" => "image",
        "ellipse" => "ellipse",
        "rectangle" => "rectangle",
        "fractal" => "fractal",
        "blank" => "blank area",
        "name" => "live text",
        "photo" => "photo field",
        _ => "text",
    }
}

fn layer_icon(layer: &Layer) -> &'static str {
    match layer.kind() {
        Kind::Card => card_tools::CARD,
        Kind::Text => card_tools::TEXT,
        Kind::LiveText => card_tools::LIVE_TEXT,
        Kind::Photo => card_tools::PHOTO,
        Kind::Blank => card_tools::BLANK,
        Kind::Image if layer.is_fractal() => card_tools::FRACTAL,
        Kind::Image if layer.is_shape() && layer.get("ShapeType") == "Ellipse" => {
            card_tools::ELLIPSE
        }
        Kind::Image if layer.is_shape() => card_tools::RECTANGLE,
        Kind::Image => card_tools::IMAGE,
        Kind::Unsupported => card_tools::UNSUPPORTED,
    }
}

fn text_style(node: &HtmlElement, layer: &Layer, width: f64) {
    let size = font_size(layer);
    let flag = |name: &str, on: &'static str, off: &'static str| -> &'static str {
        if is_true(layer, name) { on } else { off }
    };
    for (property, value) in [
        ("font-family", font_family(layer)),
        (
            "font-size",
            format!("{}cqw", (size * 25.4 / 72.0) / width * 100.0),
        ),
        ("font-weight", flag("FontBold", "bold", "normal").into()),
        ("font-style", flag("FontItalic", "italic", "normal").into()),
        (
            "text-decoration",
            flag("FontUnderline", "underline", "none").into(),
        ),
        (
            "text-align",
            match layer.get("TextAlignment").as_str() {
                "Centre" => "center",
                "Right" => "right",
                _ => "left",
            }
            .into(),
        ),
        ("color", colour(argb(&layer.get("ForeColour"), 0xff000000))),
    ] {
        style(node, property, &value);
    }
}

fn render_text(node: &HtmlElement, layer: &Layer, value: &str, width: f64) {
    let text = html("p");
    text.set_class_name("designer-layer-text");
    text.set_text_content(Some(value));
    text_style(&text, layer, width);
    style(
        node,
        "background-color",
        &colour(argb(&layer.get("BackColour"), 0)),
    );
    node.append_child(&text).unwrap();
}

fn show_guides(guides: [Option<f64>; 2], (width, height): (f64, f64)) {
    for (id, guide, size, property) in [
        ("designer-guide-x", guides[0], width, "left"),
        ("designer-guide-y", guides[1], height, "top"),
    ] {
        let node = element(id);
        node.set_hidden(guide.is_none());
        if let Some(value) = guide {
            style(&node, property, &format!("{}%", value / size * 100.0));
        }
    }
}

fn readout(event: &MouseEvent, text: &str) {
    let node = element("designer-readout");
    node.set_text_content(Some(text));
    style(&node, "left", &format!("{}px", event.client_x() + 16.0));
    style(&node, "top", &format!("{}px", event.client_y() + 18.0));
    node.set_hidden(false);
}

fn hide_overlays() {
    show_guides([None, None], (1.0, 1.0));
    element("designer-marquee").set_hidden(true);
    element("designer-readout").set_hidden(true);
}

/// Blur a field that still has focus, so its change lands before the
/// editor acts on a press elsewhere.
fn release_focus() {
    let active = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .active_element();
    if let Some(active) = active
        && active.id() != "designer-inline"
        && let Ok(active) = active.dyn_into::<HtmlElement>()
    {
        active.blur().unwrap_or_default();
    }
}

/// Which row a layer dragged in the Layers panel is over, and whether it is
/// over that row's upper half.
fn drop_point(event: &DragEvent) -> Option<(u32, bool)> {
    let row = event_element(event)?.closest("[data-index]").ok()??;
    let index = row.get_attribute("data-index")?.parse().ok()?;
    let rect = row.get_bounding_client_rect();
    Some((index, event.client_y() < rect.top() + rect.height() / 2.0))
}

fn mark_drop(target: Option<(u32, bool)>) {
    let rows = element("designer-layers").children();
    for i in 0..rows.length() {
        let Some(row) = rows.item(i) else { continue };
        let index = row
            .get_attribute("data-index")
            .and_then(|index| index.parse::<u32>().ok());
        let mark = match target {
            Some((over, true)) if index == Some(over) => " designer-drop-above",
            Some((over, false)) if index == Some(over) => " designer-drop-below",
            _ => "",
        };
        row.set_class_name(&format!("designer-layer-row{mark}"));
    }
}

impl Editor {
    fn new() -> Self {
        Self {
            template: Template::blank(),
            selection: Selection::default(),
            portrait: None,
            drag: None,
            history: History::default(),
            busy: false,
            tool: "move",
            zoom: None,
            wheel_at: 0.0,
            nudged: None,
            editing: None,
            reordering: None,
        }
    }

    fn layer(&self) -> Layer {
        self.template.layer(self.selection.active).unwrap()
    }

    fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        for id in [
            "designer-toolbar",
            "designer-tools",
            "designer-options",
            "designer-controls",
            "designer-sample",
        ] {
            element(id)
                .unchecked_into::<HtmlFieldSetElement>()
                .set_disabled(busy);
        }
    }

    fn dirty(&self) -> bool {
        self.history.revision != self.history.saved
    }

    fn replace(&mut self, template: Template, name: &str) {
        if self.dirty()
            && !web_sys::window()
                .unwrap()
                .confirm_with_message("Replace this design? Unsaved changes will be lost.")
                .unwrap_or(false)
        {
            return;
        }
        self.end_inline(false);
        hide_overlays();
        self.template = template;
        self.selection = Selection::default();
        self.drag = None;
        self.history = History::default();
        self.nudged = None;
        self.portrait = None;
        disabled("designer-clear-photo", true);
        input("designer-name").set_value(name);
        self.set_tool("move");
        self.render();
        self.preview_notice();
    }

    fn preview_notice(&self) {
        let (message, emphasis) = if self.template.has_blank_overlap() {
            (
                "A layer overlaps a blank area. Move it clear for printing.",
                true,
            )
        } else if self.template.has_preview_limits() {
            (
                "Some layers or images have limited preview support. Their XML properties are kept.",
                false,
            )
        } else {
            ("", false)
        };
        notice(message, emphasis);
    }

    fn snapshot(&self) -> Checkpoint {
        Checkpoint {
            template: self.template.snapshot(),
            selection: self.selection.clone(),
            revision: self.history.revision,
        }
    }

    /// Record an edit. `before` is None when the edit joins the last step.
    fn commit(&mut self, before: Option<Checkpoint>) {
        if let Some(before) = before {
            if self.history.undo.len() == HISTORY_LIMIT {
                self.history.undo.pop_front();
            }
            self.history.undo.push_back(before);
            self.nudged = None;
        }
        self.history.redo.clear();
        self.history.next_revision += 1;
        self.history.revision = self.history.next_revision;
        self.drag = None;
        self.render();
        self.preview_notice();
    }

    fn changed(&mut self, before: Checkpoint) {
        self.commit(Some(before));
    }

    fn step_history(&mut self, undo: bool) {
        if self.busy || self.drag.is_some() {
            return;
        }
        self.end_inline(true);
        let next = if undo {
            self.history.undo.pop_back()
        } else {
            self.history.redo.pop()
        };
        let Some(next) = next else { return };
        let current = Checkpoint {
            template: std::mem::replace(&mut self.template, next.template),
            selection: std::mem::replace(&mut self.selection, next.selection),
            revision: std::mem::replace(&mut self.history.revision, next.revision),
        };
        if undo {
            self.history.redo.push(current);
        } else {
            self.history.undo.push_back(current);
        }
        self.nudged = None;
        self.render();
        self.preview_notice();
    }

    fn select_layer(&mut self, index: u32) {
        self.select(index, false, false);
    }

    fn select(&mut self, index: u32, toggle: bool, range: bool) {
        if index >= self.template.len() || (index == 0 && toggle) {
            return;
        }
        self.end_inline(true);
        let range = range && self.selection.anchor != 0;
        let index = if range { index.max(1) } else { index };
        if range {
            let anchor = self.selection.anchor;
            self.selection.layers = (index.min(anchor)..=index.max(anchor)).collect();
            self.selection.active = index;
        } else if toggle {
            let selection = &mut self.selection;
            if selection.layers.remove(&index) {
                if selection.active == index {
                    selection.active = selection.layers.last().copied().unwrap_or(0);
                }
            } else {
                selection.layers.insert(index);
                selection.active = index;
            }
            selection.anchor = selection.active;
        } else {
            self.selection = Selection::single(index);
        }
        self.selection.focused = index;
        self.nudged = None;
        self.render();
    }

    fn select_all(&mut self) {
        self.end_inline(true);
        let top = self.template.len() - 1;
        let active = if self.selection.active == 0 {
            top
        } else {
            self.selection.active
        };
        self.selection = Selection {
            active,
            anchor: active,
            focused: active,
            layers: (1..=top).collect(),
        };
        self.nudged = None;
        self.render();
    }

    fn set_tool(&mut self, key: &'static str) {
        self.end_inline(true);
        self.tool = key;
        for tool in TOOLS.iter() {
            element(tool.id)
                .set_attribute(
                    "aria-pressed",
                    if tool.key == key { "true" } else { "false" },
                )
                .unwrap();
        }
        element("designer-stage")
            .set_attribute("data-tool", key)
            .unwrap();
        let title = format!(
            "New {} layer",
            kind_name(if key == "move" { "text" } else { key })
        );
        let add = element("designer-add");
        add.set_title(&title);
        add.set_attribute("aria-label", &title).unwrap();
    }

    fn render(&self) {
        disabled("designer-undo", self.history.undo.is_empty());
        disabled("designer-redo", self.history.redo.is_empty());
        self.render_layers();
        self.render_inspector();
        self.draw();
    }

    /// The Layers panel, front to back: the last XML item draws on top.
    fn render_layers(&self) {
        let list = element("designer-layers");
        list.set_text_content(None);
        for i in (0..self.template.len()).rev() {
            let layer = self.template.layer(i).unwrap();
            let index = i.to_string();
            let row = html("li");
            row.set_id(&format!("designer-layer-{i}"));
            row.set_class_name("designer-layer-row");
            for (name, value) in [
                ("role", "option"),
                ("data-index", index.as_str()),
                (
                    "aria-selected",
                    if self.selection.contains(i) {
                        "true"
                    } else {
                        "false"
                    },
                ),
            ] {
                row.set_attribute(name, value).unwrap();
            }
            if i == self.selection.focused {
                row.set_attribute("data-focused", "").unwrap();
            }
            if i != 0 && !self.selection.multiple() {
                row.set_attribute("draggable", "true").unwrap();
            }
            let icon = html("span");
            icon.set_class_name("designer-layer-icon");
            icon.set_inner_html(&card_tools::svg(layer_icon(&layer)));
            let name = html("span");
            name.set_class_name("designer-layer-name");
            let label = layer.label();
            name.set_text_content(Some(&label));
            name.set_title(&label);
            row.append_child(&icon).unwrap();
            row.append_child(&name).unwrap();
            if i != 0 && layer.kind() != Kind::Unsupported {
                let locked = is_true(&layer, "Locked");
                let title = if locked { "Unlock layer" } else { "Lock layer" };
                let lock = html("button");
                lock.set_class_name("designer-icon designer-layer-lock");
                for (name, value) in [
                    ("type", "button"),
                    ("tabindex", "-1"),
                    ("data-lock", index.as_str()),
                    ("aria-pressed", if locked { "true" } else { "false" }),
                    ("aria-label", title),
                    ("title", title),
                ] {
                    lock.set_attribute(name, value).unwrap();
                }
                lock.set_inner_html(&card_tools::svg(if locked {
                    card_tools::LOCKED
                } else {
                    card_tools::UNLOCKED
                }));
                row.append_child(&lock).unwrap();
            }
            list.append_child(&row).unwrap();
        }
        let selected = self.selection.active.to_string();
        let focused = format!("designer-layer-{}", self.selection.focused);
        list.set_attribute("data-selected", &selected).unwrap();
        list.set_attribute("aria-activedescendant", &focused)
            .unwrap();
        // Keep the focused row in view without scrolling the page.
        if let Ok(Some(row)) = list.query_selector(&format!("#{focused}")) {
            let row: HtmlElement = row.unchecked_into();
            let top = f64::from(row.offset_top());
            let bottom = top + f64::from(row.offset_height());
            let view = f64::from(list.client_height());
            let scroll_top = list.scroll_top();
            if top < scroll_top {
                list.set_scroll_top(top);
            } else if bottom > scroll_top + view {
                list.set_scroll_top(bottom - view);
            }
        }
    }

    fn render_inspector(&self) {
        let layer = self.layer();
        let kind = layer.kind();
        let fractal = layer.is_fractal();
        let locked = kind != Kind::Card && is_true(&layer, "Locked");
        let has_bounds = layer.bounds().is_some();
        let count = self.template.len();
        let selected_count = self.selection.layers.len() as u32;
        let multiple = self.selection.multiple();
        let layered = self.selection.active != 0;
        let can_duplicate = layered && count + selected_count <= MAX_LAYERS;
        let front = multiple || !layered || self.selection.active + 1 >= count;
        let back = multiple || self.selection.active <= 1;
        for (id, off) in [
            ("designer-add", count >= MAX_LAYERS),
            ("designer-duplicate", !can_duplicate),
            ("designer-forward", front),
            ("designer-backward", back),
            ("designer-delete", !layered),
            ("designer-menu-duplicate", !can_duplicate),
            (
                "designer-menu-lock",
                multiple || !layered || kind == Kind::Unsupported,
            ),
            ("designer-menu-front", front),
            ("designer-menu-forward", front),
            ("designer-menu-backward", back),
            ("designer-menu-back", back),
            ("designer-menu-delete", !layered),
            ("designer-edit-properties", multiple),
        ] {
            disabled(id, off);
        }
        let can_align = self.alignment_frame().is_some();
        let target = if multiple { "selection" } else { "card" };
        element("designer-alignment")
            .set_attribute("aria-label", &format!("Align to {target}"))
            .unwrap();
        for (_, id, title, _) in card_tools::ALIGN {
            element(id).set_title(&format!("{title} to {target}"));
            disabled(id, !can_align);
        }
        if let Some(label) = element("designer-menu-lock").first_element_child() {
            label.set_text_content(Some(if locked { "Unlock" } else { "Lock" }));
        }
        let label = if multiple {
            format!("{selected_count} layers selected")
        } else {
            layer.label()
        };
        element("designer-selected").set_text_content(Some(&label));
        element("designer-properties").set_hidden(multiple || kind == Kind::Unsupported);
        if multiple {
            return;
        }
        element("designer-bounds").set_hidden(!has_bounds);
        element("designer-text-option").set_hidden(kind != Kind::Text);
        element("designer-field-option").set_hidden(kind != Kind::LiveText);
        element("designer-font-options").set_hidden(!kind.is_text());
        element("designer-color-option")
            .set_hidden(!kind.is_text() && kind != Kind::Card && !layer.is_shape());
        element("designer-color-label").set_text_content(Some(match kind {
            _ if fractal => "Stroke colour",
            _ if kind.is_text() => "Text colour",
            _ => "Colour",
        }));
        let outlined = layer.is_shape() && !fractal;
        element("designer-outline-width-option").set_hidden(!outlined);
        element("designer-outline-color-option").set_hidden(!outlined);
        let outline = input("designer-outline-width");
        let border = layer.get("BorderSize");
        outline.set_value(if border.is_empty() { "0" } else { &border });
        outline.set_disabled(locked);
        let outline = input("designer-outline-color");
        let rgb = argb(&layer.get("BorderColour"), 0xff000000) & 0xffffff;
        outline.set_value(&format!("#{rgb:06x}"));
        outline.set_disabled(locked);
        element("designer-background-option").set_hidden(!kind.is_text());
        element("designer-transparent-option").set_hidden(!kind.is_text());
        if kind.is_text() {
            let background = argb(&layer.get("BackColour"), 0);
            input("designer-background").set_value(&format!("#{:06x}", background & 0xffffff));
            input("designer-transparent").set_checked(background >> 24 == 0);
        }
        element("designer-shape-option").set_hidden(kind != Kind::Image || fractal);
        select("designer-shape").set_disabled(locked);
        element("designer-fill-option")
            .set_hidden(fractal || (!kind.has_image() && kind != Kind::Photo));
        element("designer-cover").set_hidden(!kind.has_image());
        element("designer-image-option").set_hidden(!kind.has_image() || fractal);
        element("designer-lock-option").set_hidden(kind == Kind::Card);
        disabled(
            "designer-clear-image",
            layer.get("ImageId").trim().is_empty(),
        );
        input("designer-aspect").set_disabled(locked);
        for (i, (id, property)) in BOUND_INPUTS.into_iter().zip(BOUNDS).enumerate() {
            let field = input(id);
            field.set_value(&layer.get(property));
            field.set_disabled(locked);
            field
                .parent_element()
                .unwrap()
                .unchecked_into::<HtmlElement>()
                .set_hidden(i < 2 && kind == Kind::Card);
        }
        for (id, property) in TEXT_INPUTS {
            input(id).set_value(&layer.get(property));
        }
        let size = font_size(&layer);
        let picker = select("designer-font-size");
        if FONT_SIZES.iter().any(|&preset| f64::from(preset) == size) {
            picker.set_title("");
            picker.set_value(&size.to_string());
        } else {
            element("designer-font-size-imported").set_text_content(Some(&size.to_string()));
            picker.set_title(&format!("Imported size: {size} pt"));
            picker.set_value("");
        }
        for (id, property) in FLAGS {
            input(id).set_checked(is_true(&layer, property));
        }
        let align = layer.get("TextAlignment");
        select("designer-align").set_value(if align.is_empty() { "Left" } else { &align });
        select("designer-field")
            .set_value(layer.live_field().map_or("imported", |field| field.key));
        let shape = layer.get("ShapeType");
        select("designer-shape").set_value(if Shape::parse(&shape).is_some() {
            &shape
        } else {
            "Rectangle"
        });
        let fill = layer.get("ImageFill");
        select("designer-fill").set_value(if fill.is_empty() { "Stretch" } else { &fill });
        let default = if kind == Kind::Card {
            0xffffffff
        } else {
            0xff000000
        };
        let rgb = argb(&layer.get("ForeColour"), default) & 0xffffff;
        input("designer-color").set_value(&format!("#{rgb:06x}"));
        element("designer-corners").set_hidden(!layer.supports_corners());
        let settings = self.template.corners(&layer);
        element("designer-corner-detail").set_hidden(settings.is_none());
        select("designer-corner-style").set_value(settings.map_or("square", |c| c.style.value()));
        input("designer-corner-size")
            .set_value(&settings.map_or(DEFAULT_SIZE, |c| c.size).to_string());
        let background = self.template.layer(0).unwrap().get("ForeColour");
        let fill = settings.map_or(argb(&background, 0xffffffff) & 0xffffff, |c| c.rgb);
        input("designer-corner-fill").set_value(&format!("#{fill:06x}"));
        self.render_art_controls(&layer, locked);
        element("designer-fractal-option").set_hidden(!fractal);
        if fractal {
            for (id, name) in FRACTAL_INPUTS.into_iter().zip(card_art::FRACTAL_FIELDS) {
                if id == "designer-fractal-rules" {
                    let field = fractal_rules();
                    field.set_value(&layer.art(name));
                    field.set_disabled(locked);
                } else {
                    let field = input(id);
                    field.set_value(&layer.art(name));
                    field.set_disabled(locked);
                }
            }
            disabled("designer-fractal-apply", locked);
            let current = card_art::FRACTAL_FIELDS.map(|name| layer.art(name));
            let recipe = card_tools::FRACTAL_RECIPES
                .iter()
                .find(|(_, fields)| fields.iter().zip(&current).all(|(a, b)| a == b))
                .map_or("", |(name, _)| name);
            let picker = select("designer-fractal-recipe");
            picker.set_value(recipe);
            picker.set_disabled(locked);
            element("designer-fractal-fill-option").set_hidden(!card_art::fractal_encloses(&layer));
            let fill = select("designer-fractal-fill");
            fill.set_value(&layer.art(card_art::FILL_RULE));
            fill.set_disabled(locked);
        }
    }

    fn render_art_controls(&self, layer: &Layer, locked: bool) {
        let transform = card_art::can_transform(layer);
        let has_clip = card_art::clip(layer).is_some();
        let fractal_fill = layer.is_fractal()
            && !layer.art(card_art::FILL_RULE).is_empty()
            && card_art::fractal_encloses(layer);
        let can_fill =
            layer.kind() == Kind::Card || (layer.is_shape() && !layer.is_fractal()) || fractal_fill;
        let fill = Fill::of(layer);
        // A solid fractal fill uses this colour; the stroke keeps the main colour.
        element("designer-secondary-color-label").set_text_content(Some(
            if fractal_fill && fill == Fill::Solid {
                "Fill colour"
            } else {
                "Second colour"
            },
        ));
        let can_repeat = self.selection.active != 0 && layer.bounds().is_some() && !locked;
        for (id, visible) in [
            ("designer-rotation-option", transform),
            ("designer-clip-option", transform),
            ("designer-clip-inset-option", transform && has_clip),
            ("designer-art-fill-option", can_fill),
            (
                "designer-secondary-color-option",
                can_fill && (fill != Fill::Solid || fractal_fill),
            ),
            (
                "designer-gradient-direction-option",
                can_fill && fill == Fill::Linear,
            ),
            (
                "designer-pattern-size-option",
                can_fill && fill.is_pattern(),
            ),
            ("designer-repeat-option", can_repeat),
            ("designer-radial-option", can_repeat),
        ] {
            element(id).set_hidden(!visible);
        }
        for (id, property, low, high, default) in ART_NUMBERS {
            let field = input(id);
            field.set_value(&card_art::number(layer, property, low..=high, default).to_string());
            field.set_disabled(locked);
        }
        for (id, property) in [
            ("designer-clip", card_art::CLIP),
            ("designer-art-fill", card_art::FILL),
        ] {
            let field = select(id);
            field.set_value(&layer.art(property));
            field.set_disabled(locked);
        }
        let second = input("designer-secondary-color");
        second.set_value(&format!(
            "#{:06x}",
            argb(&layer.art(card_art::SECONDARY), 0xff2070b0) & 0xffffff
        ));
        second.set_disabled(locked);
        let (width, height) = self.template.dimensions();
        input("designer-radial-x").set_placeholder(&(width / 2.0).to_string());
        input("designer-radial-y").set_placeholder(&(height / 2.0).to_string());
        input("designer-radial-rotate").set_disabled(!transform);
    }

    fn draw(&self) {
        let card = element("designer-card");
        let art = element("designer-art");
        let group = element("designer-selection-group");
        let dimensions @ (width, height) = self.template.dimensions();
        art.set_text_content(None);
        group.set_text_content(None);
        style(&card, "aspect-ratio", &format!("{width} / {height}"));
        let size = match self.zoom {
            Some(zoom) => format!("{}px", width * zoom * PX_PER_MM),
            // The stage is a size container: fit whichever side is tighter.
            None => format!("min(100cqw, 100cqh * {})", width / height),
        };
        style(&card, "width", &size);
        // Paint artwork at the device pixels it covers, so it stays sharp at any zoom.
        let scale = (card.get_bounding_client_rect().width() / width).max(PX_PER_MM)
            * web_sys::window().unwrap().device_pixel_ratio();
        select("designer-zoom").set_value(&self.zoom.map_or("fit".into(), |zoom| zoom.to_string()));
        element("designer-size").set_text_content(Some(&format!("{width} × {height} mm")));
        let [sample_first, sample_last, sample_position, sample_personnel] =
            SAMPLE_INPUTS.map(|id| input(id).value());
        let (live, person) = crate::designer_live::current();
        let portrait = if live {
            person.as_ref().and_then(|person| person.portrait.as_ref())
        } else {
            self.portrait.as_ref()
        };
        for i in 0..self.template.len() {
            let layer = self.template.layer(i).unwrap();
            let kind = layer.kind();
            let Some(mut bounds) = layer.bounds() else {
                continue;
            };
            if kind == Kind::Unsupported {
                continue;
            }
            let node = html("div");
            node.set_class_name("designer-layer");
            node.set_attribute("data-layer", &i.to_string()).unwrap();
            if kind != Kind::Card && is_true(&layer, "Locked") {
                node.set_attribute("data-locked", "").unwrap();
            }
            if kind == Kind::Card {
                bounds = [0.0, 0.0, width, height];
                style(
                    &node,
                    "background-color",
                    &colour(argb(&layer.get("ForeColour"), 0xffffffff)),
                );
            }
            if layer.get("ShapeType") == "Ellipse" {
                style(&node, "border-radius", "50%");
            }
            if let Ok(opacity) = layer.get("Transparency").parse::<u8>() {
                style(&node, "opacity", &format!("{}%", opacity.min(100)));
            }
            place(&node, bounds, dimensions);
            orient(&node, &layer);
            let [_, _, w, h] = bounds;
            if kind == Kind::Blank {
                node.set_class_name("designer-layer designer-layer-blank");
                node.set_text_content(Some("Blank area"));
            } else if kind.is_text() {
                let preview = match layer.live_field().filter(|_| kind == Kind::LiveText) {
                    Some(field) if live => person
                        .as_ref()
                        .map_or_else(String::new, |person| person.value(field)),
                    Some(field) => field
                        .name_value(sample_first.trim(), "", sample_last.trim())
                        .unwrap_or_else(|| match field.key {
                            "position" => sample_position.clone(),
                            "personnel" => sample_personnel.clone(),
                            _ => field.sample.into(),
                        }),
                    None => layer.get("Text"),
                };
                if kind == Kind::Text
                    && card_art::has_effects(&layer)
                    && let Ok(canvas) = card_art::preview(&layer, w, h, scale)
                {
                    canvas.set_text_content(Some(&preview));
                    node.append_child(&canvas).unwrap();
                } else {
                    render_text(&node, &layer, &preview, width);
                }
                if self.editing == Some(i) {
                    node.set_class_name("designer-layer designer-editing");
                }
            } else {
                let url = if kind == Kind::Photo {
                    portrait.map(|image| image.url.as_str())
                } else {
                    self.template.image_url(&layer)
                };
                let painted = (layer.is_shape()
                    || kind == Kind::Card && Fill::of(&layer) != Fill::Solid)
                    && card_art::preview(&layer, w, h, scale).is_ok_and(|canvas| {
                        node.append_child(&canvas).unwrap();
                        true
                    });
                if !painted {
                    if let Some(shape @ Shape::Polygon(_)) = Shape::parse(&layer.get("ShapeType")) {
                        style(&node, "border-radius", "0");
                        style(&node, "clip-path", &shape.css(0.0));
                    }
                    if url.is_none() {
                        clip_layer(&node, &layer);
                    }
                }
                if let Some(url) = url {
                    let image = html("img");
                    style(
                        &image,
                        "object-fit",
                        match layer.get("ImageFill").as_str() {
                            "Fit" => "contain",
                            "Cover" => "cover",
                            _ => "fill",
                        },
                    );
                    clip_layer(&image, &layer);
                    let image: HtmlImageElement = image.unchecked_into();
                    image.set_alt("");
                    image.set_src(url);
                    node.append_child(&image).unwrap();
                } else if kind == Kind::Photo || kind == Kind::Image {
                    if layer.is_shape() && !painted {
                        style(
                            &node,
                            "background-color",
                            &colour(argb(&layer.get("ForeColour"), 0)),
                        );
                    } else if !painted {
                        node.set_class_name("designer-layer designer-layer-photo");
                        node.set_text_content(Some(if kind == Kind::Photo {
                            "Photo"
                        } else {
                            "Image"
                        }));
                    }
                }
            }
            art.append_child(&node).unwrap();
            if let Ok(Some(url)) = self.template.corner_image(&layer) {
                let mask = html("img");
                mask.set_class_name("designer-corner-image");
                mask.set_attribute("data-corners-for", &i.to_string())
                    .unwrap();
                place(&mask, bounds, dimensions);
                orient(&mask, &layer);
                clip_layer(&mask, &layer);
                let image: HtmlImageElement = mask.unchecked_into();
                image.set_alt("");
                image.set_src(&url);
                art.append_child(&image).unwrap();
            }
            if self.selection.multiple() && self.selection.contains(i) {
                let outline = html("div");
                outline.set_class_name("designer-selection");
                outline
                    .set_attribute("data-selection-for", &i.to_string())
                    .unwrap();
                if is_true(&layer, "Locked") {
                    outline.set_attribute("data-locked", "").unwrap();
                }
                place(&outline, bounds, dimensions);
                orient(&outline, &layer);
                group.append_child(&outline).unwrap();
            }
        }
        let layer = self.layer();
        let outline = element("designer-selection");
        if !self.selection.multiple()
            && self.selection.active != 0
            && layer.kind() != Kind::Unsupported
            && let Some(bounds) = layer.bounds()
        {
            place(&outline, bounds, dimensions);
            orient(&outline, &layer);
            if is_true(&layer, "Locked") {
                outline.set_attribute("data-locked", "").unwrap();
            } else {
                outline.remove_attribute("data-locked").unwrap();
            }
            outline.set_hidden(false);
        } else {
            outline.set_hidden(true);
        }
    }

    /// Show the pointer's position on the card in the status bar.
    fn track(&self, event: &MouseEvent) {
        let text = self.card_metrics().map(|(origin, scale)| {
            format!(
                "X {:.2}  Y {:.2} mm",
                (event.client_x() - origin[0]) * scale[0],
                (event.client_y() - origin[1]) * scale[1],
            )
        });
        element("designer-cursor").set_text_content(text.as_deref());
    }

    fn add_layer(&mut self, key: &str, placement: Placement) -> bool {
        if self.template.len() >= MAX_LAYERS {
            notice(&format!("A card can have up to {MAX_LAYERS} layers."), true);
            return false;
        }
        self.end_inline(true);
        let (kind, shape) = kind_of(key);
        let before = self.snapshot();
        self.selection = Selection::single(self.template.add(kind, shape));
        let layer = self.layer();
        match placement {
            Placement::Default => {}
            Placement::At(point) => {
                for (name, value) in BOUNDS.into_iter().zip(point) {
                    layer.set(name, &hundredths(value).to_string());
                }
            }
            Placement::Rect(bounds) => {
                for (name, value) in BOUNDS.into_iter().zip(bounds) {
                    layer.set(name, &value.to_string());
                }
            }
        }
        self.changed(before);
        true
    }

    fn duplicate(&mut self) {
        if self.selection.active == 0
            || self.template.len() + self.selection.layers.len() as u32 > MAX_LAYERS
        {
            return;
        }
        self.end_inline(true);
        let before = self.snapshot();
        let mut copies = Selection::default();
        let multiple = self.selection.multiple();
        let delta = clamp_delta(
            self.selection.layers.iter().filter_map(|&index| {
                let layer = self.template.layer(index).unwrap();
                (layer.kind() != Kind::Unsupported)
                    .then(|| layer.bounds())
                    .flatten()
            }),
            [1.0, 1.0],
        );
        // Each insertion shifts the indices of the originals above it.
        for (offset, index) in self.selection.layers.iter().copied().enumerate() {
            let copy = self.template.duplicate(index + offset as u32);
            let layer = self.template.layer(copy).unwrap();
            if index == self.selection.active {
                copies.active = copy;
                copies.anchor = copy;
                copies.focused = copy;
            }
            copies.layers.insert(copy);
            // Offset the copy so it is visibly a new layer.
            if layer.kind() != Kind::Unsupported
                && let Some(bounds) = layer.bounds()
            {
                update_bounds(&layer, bounds, moved_bounds(bounds, delta, multiple));
            }
        }
        self.selection = copies;
        self.changed(before);
    }

    fn repeat_grid(&mut self) {
        let index = self.selection.active;
        let Some([x, y, w, h]) = self
            .movable_bounds(index)
            .filter(|_| !self.selection.multiple())
        else {
            return;
        };
        let fields = [
            "designer-repeat-columns",
            "designer-repeat-rows",
            "designer-repeat-x",
            "designer-repeat-y",
        ]
        .map(input);
        let [columns, rows, gap_x, gap_y] = fields.each_ref().map(|field| field.value_as_number());
        if fields
            .iter()
            .any(|field| !field.check_validity() || !field.value_as_number().is_finite())
        {
            notice(
                "Enter whole numbers for rows and columns and a valid gap for each direction.",
                true,
            );
            return;
        }
        let (columns, rows) = (columns as u32, rows as u32);
        let count = columns * rows;
        if !self.can_repeat(count) {
            return;
        }
        let [_, _, visual_w, visual_h] =
            card_art::rotated_bounds([x, y, w, h], card_art::rotation(&self.layer()));
        let (step_x, step_y) = (visual_w + gap_x, visual_h + gap_y);
        let copies = (1..count)
            .map(|offset| {
                let new_x = x + f64::from(offset % columns) * step_x;
                let new_y = y + f64::from(offset / columns) * step_y;
                ([new_x, new_y], None)
            })
            .collect();
        self.repeat_layer(copies);
    }

    fn repeat_radial(&mut self) {
        let Some([x, y, w, h]) = self
            .movable_bounds(self.selection.active)
            .filter(|_| !self.selection.multiple())
        else {
            return;
        };
        let fields = [
            "designer-radial-count",
            "designer-radial-sweep",
            "designer-radial-x",
            "designer-radial-y",
        ]
        .map(input);
        let [count, sweep, pivot_x, pivot_y] =
            fields.each_ref().map(|field| field.value_as_number());
        if fields.iter().any(|field| !field.check_validity())
            || !count.is_finite()
            || !sweep.is_finite()
            || sweep == 0.0
        {
            notice(
                "Enter an instance count, a nonzero sweep and a valid centre.",
                true,
            );
            return;
        }
        let count = count as u32;
        if !self.can_repeat(count) {
            return;
        }
        let (width, height) = self.template.dimensions();
        let pivot_x = if pivot_x.is_nan() {
            width / 2.0
        } else {
            pivot_x
        };
        let pivot_y = if pivot_y.is_nan() {
            height / 2.0
        } else {
            pivot_y
        };
        let relative = [x + w / 2.0 - pivot_x, y + h / 2.0 - pivot_y];
        let layer = self.layer();
        let rotate_copies =
            card_art::can_transform(&layer) && input("designer-radial-rotate").checked();
        let angle = card_art::rotation(&layer);
        // A full turn wraps around. An arc includes the last endpoint.
        let step = sweep
            / f64::from(if sweep.abs() == 360.0 {
                count
            } else {
                count - 1
            });
        let copies = (1..count)
            .map(|offset| {
                let turn = f64::from(offset) * step;
                let [dx, dy] = card_art::rotate(relative, turn);
                let rotation = rotate_copies.then_some((angle + turn) % 360.0);
                ([pivot_x + dx - w / 2.0, pivot_y + dy - h / 2.0], rotation)
            })
            .collect();
        self.repeat_layer(copies);
    }

    fn can_repeat(&self, count: u32) -> bool {
        if count < 2 || self.template.len() + count - 1 > MAX_LAYERS {
            notice(
                "Choose at least two instances and keep the card within 250 layers.",
                true,
            );
            return false;
        }
        true
    }

    fn repeat_layer(&mut self, copies: Vec<([f64; 2], Option<f64>)>) {
        if copies
            .iter()
            .any(|(point, _)| point.iter().any(|n| !(-MAX_SIZE..=MAX_SIZE).contains(n)))
        {
            notice(
                "The repeat would place a copy outside the layer position range.",
                true,
            );
            return;
        }
        self.end_inline(true);
        let before = self.snapshot();
        let index = self.selection.active;
        for (offset, ([x, y], rotation)) in copies.into_iter().enumerate() {
            let copy = self.template.duplicate(index + offset as u32);
            let layer = self.template.layer(copy).unwrap();
            layer.set("LocationX", &fine(x).to_string());
            layer.set("LocationY", &fine(y).to_string());
            if let Some(rotation) = rotation {
                layer.set_art(card_art::ANGLE, &fine(rotation).to_string());
            }
        }
        self.changed(before);
    }

    /// Move the selected layer to `to` in the stack. The card stays at 0.
    fn arrange(&mut self, to: u32) {
        let from = self.selection.active;
        if self.selection.multiple()
            || from == 0
            || to == 0
            || to >= self.template.len()
            || to == from
        {
            return;
        }
        self.end_inline(true);
        let before = self.snapshot();
        self.template.move_layer(from, to);
        self.selection = Selection::single(to);
        self.changed(before);
    }

    fn toggle_lock(&mut self, index: u32) {
        let Some(layer) = self.template.layer(index) else {
            return;
        };
        if index == 0 || layer.kind() == Kind::Unsupported {
            return;
        }
        let before = self.snapshot();
        layer.set(
            "Locked",
            if is_true(&layer, "Locked") {
                "False"
            } else {
                "True"
            },
        );
        self.changed(before);
    }

    fn delete_selected(&mut self) -> bool {
        if self.selection.active == 0 {
            return false;
        }
        self.end_inline(false);
        let before = self.snapshot();
        let first = *self.selection.layers.first().unwrap();
        for index in self.selection.layers.iter().rev() {
            self.template.delete(*index);
        }
        self.selection = Selection::single(first.min(self.template.len() - 1));
        self.changed(before);
        true
    }

    fn align(&mut self, edge: &str) {
        if self.busy || self.drag.is_some() {
            return;
        }
        let Some(frame) = self.alignment_frame() else {
            return;
        };
        let (axis, fraction) = match edge {
            "left" => (0, 0.0),
            "center" => (0, 0.5),
            "right" => (0, 1.0),
            "top" => (1, 0.0),
            "middle" => (1, 0.5),
            "bottom" => (1, 1.0),
            _ => return,
        };
        let guide = frame[axis] + fraction * frame[axis + 2];
        let mut moves = Vec::new();
        for (index, bounds) in self.movable_selection() {
            let visual = self.visual_bounds(index, bounds);
            let offset = visual[axis] - bounds[axis];
            let position = fine(guide - offset - fraction * visual[axis + 2]);
            if !(-MAX_SIZE..=MAX_SIZE).contains(&position) {
                notice(
                    "Aligning here would move a layer outside the allowed position range.",
                    true,
                );
                return;
            }
            if position != bounds[axis] {
                moves.push((index, position));
            }
        }
        if !moves.is_empty() {
            let before = self.snapshot();
            for (index, position) in moves {
                self.template
                    .layer(index)
                    .unwrap()
                    .set(BOUNDS[axis], &position.to_string());
            }
            self.changed(before);
        }
    }

    fn alignment_frame(&self) -> Option<[f64; 4]> {
        if !self.selection.multiple() {
            self.movable_bounds(self.selection.active)?;
            let (width, height) = self.template.dimensions();
            return Some([0.0, 0.0, width, height]);
        }
        let layers: Vec<_> = self
            .selection
            .layers
            .iter()
            .filter_map(|&index| {
                let (bounds, locked) = self.layer_bounds(index)?;
                Some((self.visual_bounds(index, bounds), locked))
            })
            .collect();
        if layers.len() < 2 || layers.iter().all(|&(_, locked)| locked) {
            return None;
        }
        enclosing_bounds(layers.into_iter().map(|(bounds, _)| bounds))
    }

    fn layer_bounds(&self, index: u32) -> Option<([f64; 4], bool)> {
        let layer = self.template.layer(index)?;
        if index == 0 || layer.kind() == Kind::Unsupported {
            return None;
        }
        Some((layer.bounds()?, is_true(&layer, "Locked")))
    }

    fn visual_bounds(&self, index: u32, bounds: [f64; 4]) -> [f64; 4] {
        let layer = self.template.layer(index).unwrap();
        card_art::rotated_bounds(bounds, card_art::rotation(&layer))
    }

    fn movable_bounds(&self, index: u32) -> Option<[f64; 4]> {
        let (bounds, locked) = self.layer_bounds(index)?;
        (!locked).then_some(bounds)
    }

    fn movable_selection(&self) -> Vec<(u32, [f64; 4])> {
        self.selection
            .layers
            .iter()
            .filter_map(|&index| self.movable_bounds(index).map(|bounds| (index, bounds)))
            .collect()
    }

    fn nudge(&mut self, dx: f64, dy: f64) -> bool {
        let layers = self.movable_selection();
        if layers.is_empty() {
            return false;
        }
        let now = js_sys::Date::now();
        let repeat =
            !self.history.undo.is_empty() && self.nudged.is_some_and(|at| now - at < NUDGE_MS);
        let before = (!repeat).then(|| self.snapshot());
        let mut changed = false;
        let delta = clamp_delta(layers.iter().map(|&(_, bounds)| bounds), [dx, dy]);
        for (index, bounds) in layers {
            let pending = moved_bounds(bounds, delta, self.selection.multiple());
            changed |= pending != bounds;
            update_bounds(&self.template.layer(index).unwrap(), bounds, pending);
        }
        if changed {
            self.commit(before);
            self.nudged = Some(now);
        }
        true
    }

    fn set_zoom(&mut self, zoom: Option<f64>) {
        if self.drag.is_none() {
            self.zoom = zoom;
            self.draw();
        }
    }

    /// Step to the next zoom level above or below what is shown now.
    fn zoom_step(&mut self, larger: bool) {
        let (width, _) = self.template.dimensions();
        let shown =
            element("designer-card").get_bounding_client_rect().width() / (width * PX_PER_MM);
        let next = if larger {
            ZOOMS.into_iter().find(|zoom| *zoom > shown * 1.01)
        } else {
            ZOOMS.into_iter().rev().find(|zoom| *zoom < shown * 0.99)
        };
        if let Some(zoom) = next {
            self.set_zoom(Some(zoom));
        }
    }

    /// Type into a text layer where it sits on the card.
    fn begin_inline(&mut self, index: u32) {
        let Some(layer) = self.template.layer(index) else {
            return;
        };
        let Some(bounds) = layer.bounds().filter(|_| layer.kind() == Kind::Text) else {
            return;
        };
        self.editing = Some(index);
        self.draw();
        let field = input("designer-inline");
        let dimensions @ (width, _) = self.template.dimensions();
        place(&field, bounds, dimensions);
        orient(&field, &layer);
        text_style(&field, &layer, width);
        field.set_value(&layer.get("Text"));
        field.set_hidden(false);
        field.focus().unwrap_or_default();
        field.select();
    }

    fn end_inline(&mut self, commit: bool) {
        let Some(index) = self.editing.take() else {
            return;
        };
        let field = input("designer-inline");
        let value = field.value();
        field.set_hidden(true);
        match self.template.layer(index) {
            Some(layer) if commit && value != layer.get("Text") => {
                let before = self.snapshot();
                layer.set("Text", &value);
                self.changed(before);
            }
            _ => self.draw(),
        }
    }

    fn update_text_background(&mut self, update: impl FnOnce(u32) -> u32) {
        let layer = self.layer();
        if self.selection.multiple() || !layer.kind().is_text() {
            return;
        }
        let current = argb(&layer.get("BackColour"), 0);
        let next = update(current);
        if next != current {
            let before = self.snapshot();
            layer.set("BackColour", &(next as i32).to_string());
            self.changed(before);
        }
    }

    fn update_corners(&mut self) {
        let layer = self.layer();
        if !layer.supports_corners() {
            return;
        }
        let previous = self.template.corners(&layer);
        let settings =
            if let Some(style) = CornerStyle::parse(&select("designer-corner-style").value()) {
                let field = input("designer-corner-size");
                let size = field.value_as_number();
                if !field.check_validity() || !size.is_finite() {
                    self.render_inspector();
                    notice("Enter a corner size between 0.01 and 500 mm.", true);
                    return;
                }
                let value = input("designer-corner-fill").value();
                let Ok(rgb) = u32::from_str_radix(value.trim_start_matches('#'), 16) else {
                    return;
                };
                Some(Corners { style, size, rgb })
            } else {
                None
            };
        if settings != previous {
            let before = self.snapshot();
            self.template.set_corners(&layer, settings);
            if let Err(error) = self.template.corner_image(&layer) {
                self.template.set_corners(&layer, previous);
                self.render_inspector();
                notice(&error, true);
                return;
            }
            self.changed(before);
        }
    }

    fn update_property(&mut self, property: &str, value: &str) {
        let layer = self.layer();
        if !self.selection.multiple() && !is_true(&layer, "Locked") && layer.get(property) != value
        {
            let before = self.snapshot();
            layer.set(property, value);
            self.changed(before);
        }
    }

    fn update_art(&mut self, property: &str, value: &str) {
        let layer = self.layer();
        if !self.selection.multiple() && !is_true(&layer, "Locked") && layer.art(property) != value
        {
            let before = self.snapshot();
            layer.set_art(property, value);
            self.changed(before);
        }
    }

    fn update_fractal(&mut self) {
        let layer = self.layer();
        if self.selection.multiple() || !layer.is_fractal() || is_true(&layer, "Locked") {
            return;
        }
        let source = FRACTAL_INPUTS.map(|id| {
            if id == "designer-fractal-rules" {
                fractal_rules().value()
            } else {
                input(id).value()
            }
        });
        if let Err(error) = card_art::validate_fractal(source.clone()) {
            notice(&error, true);
            return;
        }
        if source != card_art::FRACTAL_FIELDS.map(|name| layer.art(name)) {
            let before = self.snapshot();
            for (name, value) in card_art::FRACTAL_FIELDS.into_iter().zip(source) {
                layer.set_art(name, &value);
            }
            self.changed(before);
        } else {
            self.preview_notice();
        }
    }

    fn save_project(&mut self) -> Result<(), String> {
        self.cancel_drag();
        self.end_inline(true);
        let bytes = self.template.save_project()?;
        save_file(
            &bytes,
            &design_filename("tusk"),
            "application/xml;charset=utf-16",
        )?;
        self.history.saved = self.history.revision;
        Ok(())
    }

    fn finish_export(&mut self, lossy: bool, message: &str) {
        if !lossy {
            self.history.saved = self.history.revision;
        }
        if self.dirty() {
            notice(
                &format!("{message} Save the Tusk design to keep the artwork editable."),
                false,
            );
        } else {
            notice(message, false);
        }
    }

    fn export(&mut self, as_zip: bool, message: &'static str) {
        self.cancel_drag();
        self.end_inline(true);
        let template = self.template.snapshot();
        let lossy = template.loses_tusk_data();
        let name = design_filename("xml");
        self.set_busy(true);
        spawn_local(async move {
            let result = template.export().await.and_then(|bytes| {
                if as_zip {
                    download_zip(&bytes, &name)
                } else {
                    save_file(&bytes, &name, "application/xml;charset=utf-16")
                }
            });
            edit(|editor| {
                editor.set_busy(false);
                match result {
                    Ok(()) => editor.finish_export(lossy, message),
                    Err(error) => notice(&error, true),
                }
            });
        });
    }

    fn save_as(&mut self) {
        let Some(picker) = save_picker().filter(|_| !self.busy) else {
            return;
        };
        self.cancel_drag();
        self.end_inline(true);
        let template = self.template.snapshot();
        let lossy = template.loses_tusk_data();
        let options = serde_json::json!({
            "suggestedName": design_filename("xml"),
            "types": [{"description": "Net2 XML template", "accept": {"application/xml": [".xml"]}}],
            "excludeAcceptAllOption": true,
        });
        let options = js_sys::JSON::parse(&options.to_string()).unwrap();
        let selection = match picker.call1(&web_sys::window().unwrap(), &options) {
            Ok(selection) => selection,
            Err(error) => {
                return notice(
                    &save_error("Could not open the Save As dialog", error),
                    true,
                );
            }
        };
        self.set_busy(true);
        spawn_local(async move {
            let result = write_xml(selection.unchecked_into(), template).await;
            edit(|editor| {
                editor.set_busy(false);
                match result {
                    Ok(true) => editor.finish_export(lossy, "XML saved."),
                    Ok(false) => notice("Save cancelled.", false),
                    Err(error) => notice(&error, true),
                }
            });
        });
    }

    /// Card millimetres per client pixel, from the card's top-left corner.
    fn card_metrics(&self) -> Option<([f64; 2], [f64; 2])> {
        let rect = element("designer-card").get_bounding_client_rect();
        let (width, height) = self.template.dimensions();
        (rect.width() > 0.0 && rect.height() > 0.0).then(|| {
            (
                [rect.left(), rect.top()],
                [width / rect.width(), height / rect.height()],
            )
        })
    }

    /// The card's edges and centre, and every other layer's.
    fn snap_targets(&self) -> [Vec<f64>; 2] {
        let (width, height) = self.template.dimensions();
        let mut targets = [
            vec![0.0, width / 2.0, width],
            vec![0.0, height / 2.0, height],
        ];
        for i in 1..self.template.len() {
            let layer = self.template.layer(i).unwrap();
            if self.selection.contains(i) || layer.kind() == Kind::Unsupported {
                continue;
            }
            if let Some(bounds) = layer.bounds() {
                let [x, y, w, h] = card_art::rotated_bounds(bounds, card_art::rotation(&layer));
                targets[0].extend([x, x + w / 2.0, x + w]);
                targets[1].extend([y, y + h / 2.0, y + h]);
            }
        }
        targets
    }

    fn start_drag(&mut self, event: &PointerEvent) {
        if self.busy || self.drag.is_some() || event.button() != 0 {
            return;
        }
        let Some(target) = event_element(event) else {
            return;
        };
        if target.id() == "designer-inline" {
            return;
        }
        self.end_inline(true);
        let Some((origin, scale)) = self.card_metrics() else {
            return;
        };
        let start = [
            (event.client_x() - origin[0]) * scale[0],
            (event.client_y() - origin[1]) * scale[1],
        ];
        let gesture = if self.tool != "move" {
            Gesture::Create
        } else if let Some(handle) = target.get_attribute("data-handle") {
            Gesture::Resize(handle_direction(&handle))
        } else {
            // A press on the pasteboard selects the card, which is a deselect.
            let index = index_in(&target, "data-layer").unwrap_or(0);
            if (event.ctrl_key() || event.meta_key()) && index != 0 {
                self.select(index, true, false);
                event.prevent_default();
                return;
            }
            if !self.selection.contains(index) {
                self.select_layer(index);
            }
            if self.movable_bounds(index).is_none() {
                return;
            }
            Gesture::Move
        };
        if matches!(gesture, Gesture::Resize(_))
            && self.movable_bounds(self.selection.active).is_none()
        {
            return;
        }
        if element("designer-stage")
            .set_pointer_capture(event.pointer_id())
            .is_err()
        {
            return;
        }
        // Alt-drag moves a copy and leaves the original, as in an image editor.
        let mut before = None;
        let group_move = gesture == Gesture::Move && self.selection.multiple();
        if gesture == Gesture::Move
            && !group_move
            && event.alt_key()
            && self.template.len() < MAX_LAYERS
        {
            before = Some(self.snapshot());
            self.selection = Selection::single(self.template.duplicate(self.selection.active));
            self.render();
        }
        let group = if group_move {
            self.movable_selection()
        } else {
            Vec::new()
        };
        let original = match gesture {
            Gesture::Create => [start[0], start[1], 0.0, 0.0],
            _ => enclosing_bounds(group.iter().map(|&(_, bounds)| bounds))
                .unwrap_or_else(|| self.layer().bounds().unwrap()),
        };
        let angle = card_art::rotation(&self.layer());
        let visual = enclosing_bounds(
            group
                .iter()
                .map(|&(index, bounds)| self.visual_bounds(index, bounds)),
        )
        .unwrap_or_else(|| card_art::rotated_bounds(original, angle));
        self.drag = Some(Drag {
            pointer: event.pointer_id(),
            gesture,
            angle,
            origin,
            scale,
            start,
            original,
            visual,
            pending: original,
            group,
            targets: self.snap_targets(),
            before,
            moved: false,
        });
        event.prevent_default();
    }

    fn move_drag(&mut self, event: &PointerEvent) {
        let dimensions = self.template.dimensions();
        let aspect_locked = input("designer-aspect").checked();
        let Some(drag) = self
            .drag
            .as_mut()
            .filter(|drag| drag.pointer == event.pointer_id())
        else {
            return;
        };
        let point = drag.point(event);
        let mut delta = [point[0] - drag.start[0], point[1] - drag.start[1]];
        let pixels = [delta[0] / drag.scale[0], delta[1] / drag.scale[1]];
        if !drag.moved && pixels[0].hypot(pixels[1]) < DRAG_PX {
            return;
        }
        drag.moved = true;
        let rotated_resize = matches!(drag.gesture, Gesture::Resize(_)) && drag.angle != 0.0;
        if rotated_resize {
            delta = card_art::rotate(delta, -drag.angle);
            drag.pending = drag.original;
        }
        let threshold = drag.scale.map(|scale| scale * SNAP_PX);
        // Ctrl or Cmd turns snapping off while held.
        let snapping = !(event.ctrl_key() || event.meta_key() || rotated_resize);
        let centred = event.alt_key();
        let mut guides = [None, None];
        match drag.gesture {
            Gesture::Move => {
                // Shift keeps the move to whichever axis has moved further.
                if event.shift_key() {
                    delta[usize::from(pixels[0].abs() >= pixels[1].abs())] = 0.0;
                }
                for axis in 0..2 {
                    let size = drag.visual[axis + 2];
                    let edge = drag.visual[axis] + delta[axis];
                    let mut position = drag.original[axis] + delta[axis];
                    if snapping
                        && !(event.shift_key() && delta[axis] == 0.0)
                        && let Some((offset, guide)) = snap(
                            &[edge, edge + size / 2.0, edge + size],
                            &drag.targets[axis],
                            threshold[axis],
                        )
                    {
                        position += offset;
                        guides[axis] = Some(guide);
                    }
                    drag.pending[axis] = if !drag.group.is_empty() {
                        position
                    } else if delta[axis] == 0.0 && guides[axis].is_none() {
                        drag.original[axis]
                    } else {
                        hundredths(position.clamp(-MAX_SIZE, MAX_SIZE))
                    };
                }
                if !drag.group.is_empty() {
                    let requested = drag.group_delta();
                    let delta =
                        clamp_delta(drag.group.iter().map(|&(_, bounds)| bounds), requested);
                    for axis in 0..2 {
                        drag.pending[axis] = drag.original[axis] + delta[axis];
                        if (delta[axis] - requested[axis]).abs() > 0.005 {
                            guides[axis] = None;
                        }
                    }
                }
            }
            Gesture::Resize(direction) if event.shift_key() || aspect_locked => {
                let [_, _, width, height] = drag.original;
                // Alt resizes about the centre, so each edge moves half as far.
                let factor = if centred { 2.0 } else { 1.0 };
                let outward = [
                    delta[0] * direction[0] * factor,
                    delta[1] * direction[1] * factor,
                ];
                let scale = if direction[0] == 0.0 {
                    (height + outward[1]) / height
                } else if direction[1] == 0.0 {
                    (width + outward[0]) / width
                } else {
                    // Project the pointer motion onto the diagonal where the aspect ratio is fixed.
                    1.0 + (outward[0] * width + outward[1] * height)
                        / (width * width + height * height)
                };
                let size = proportional_size([width, height], scale);
                for axis in 0..2 {
                    let (start, old) = (drag.original[axis], drag.original[axis + 2]);
                    drag.pending[axis] = if centred || direction[axis] == 0.0 {
                        fine(start + (old - size[axis]) / 2.0)
                    } else if direction[axis] < 0.0 {
                        fine(start + old - size[axis])
                    } else {
                        start
                    };
                    drag.pending[axis + 2] = size[axis];
                }
            }
            Gesture::Resize(direction) => {
                for axis in 0..2 {
                    let side = direction[axis];
                    if side == 0.0 {
                        continue;
                    }
                    let (start, old) = (drag.original[axis], drag.original[axis + 2]);
                    let edge = if side < 0.0 { start } else { start + old };
                    let mut moved_to = edge + delta[axis];
                    if snapping
                        && let Some((offset, guide)) =
                            snap(&[moved_to], &drag.targets[axis], threshold[axis])
                    {
                        moved_to += offset;
                        guides[axis] = Some(guide);
                    }
                    let change = moved_to - edge;
                    if change == 0.0 {
                        drag.pending[axis] = start;
                        drag.pending[axis + 2] = old;
                        continue;
                    }
                    let (mut low, mut high) = (start, start + old);
                    if side < 0.0 {
                        low += change;
                        if centred {
                            high -= change;
                        }
                    } else {
                        high += change;
                        if centred {
                            low -= change;
                        }
                    }
                    if high - low < MIN_SIZE {
                        if centred {
                            let middle = start + old / 2.0;
                            (low, high) = (middle - MIN_SIZE / 2.0, middle + MIN_SIZE / 2.0);
                        } else if side < 0.0 {
                            low = high - MIN_SIZE;
                        } else {
                            high = low + MIN_SIZE;
                        }
                    }
                    drag.pending[axis] = if low == start {
                        start
                    } else {
                        hundredths(low.clamp(-MAX_SIZE, MAX_SIZE))
                    };
                    drag.pending[axis + 2] = hundredths(high - low).clamp(MIN_SIZE, MAX_SIZE);
                }
            }
            Gesture::Create => {
                let mut end = point;
                for axis in 0..2 {
                    if snapping
                        && let Some((offset, guide)) =
                            snap(&[end[axis]], &drag.targets[axis], threshold[axis])
                    {
                        end[axis] += offset;
                        guides[axis] = Some(guide);
                    }
                }
                let mut size = [end[0] - drag.start[0], end[1] - drag.start[1]];
                // Shift draws a square.
                if event.shift_key() {
                    let side = size[0].abs().max(size[1].abs());
                    size = [side.copysign(size[0]), side.copysign(size[1])];
                }
                for axis in 0..2 {
                    drag.pending[axis] =
                        hundredths(drag.start[axis].min(drag.start[axis] + size[axis]));
                    drag.pending[axis + 2] = hundredths(size[axis].abs()).clamp(MIN_SIZE, MAX_SIZE);
                }
            }
        }
        if rotated_resize {
            let [x, y, w, h] = drag.original;
            let [left, top, width, height] = drag.pending;
            let [dx, dy] = card_art::rotate(
                [left - x + (width - w) / 2.0, top - y + (height - h) / 2.0],
                drag.angle,
            );
            drag.pending[0] = fine((x + (w - width) / 2.0 + dx).clamp(-MAX_SIZE, MAX_SIZE));
            drag.pending[1] = fine((y + (h - height) / 2.0 + dy).clamp(-MAX_SIZE, MAX_SIZE));
        }
        let (gesture, pending) = (drag.gesture, drag.pending);
        if gesture == Gesture::Create {
            let marquee = element("designer-marquee");
            place(&marquee, pending, dimensions);
            marquee.set_hidden(false);
        } else if drag.group.is_empty() {
            place_drag_layer(self.selection.active, pending, dimensions);
            place(&element("designer-selection"), pending, dimensions);
        } else {
            let delta = drag.group_delta();
            for &(index, bounds) in &drag.group {
                place_drag_layer(index, translated(bounds, delta), dimensions);
            }
        }
        show_guides(guides, dimensions);
        let [x, y, width, height] = pending;
        readout(
            event,
            &if gesture == Gesture::Move {
                format!("X {x:.2}  Y {y:.2} mm")
            } else {
                format!("W {width:.2}  H {height:.2} mm")
            },
        );
    }

    fn finish_drag(&mut self, event: &PointerEvent, commit: bool) {
        let Some(mut drag) = self.drag.take_if(|drag| drag.pointer == event.pointer_id()) else {
            return;
        };
        hide_overlays();
        if drag.gesture == Gesture::Create {
            if commit {
                let key = self.tool;
                // A click places a layer of the usual size; a drag sets its box.
                let placement = if drag.moved && drag.pending[2] >= 1.0 && drag.pending[3] >= 1.0 {
                    Placement::Rect(drag.pending)
                } else {
                    Placement::At(drag.start)
                };
                self.set_tool("move");
                if self.add_layer(key, placement) {
                    match key {
                        "text" => self.begin_inline(self.selection.active),
                        "image" => input("designer-image-file").click(),
                        _ => {}
                    }
                }
            }
            return;
        }
        if commit && drag.moved && drag.pending != drag.original {
            let before = drag.before.take().unwrap_or_else(|| self.snapshot());
            if drag.group.is_empty() {
                update_bounds(&self.layer(), drag.original, drag.pending);
            } else {
                let delta = drag.group_delta();
                for (index, bounds) in drag.group {
                    let layer = self.template.layer(index).unwrap();
                    update_bounds(&layer, bounds, translated(bounds, delta));
                }
            }
            self.changed(before);
        } else if let Some(before) = drag.before {
            // An Alt-click that never moved leaves no copy behind.
            self.template = before.template;
            self.selection = before.selection;
            self.render();
        } else {
            self.draw();
        }
    }

    fn cancel_drag(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        element("designer-stage")
            .release_pointer_capture(drag.pointer)
            .unwrap_or_default();
        hide_overlays();
        if let Some(before) = drag.before {
            self.template = before.template;
            self.selection = before.selection;
            self.render();
        } else {
            self.draw();
        }
    }

    /// Keyboard shortcuts, as an image editor has them. True if handled.
    fn shortcut(&mut self, event: &KeyboardEvent, key: &str) -> bool {
        if self.busy {
            return false;
        }
        if self.drag.is_some() {
            if key == "escape" {
                self.cancel_drag();
                return true;
            }
            return false;
        }
        let shift = event.shift_key();
        if event.ctrl_key() || event.meta_key() {
            match key {
                "a" if !shift => self.select_all(),
                "z" => self.step_history(!shift),
                "y" if !shift => self.step_history(false),
                "j" => self.duplicate(),
                "0" => self.set_zoom(None),
                "1" => self.set_zoom(Some(1.0)),
                "=" | "+" => self.zoom_step(true),
                "-" | "_" => self.zoom_step(false),
                // By position, so Shift and keyboard layouts do not matter.
                _ => match event.code().as_str() {
                    "BracketRight" if shift => self.arrange(self.template.len() - 1),
                    "BracketRight" => self.arrange(self.selection.active + 1),
                    "BracketLeft" if shift => self.arrange(1),
                    "BracketLeft" => self.arrange(self.selection.active.saturating_sub(1)),
                    _ => return false,
                },
            }
            return true;
        }
        let step = if shift { 1.0 } else { 0.1 };
        match key {
            "arrowleft" => self.nudge(-step, 0.0),
            "arrowright" => self.nudge(step, 0.0),
            "arrowup" => self.nudge(0.0, -step),
            "arrowdown" => self.nudge(0.0, step),
            "delete" | "backspace" => self.delete_selected(),
            "escape" if self.tool != "move" => {
                self.set_tool("move");
                true
            }
            "escape" if self.selection.active != 0 => {
                self.select_layer(0);
                true
            }
            "enter" if !self.selection.multiple() && self.layer().kind() == Kind::Text => {
                self.begin_inline(self.selection.active);
                true
            }
            _ => match TOOLS.iter().find(|tool| tool.shortcut == key) {
                Some(tool) if !shift => {
                    self.set_tool(tool.key);
                    true
                }
                _ => false,
            },
        }
    }
}

#[derive(Clone, Copy)]
enum FileAction {
    Template,
    Image,
    Portrait,
}

async fn read_file(file: &File, maximum: usize) -> Result<Uint8Array, String> {
    if file.size() > maximum as f64 {
        return Err(format!(
            "Choose a file no larger than {} MB.",
            maximum / 1024 / 1024
        ));
    }
    file.array_buffer()
        .await
        .map(|buffer| Uint8Array::new(&buffer))
        .map_err(|_| "Could not read the file. Choose it again.".into())
}

async fn load_file(file: File, action: FileAction) {
    if matches!(action, FileAction::Template) {
        let result = read_file(&file, MAX_XML_BYTES)
            .await
            .and_then(|bytes| Template::open(&bytes.to_vec()));
        edit(|editor| {
            editor.set_busy(false);
            match result {
                Ok(template) => editor.replace(template, stem(&file.name())),
                Err(error) => notice(&error, true),
            }
        });
        return;
    }
    let result = async {
        let data = read_file(&file, MAX_IMAGE_BYTES).await?;
        let image = match action {
            FileAction::Image => PreviewImage::artwork(&data).await?,
            FileAction::Portrait => PreviewImage::new(&data)?,
            FileAction::Template => unreachable!(),
        };
        Ok::<_, String>((data, image))
    }
    .await;
    edit(|editor| {
        editor.set_busy(false);
        match (action, result) {
            (_, Err(error)) => notice(&error, true),
            (FileAction::Image, Ok((data, image))) => {
                let layer = editor.layer();
                let before = editor.snapshot();
                match editor
                    .template
                    .set_image(&layer, &data, image, stem(&file.name()))
                {
                    Ok(()) => editor.changed(before),
                    Err(error) => notice(&error, true),
                }
            }
            (FileAction::Portrait, Ok((_, image))) => {
                editor.portrait = Some(image);
                disabled("designer-clear-photo", false);
                editor.draw();
                editor.preview_notice();
            }
            (FileAction::Template, Ok(_)) => unreachable!(),
        }
    });
}

fn on_change(id: &str, f: impl FnMut() + 'static) {
    let callback = Closure::<dyn FnMut()>::new(f);
    element(id).set_onchange(Some(callback.as_ref().unchecked_ref()));
    callback.forget();
}

fn design_filename(extension: &str) -> String {
    let name = input("designer-name").value();
    let name = name.trim();
    let name = name
        .rsplit_once('.')
        .filter(|&(_, suffix)| {
            suffix.eq_ignore_ascii_case("xml") || suffix.eq_ignore_ascii_case("tusk")
        })
        .map_or(name, |(name, _)| name);
    let name = if name.is_empty() {
        "Untitled card"
    } else {
        name
    };
    format!("{name}.{extension}")
}

fn download_zip(xml: &[u8], name: &str) -> Result<(), String> {
    // A template name must stay a single filename when extracted.
    let name = name.replace(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c), "_");
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let bytes = archive
        .start_file(&name, options)
        .and_then(|()| archive.write_all(xml).map_err(Into::into))
        .and_then(|()| archive.finish())
        .map_err(|error| format!("Could not create the ZIP file. {error}"))?
        .into_inner();
    save_file(&bytes, &format!("{}.zip", stem(&name)), "application/zip")
}

fn save_picker() -> Option<Function> {
    let window = web_sys::window()?;
    Reflect::get(&window, &"showSaveFilePicker".into())
        .ok()?
        .dyn_into()
        .ok()
}

fn save_error(action: &str, error: JsValue) -> String {
    if let Some(error) = error.dyn_ref::<DomException>() {
        return format!("{action}. {} ({})", error.message(), error.name());
    }
    if let Some(error) = error.dyn_ref::<js_sys::Error>() {
        return format!("{action}. {}", String::from(error.message()));
    }
    format!("{action}.")
}

async fn write_xml(selection: Promise, template: Template) -> Result<bool, String> {
    let handle: FileSystemFileHandle = match selection.await {
        Ok(handle) => handle.unchecked_into(),
        Err(error)
            if error
                .dyn_ref::<DomException>()
                .is_some_and(|e| e.name() == "AbortError") =>
        {
            return Ok(false);
        }
        Err(error) => return Err(save_error("Could not choose a file for saving", error)),
    };
    let bytes = template.export().await?;
    let stream: FileSystemWritableFileStream = handle
        .create_writable()
        .await
        .map_err(|error| save_error("Could not open the selected file for writing", error))?
        .unchecked_into();
    if let Err(error) = async {
        stream
            .write_with_js_u8_array(&Uint8Array::from(bytes.as_slice()))?
            .await
    }
    .await
    {
        let _ = stream.abort().await;
        return Err(save_error("Could not write the XML file", error));
    }
    stream
        .close()
        .await
        .map_err(|error| save_error("Could not finish saving the XML file", error))?;
    Ok(true)
}

fn keyboard_key(event: &Event) -> Option<(&KeyboardEvent, String)> {
    let keyboard = event.dyn_ref::<KeyboardEvent>()?;
    let key = Reflect::get(event, &"key".into()).ok()?.as_string()?;
    Some((keyboard, key))
}

pub fn setup() {
    EDITOR.with_borrow_mut(|slot| *slot = Some(Editor::new()));
    edit(|editor| {
        editor.set_tool("move");
        editor.render();
    });

    for (button, picker, action) in [
        ("designer-open", "designer-file", FileAction::Template),
        ("designer-image", "designer-image-file", FileAction::Image),
        (
            "designer-photo",
            "designer-photo-file",
            FileAction::Portrait,
        ),
    ] {
        on_click(button, move || input(picker).click());
        on_change(picker, move || {
            let field = input(picker);
            let Some(file) = field.files().and_then(|files| files.get(0)) else {
                return;
            };
            field.set_value("");
            edit(|editor| {
                if editor.busy {
                    return;
                }
                editor.cancel_drag();
                editor.end_inline(true);
                editor.set_busy(true);
                spawn_local(load_file(file, action));
            });
        });
    }

    on_click("designer-new", || {
        edit(|editor| editor.replace(Template::blank(), "Untitled card"));
    });
    on_click("designer-save-project", || {
        edit(|editor| match editor.save_project() {
            Ok(()) => notice("Editable Tusk design downloaded.", false),
            Err(error) => notice(&error, true),
        });
    });
    for (button, as_zip, message) in [
        (
            "designer-export",
            false,
            "XML download requested. Check your browser’s downloads.",
        ),
        (
            "designer-export-zip",
            true,
            "ZIP download requested. Extract the XML file before importing it into Net2.",
        ),
    ] {
        on_click(button, move || {
            edit(|editor| editor.export(as_zip, message));
        });
    }
    if save_picker().is_some() {
        element("designer-save-as").set_hidden(false);
        on_click("designer-save-as", || {
            edit(Editor::save_as);
        });
    }
    on_click("designer-undo", || {
        edit(|editor| editor.step_history(true));
    });
    on_click("designer-redo", || {
        edit(|editor| editor.step_history(false));
    });

    // The tool strip and options bar.
    for tool in TOOLS.iter() {
        let key = tool.key;
        on_click(tool.id, move || {
            edit(|editor| editor.set_tool(key));
        });
    }
    for (edge, id, _, _) in card_tools::ALIGN {
        on_click(id, move || {
            edit(|editor| editor.align(edge));
        });
    }

    // The Layers panel.
    on_click("designer-add", || {
        edit(|editor| {
            let key = if editor.tool == "move" {
                "text"
            } else {
                editor.tool
            };
            editor.add_layer(key, Placement::Default);
        });
    });
    on_click("designer-duplicate", || {
        edit(Editor::duplicate);
    });
    on_click("designer-repeat", || {
        edit(Editor::repeat_grid);
    });
    on_click("designer-radial-repeat", || {
        edit(Editor::repeat_radial);
    });
    on_click("designer-fractal-apply", || {
        edit(Editor::update_fractal);
    });
    on_change("designer-fractal-recipe", || {
        let name = select("designer-fractal-recipe").value();
        let Some((_, fields)) = card_tools::FRACTAL_RECIPES
            .iter()
            .find(|(recipe, _)| *recipe == name)
        else {
            return;
        };
        // The stroke width is the sixth input, so a recipe keeps it.
        for (id, value) in FRACTAL_INPUTS.into_iter().zip(fields) {
            if id == "designer-fractal-rules" {
                fractal_rules().set_value(value);
            } else {
                input(id).set_value(value);
            }
        }
        edit(Editor::update_fractal);
    });
    on_click("designer-forward", || {
        edit(|editor| editor.arrange(editor.selection.active + 1));
    });
    on_click("designer-backward", || {
        edit(|editor| editor.arrange(editor.selection.active.saturating_sub(1)));
    });
    on_click("designer-delete", || {
        edit(Editor::delete_selected);
    });
    let list = element("designer-layers");
    listen(&list, "click", |event| {
        let event: &MouseEvent = event.unchecked_ref();
        let Some(target) = event_element(event) else {
            return;
        };
        edit(|editor| {
            if editor.busy || editor.drag.is_some() {
                return;
            }
            if let Some(index) = index_in(&target, "data-lock") {
                editor.toggle_lock(index);
            } else if let Some(index) = index_in(&target, "data-index") {
                editor.select(
                    index,
                    event.ctrl_key() || event.meta_key(),
                    event.shift_key(),
                );
            }
        });
    });
    listen(&list, "keydown", |event| {
        let Some((event, key)) = keyboard_key(&event) else {
            return;
        };
        let handled = edit(|editor| {
            if editor.busy || editor.drag.is_some() {
                return false;
            }
            let top = editor.template.len() - 1;
            let focused = editor.selection.focused;
            let toggle = event.ctrl_key() || event.meta_key();
            if key == " " && toggle {
                editor.select(focused, true, false);
                return true;
            }
            let index = match key.as_str() {
                "ArrowUp" => (focused + 1).min(top),
                "ArrowDown" => focused.saturating_sub(1),
                "Home" => top,
                "End" => 0,
                _ => return false,
            };
            if toggle && !event.shift_key() {
                editor.selection.focused = index;
                editor.render_layers();
            } else {
                editor.select(index, false, event.shift_key());
            }
            true
        });
        if handled == Some(true) {
            event.prevent_default();
        }
    });
    // Drag rows to restack layers. The card background stays at the bottom.
    listen(&list, "dragstart", |event| {
        let event: &DragEvent = event.unchecked_ref();
        let index = event_element(event).and_then(|target| index_in(&target, "data-index"));
        let started = edit(|editor| {
            let index = index.filter(|index| {
                *index != 0 && !editor.busy && editor.drag.is_none() && !editor.selection.multiple()
            });
            editor.reordering = index;
            index.is_some()
        });
        if started != Some(true) {
            event.prevent_default();
        } else if let Some(data) = event.data_transfer() {
            data.set_effect_allowed("move");
            data.set_data("text/plain", "").unwrap_or_default();
        }
    });
    listen(&list, "dragover", |event| {
        let event: &DragEvent = event.unchecked_ref();
        if edit(|editor| editor.reordering.is_some()) == Some(true) {
            event.prevent_default();
            mark_drop(drop_point(event));
        }
    });
    listen(&list, "drop", |event| {
        let event: &DragEvent = event.unchecked_ref();
        event.prevent_default();
        let point = drop_point(event);
        mark_drop(None);
        edit(|editor| {
            let (Some(from), Some((row, above))) = (editor.reordering.take(), point) else {
                return;
            };
            let to = match (above, from < row) {
                (true, true) => row,
                (true, false) => row + 1,
                (false, true) => row - 1,
                (false, false) => row,
            };
            if editor.selection.active != from {
                editor.select_layer(from);
            }
            editor.arrange(to.clamp(1, editor.template.len() - 1));
        });
    });
    listen(&list, "dragend", |_| {
        mark_drop(None);
        edit(|editor| editor.reordering = None);
    });

    // The context menu.
    on_click("designer-edit-properties", || {
        element("designer-context")
            .hide_popover()
            .unwrap_or_default();
        element("designer-properties").focus().unwrap_or_default();
    });
    for (id, action) in [
        (
            "designer-menu-duplicate",
            Editor::duplicate as fn(&mut Editor),
        ),
        ("designer-menu-lock", |editor| {
            editor.toggle_lock(editor.selection.active)
        }),
        ("designer-menu-front", |editor| {
            editor.arrange(editor.template.len() - 1)
        }),
        ("designer-menu-forward", |editor| {
            editor.arrange(editor.selection.active + 1)
        }),
        ("designer-menu-backward", |editor| {
            editor.arrange(editor.selection.active.saturating_sub(1))
        }),
        ("designer-menu-back", |editor| editor.arrange(1)),
        ("designer-menu-delete", |editor| {
            editor.delete_selected();
        }),
    ] {
        on_click(id, move || {
            element("designer-context")
                .hide_popover()
                .unwrap_or_default();
            edit(action);
        });
    }

    on_click("designer-clear-image", || {
        edit(|editor| {
            let layer = editor.layer();
            let before = editor.snapshot();
            editor.template.clear_image(&layer);
            editor.changed(before);
        });
    });
    on_click("designer-clear-photo", || {
        edit(|editor| {
            editor.portrait = None;
            disabled("designer-clear-photo", true);
            editor.draw();
        });
    });

    // The status bar.
    on_click("designer-zoom-in", || {
        edit(|editor| editor.zoom_step(true));
    });
    on_click("designer-zoom-out", || {
        edit(|editor| editor.zoom_step(false));
    });
    on_change("designer-zoom", || {
        let zoom = select("designer-zoom").value().parse::<f64>().ok();
        edit(|editor| editor.set_zoom(zoom));
    });

    // The Properties panel.
    for (id, property) in BOUND_INPUTS.into_iter().zip(BOUNDS).chain(TEXT_INPUTS) {
        on_change(id, move || {
            edit(|editor| {
                let field = input(id);
                let layer = editor.layer();
                let value = field.value();
                let is_number = field.type_() == "number";
                if is_number && (!field.value_as_number().is_finite() || !field.check_validity()) {
                    field.set_value(&layer.get(property));
                    notice("Enter a number within the field’s range.", true);
                    return;
                }
                if value != layer.get(property) {
                    let before = editor.snapshot();
                    let axis = match property {
                        "Width" => Some(0),
                        "Height" => Some(1),
                        _ => None,
                    };
                    if let Some(axis) = axis {
                        let size = field.value_as_number();
                        if input("designer-aspect").checked()
                            && let Some([_, _, width, height]) = layer.bounds()
                        {
                            let original = [width, height];
                            let resized = proportional_size(original, size / original[axis]);
                            for (axis, dimension) in resized.into_iter().enumerate() {
                                set_dimension(&layer, axis, dimension);
                            }
                        } else {
                            set_dimension(&layer, axis, size);
                        }
                    } else {
                        layer.set(property, &value);
                    }
                    editor.changed(before);
                }
            });
        });
    }
    for (id, property) in FLAGS {
        on_change(id, move || {
            edit(|editor| {
                let before = editor.snapshot();
                editor
                    .layer()
                    .set(property, if input(id).checked() { "True" } else { "False" });
                editor.changed(before);
            });
        });
    }
    for (id, property) in [
        ("designer-align", "TextAlignment"),
        ("designer-fill", "ImageFill"),
    ] {
        on_change(id, move || {
            edit(|editor| {
                let before = editor.snapshot();
                editor.layer().set(property, &select(id).value());
                editor.changed(before);
            });
        });
    }
    on_change("designer-shape", || {
        edit(|editor| {
            let layer = editor.layer();
            let shape = select("designer-shape").value();
            if layer.kind() != Kind::Image
                || layer.is_fractal()
                || is_true(&layer, "Locked")
                || Shape::parse(&shape).is_none()
            {
                return;
            }
            let before = editor.snapshot();
            layer.set("ShapeType", &shape);
            if !layer.supports_corners() {
                editor.template.set_corners(&layer, None);
            }
            editor.changed(before);
        });
    });
    for (id, property) in [
        ("designer-clip", card_art::CLIP),
        ("designer-art-fill", card_art::FILL),
        ("designer-fractal-fill", card_art::FILL_RULE),
    ] {
        on_change(id, move || {
            edit(|editor| editor.update_art(property, &select(id).value()));
        });
    }
    for (id, property, _, _, default) in ART_NUMBERS {
        on_change(id, move || {
            edit(|editor| {
                let field = input(id);
                let value = field.value_as_number();
                if !value.is_finite() || !field.check_validity() {
                    editor.render_inspector();
                    notice("Enter a number within the field’s range.", true);
                    return;
                }
                editor.update_art(
                    property,
                    &if value == default {
                        String::new()
                    } else {
                        value.to_string()
                    },
                );
            });
        });
    }
    on_change("designer-secondary-color", || {
        let hex = input("designer-secondary-color").value();
        if let Ok(rgb) = u32::from_str_radix(hex.trim_start_matches('#'), 16) {
            edit(|editor| {
                editor.update_art(
                    card_art::SECONDARY,
                    &((0xff000000 | rgb) as i32).to_string(),
                )
            });
        }
    });
    on_change("designer-font-size", || {
        let Ok(size) = select("designer-font-size").value().parse::<u8>() else {
            return;
        };
        edit(|editor| {
            let layer = editor.layer();
            if layer.kind().is_text()
                && !editor.selection.multiple()
                && FONT_SIZES.contains(&size)
                && font_size(&layer) != f64::from(size)
            {
                let before = editor.snapshot();
                layer.set("FontSize", &size.to_string());
                editor.changed(before);
            }
        });
    });
    for id in [
        "designer-corner-style",
        "designer-corner-size",
        "designer-corner-fill",
    ] {
        on_change(id, || {
            edit(Editor::update_corners);
        });
    }
    on_change("designer-field", || {
        edit(|editor| {
            let before = editor.snapshot();
            editor
                .layer()
                .set_live_key(&select("designer-field").value());
            editor.changed(before);
        });
    });
    on_change("designer-color", || {
        edit(|editor| {
            let value = input("designer-color").value();
            if let Ok(rgb) = u32::from_str_radix(value.trim_start_matches('#'), 16) {
                let before = editor.snapshot();
                editor
                    .layer()
                    .set("ForeColour", &((0xff000000 | rgb) as i32).to_string());
                editor.changed(before);
            }
        });
    });
    on_change("designer-outline-width", || {
        edit(|editor| {
            let field = input("designer-outline-width");
            let value = field.value_as_number();
            if !value.is_finite() || !field.check_validity() {
                editor.render_inspector();
                notice("Enter a number within the field’s range.", true);
                return;
            }
            editor.update_property("BorderSize", &value.to_string());
        });
    });
    on_change("designer-outline-color", || {
        let value = input("designer-outline-color").value();
        if let Ok(rgb) = u32::from_str_radix(value.trim_start_matches('#'), 16) {
            edit(|editor| {
                editor.update_property("BorderColour", &((0xff000000 | rgb) as i32).to_string())
            });
        }
    });
    on_change("designer-background", || {
        let value = input("designer-background").value();
        if let Ok(rgb) = u32::from_str_radix(value.trim_start_matches('#'), 16) {
            edit(|editor| {
                editor.update_text_background(|current| {
                    let alpha = current & 0xff000000;
                    let alpha = if alpha == 0 { 0xff000000 } else { alpha };
                    alpha | rgb
                });
            });
        }
    });
    on_change("designer-transparent", || {
        let alpha = if input("designer-transparent").checked() {
            0
        } else {
            0xff000000
        };
        edit(|editor| editor.update_text_background(|current| (current & 0xffffff) | alpha));
    });
    for id in SAMPLE_INPUTS {
        let callback = Closure::<dyn FnMut()>::new(|| {
            edit(|editor| editor.draw());
        });
        input(id).set_oninput(Some(callback.as_ref().unchecked_ref()));
        callback.forget();
    }

    // Typing into a text layer on the card.
    let inline = element("designer-inline");
    listen(&inline, "keydown", |event| {
        let Some((event, key)) = keyboard_key(&event) else {
            return;
        };
        let commit = match key.as_str() {
            "Enter" => true,
            "Escape" => false,
            _ => return,
        };
        event.prevent_default();
        event.stop_propagation();
        edit(|editor| editor.end_inline(commit));
    });
    listen(&inline, "blur", |_| {
        edit(|editor| editor.end_inline(true));
    });

    // The stage: pointer gestures, zoom, double-click and the context menu.
    let stage = element("designer-stage");
    for (name, handler) in [
        (
            "pointerdown",
            Editor::start_drag as fn(&mut Editor, &PointerEvent),
        ),
        ("pointermove", |editor, event| {
            editor.track(event);
            editor.move_drag(event);
        }),
        ("pointerup", |editor, event| editor.finish_drag(event, true)),
        ("pointercancel", |editor, event| {
            editor.finish_drag(event, false)
        }),
        ("lostpointercapture", |editor, event| {
            editor.finish_drag(event, false)
        }),
    ] {
        listen(&stage, name, move |event| {
            let event: &PointerEvent = event.unchecked_ref();
            if name == "pointerdown"
                && event_element(event).is_none_or(|target| target.id() != "designer-inline")
            {
                release_focus();
            }
            edit(|editor| handler(editor, event));
        });
    }
    listen(&stage, "pointerleave", |_| {
        element("designer-cursor").set_text_content(None);
    });
    listen(&stage, "wheel", |event| {
        let event: &WheelEvent = event.unchecked_ref();
        if !(event.ctrl_key() || event.meta_key()) {
            return;
        }
        event.prevent_default();
        let now = js_sys::Date::now();
        edit(|editor| {
            if now - editor.wheel_at >= WHEEL_MS {
                editor.wheel_at = now;
                editor.zoom_step(event.delta_y() < 0.0);
            }
        });
    });
    listen(&stage, "dblclick", |_| {
        edit(|editor| {
            if editor.busy
                || editor.tool != "move"
                || editor.drag.is_some()
                || editor.selection.multiple()
            {
                return;
            }
            let layer = editor.layer();
            match layer.kind() {
                Kind::Text => editor.begin_inline(editor.selection.active),
                Kind::LiveText => element("designer-field").focus().unwrap_or_default(),
                Kind::Image if !layer.is_shape() => input("designer-image-file").click(),
                Kind::Photo => input("designer-photo-file").click(),
                _ => {}
            }
        });
    });
    listen(&stage, "contextmenu", |event| {
        let event: &MouseEvent = event.unchecked_ref();
        let Some(index) = event_element(event).and_then(|target| index_in(&target, "data-layer"))
        else {
            return;
        };
        edit(|editor| {
            if editor.busy || editor.drag.is_some() {
                return;
            }
            event.prevent_default();
            if !editor.selection.contains(index) {
                editor.select_layer(index);
            }
            let menu = element("designer-context");
            if menu.show_popover().is_ok() {
                let root = menu.owner_document().unwrap().document_element().unwrap();
                let x = event.client_x().clamp(
                    0.0,
                    f64::from((root.client_width() - menu.offset_width() - 4).max(0)),
                );
                let y = event.client_y().clamp(
                    0.0,
                    f64::from((root.client_height() - menu.offset_height() - 4).max(0)),
                );
                style(&menu, "left", &format!("{x}px"));
                style(&menu, "top", &format!("{y}px"));
            }
        });
    });

    let keyboard = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some((event, key)) = keyboard_key(&event) else {
            return;
        };
        if element("designer-tool").hidden() || event.default_prevented() || event.alt_key() {
            return;
        }
        let key = key.to_ascii_lowercase();
        let target = event_element(event);
        let inside = |selector: &str| {
            target
                .as_ref()
                .is_some_and(|target| target.closest(selector).ok().flatten().is_some())
        };
        // Leave typing, and the keys that press a focused control, alone.
        if inside("input, textarea, select, [contenteditable]")
            || (matches!(key.as_str(), "enter" | " ") && inside("button, a, summary"))
            || element("designer-context")
                .matches(":popover-open")
                .unwrap_or(false)
        {
            return;
        }
        if edit(|editor| editor.shortcut(event, &key)) == Some(true) {
            event.prevent_default();
        }
    });
    web_sys::window()
        .unwrap()
        .add_event_listener_with_callback("keydown", keyboard.as_ref().unchecked_ref())
        .unwrap();
    keyboard.forget();
    // A fitted card resizes with the window and the inspector: repaint its artwork to match.
    // Drawing a fitted card keeps its size, so this cannot loop.
    let resize = Closure::<dyn Fn()>::new(|| {
        edit(|editor| {
            if editor.zoom.is_none() {
                editor.draw();
            }
        });
    });
    web_sys::ResizeObserver::new(resize.as_ref().unchecked_ref())
        .unwrap()
        .observe(&element("designer-card"));
    resize.forget();
}
