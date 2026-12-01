//! Local editor for Net2 card templates. Preview values never enter the XML.
use std::cell::RefCell;

use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    File, HtmlButtonElement, HtmlElement, HtmlFieldSetElement, HtmlImageElement, HtmlInputElement,
    HtmlSelectElement, PointerEvent,
};

use crate::{
    batch_client::{save_file, stem},
    card_design::{
        BOUNDS, Kind, Layer, MAX_IMAGE_BYTES, MAX_LAYERS, MAX_XML_BYTES, PreviewImage, Template,
    },
    client::{element, on_click},
};

const BOUND_INPUTS: [&str; 4] = [
    "designer-x",
    "designer-y",
    "designer-width",
    "designer-height",
];
const TEXT_INPUTS: [(&str, &str); 3] = [
    ("designer-text", "Text"),
    ("designer-font", "FontName"),
    ("designer-font-size", "FontSize"),
];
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

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

struct Editor {
    template: Template,
    selected: u32,
    portrait: Option<PreviewImage>,
    drag: Option<Drag>,
    dirty: bool,
    busy: bool,
}

struct Drag {
    pointer: i32,
    start: [f64; 2],
    ratio: [f64; 2],
    original: [f64; 4],
    pending: [f64; 4],
    resize: bool,
}

fn edit(f: impl FnOnce(&mut Editor)) {
    EDITOR.with_borrow_mut(|editor| {
        if let Some(editor) = editor {
            f(editor);
        }
    });
}

pub fn has_unsaved_changes() -> bool {
    EDITOR.with_borrow(|editor| editor.as_ref().is_some_and(|editor| editor.dirty))
}

fn input(id: &str) -> HtmlInputElement {
    element(id).unchecked_into()
}
fn select(id: &str) -> HtmlSelectElement {
    element(id).unchecked_into()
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

fn argb(value: &str, default: u32) -> u32 {
    value.parse::<i32>().map_or(default, |value| value as u32)
}

fn colour(value: u32) -> String {
    format!("#{:08x}", value.rotate_left(8))
}

fn is_true(layer: &Layer, name: &str) -> bool {
    layer.get(name).eq_ignore_ascii_case("true")
}

fn render_text(node: &HtmlElement, layer: &Layer, value: &str, width: f64) {
    let text = html("p");
    text.set_class_name("designer-layer-text");
    text.set_text_content(Some(value));
    let font = layer.get("FontName").replace(['"', '\\', '\n', '\r'], " ");
    let size = layer
        .get("FontSize")
        .parse::<f64>()
        .ok()
        .filter(|size| (0.01..=300.0).contains(size))
        .unwrap_or(10.0);
    style(
        &text,
        "font-family",
        &format!("\"{font}\", Arial, sans-serif"),
    );
    style(
        &text,
        "font-size",
        &format!("{}cqw", (size * 25.4 / 72.0) / width * 100.0),
    );
    style(
        &text,
        "font-weight",
        if is_true(layer, "FontBold") {
            "bold"
        } else {
            "normal"
        },
    );
    style(
        &text,
        "font-style",
        if is_true(layer, "FontItalic") {
            "italic"
        } else {
            "normal"
        },
    );
    style(
        &text,
        "text-decoration",
        if is_true(layer, "FontUnderline") {
            "underline"
        } else {
            "none"
        },
    );
    style(
        &text,
        "text-align",
        match layer.get("TextAlignment").as_str() {
            "Centre" => "center",
            "Right" => "right",
            _ => "left",
        },
    );
    style(
        &text,
        "color",
        &colour(argb(&layer.get("ForeColour"), 0xff000000)),
    );
    style(
        node,
        "background-color",
        &colour(argb(&layer.get("BackColour"), 0)),
    );
    node.append_child(&text).unwrap();
}

impl Editor {
    fn new() -> Self {
        Self {
            template: Template::blank(),
            selected: 0,
            portrait: None,
            drag: None,
            dirty: false,
            busy: false,
        }
    }

    fn layer(&self) -> Layer {
        self.template.layer(self.selected).unwrap()
    }

    fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        for id in ["designer-toolbar", "designer-controls", "designer-sample"] {
            element(id)
                .unchecked_into::<HtmlFieldSetElement>()
                .set_disabled(busy);
        }
    }

    fn replace(&mut self, template: Template, name: &str) {
        if self.dirty
            && !web_sys::window()
                .unwrap()
                .confirm_with_message(
                    "Replace this design? Changes since your last download will be lost.",
                )
                .unwrap_or(false)
        {
            return;
        }
        self.template = template;
        self.selected = 0;
        self.drag = None;
        self.dirty = false;
        self.portrait = None;
        disabled("designer-clear-photo", true);
        input("designer-name").set_value(name);
        self.render();
        self.preview_notice();
    }

    fn preview_notice(&self) {
        notice(
            if self.template.has_preview_limits() {
                "Some layers or images have limited preview support. Their XML properties are kept."
            } else {
                ""
            },
            false,
        );
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.drag = None;
        self.render();
        self.preview_notice();
    }

    fn render(&self) {
        let list = select("designer-layers");
        list.set_text_content(None);
        // The last XML item draws on top. List layers front to back.
        for i in (0..self.template.len()).rev() {
            let option = html("option");
            option.set_attribute("value", &i.to_string()).unwrap();
            option.set_text_content(Some(&self.template.layer(i).unwrap().label()));
            list.append_child(&option).unwrap();
        }
        list.set_value(&self.selected.to_string());
        self.render_inspector();
        self.draw();
    }

    fn render_inspector(&self) {
        let layer = self.layer();
        let kind = layer.kind();
        let locked = kind != Kind::Card && is_true(&layer, "Locked");
        let has_bounds = layer.bounds().is_some();
        disabled("designer-add", self.template.len() >= MAX_LAYERS);
        disabled(
            "designer-forward",
            self.selected == 0 || self.selected + 1 >= self.template.len(),
        );
        disabled("designer-backward", self.selected <= 1);
        disabled("designer-delete", self.selected == 0);
        disabled(
            "designer-clear-image",
            layer.get("ImageId").trim().is_empty(),
        );
        element("designer-properties").set_hidden(kind == Kind::Unsupported);
        element("designer-bounds").set_hidden(!has_bounds);
        element("designer-text-option").set_hidden(kind != Kind::Text);
        element("designer-field-option").set_hidden(kind != Kind::LiveText);
        element("designer-font-options").set_hidden(!kind.is_text());
        element("designer-color-option").set_hidden(!kind.is_text() && kind != Kind::Card);
        element("designer-fill-option").set_hidden(!kind.has_image() && kind != Kind::Photo);
        element("designer-image-option").set_hidden(!kind.has_image());
        element("designer-lock-option").set_hidden(kind == Kind::Card);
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
        for (id, property) in FLAGS {
            input(id).set_checked(is_true(&layer, property));
        }
        let align = layer.get("TextAlignment");
        select("designer-align").set_value(if align.is_empty() { "Left" } else { &align });
        select("designer-field").set_value(layer.live_key());
        let fill = layer.get("ImageFill");
        select("designer-fill").set_value(if fill.is_empty() { "Stretch" } else { &fill });
        let default = if kind == Kind::Card {
            0xffffffff
        } else {
            0xff000000
        };
        let rgb = argb(&layer.get("ForeColour"), default) & 0xffffff;
        input("designer-color").set_value(&format!("#{rgb:06x}"));
    }

    fn draw(&self) {
        let card = element("designer-card");
        let art = element("designer-art");
        let dimensions @ (width, height) = self.template.dimensions();
        art.set_text_content(None);
        style(&card, "aspect-ratio", &format!("{width} / {height}"));
        style(
            &card,
            "width",
            &format!("min(100%, {}rem)", 28.0 * width / height),
        );
        element("designer-size").set_text_content(Some(&format!("{width} × {height} mm")));
        let [first, last, position, personnel] = SAMPLE_INPUTS.map(|id| input(id).value());
        let full = format!("{} {}", first.trim(), last.trim());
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
            if kind.is_text() {
                let text = layer.get("Text");
                let preview = match (kind, layer.live_key()) {
                    (Kind::LiveText, "first") => first.as_str(),
                    (Kind::LiveText, "last") => last.as_str(),
                    (Kind::LiveText, "full") => full.trim(),
                    (Kind::LiveText, "position") => position.as_str(),
                    (Kind::LiveText, "personnel") => personnel.as_str(),
                    _ => text.as_str(),
                };
                render_text(&node, &layer, preview, width);
            } else {
                let url = if kind == Kind::Photo {
                    self.portrait.as_ref().map(|image| image.url.as_str())
                } else {
                    self.template.image_url(&layer)
                };
                if let Some(url) = url {
                    let image = html("img");
                    style(
                        &image,
                        "object-fit",
                        if layer.get("ImageFill") == "Fit" {
                            "contain"
                        } else {
                            "fill"
                        },
                    );
                    let image: HtmlImageElement = image.unchecked_into();
                    image.set_alt("");
                    image.set_src(url);
                    node.append_child(&image).unwrap();
                } else if kind == Kind::Photo || kind == Kind::Image {
                    if layer.get("ImageId").trim().is_empty()
                        && kind == Kind::Image
                        && layer.get("ForeColour") != "-16777216"
                    {
                        style(
                            &node,
                            "background-color",
                            &colour(argb(&layer.get("ForeColour"), 0)),
                        );
                    } else {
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
        }
        let layer = self.layer();
        let outline = element("designer-selection");
        if self.selected != 0
            && layer.kind() != Kind::Unsupported
            && let Some(bounds) = layer.bounds()
        {
            place(&outline, bounds, dimensions);
            element("designer-handle").set_hidden(is_true(&layer, "Locked"));
            outline.set_hidden(false);
        } else {
            outline.set_hidden(true);
        }
    }

    fn add(&mut self) {
        if self.template.len() >= MAX_LAYERS {
            return;
        }
        let kind = match select("designer-kind").value().as_str() {
            "image" => Kind::Image,
            "name" => Kind::LiveText,
            "photo" => Kind::Photo,
            _ => Kind::Text,
        };
        self.selected = self.template.add(kind);
        self.changed();
    }

    fn export(&mut self) -> Result<(), String> {
        let name = input("designer-name").value();
        let name = name.trim();
        let name = name
            .strip_suffix(".xml")
            .or_else(|| name.strip_suffix(".XML"))
            .unwrap_or(name);
        let name = if name.is_empty() {
            "Untitled card"
        } else {
            name
        };
        save_file(
            &self.template.export()?,
            &format!("{name}.xml"),
            "application/xml;charset=utf-16",
        )?;
        self.dirty = false;
        Ok(())
    }

    fn start_drag(&mut self, event: &PointerEvent) {
        if self.busy || self.drag.is_some() || event.button() != 0 {
            return;
        }
        let Some(target) = event
            .target()
            .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let resize = target.class_name() == "designer-handle";
        if !resize {
            let Some(index) = target
                .closest("[data-layer]")
                .ok()
                .flatten()
                .and_then(|node| node.get_attribute("data-layer"))
                .and_then(|value| value.parse::<u32>().ok())
            else {
                return;
            };
            if index != self.selected {
                self.selected = index;
                self.render();
            }
        }
        let layer = self.layer();
        if self.selected == 0 || is_true(&layer, "Locked") {
            return;
        }
        let Some(bounds) = layer.bounds() else { return };
        let card = element("designer-card");
        let rect = card.get_bounding_client_rect();
        if rect.width() <= 0.0
            || rect.height() <= 0.0
            || card.set_pointer_capture(event.pointer_id()).is_err()
        {
            return;
        }
        let (width, height) = self.template.dimensions();
        self.drag = Some(Drag {
            pointer: event.pointer_id(),
            start: [event.client_x(), event.client_y()],
            ratio: [width / rect.width(), height / rect.height()],
            original: bounds,
            pending: bounds,
            resize,
        });
        event.prevent_default();
    }

    fn move_drag(&mut self, event: &PointerEvent) {
        let Some(drag) = self
            .drag
            .as_mut()
            .filter(|drag| drag.pointer == event.pointer_id())
        else {
            return;
        };
        let offset = if drag.resize { 2 } else { 0 };
        let minimum = if drag.resize { 0.01 } else { -1000.0 };
        for (axis, current) in [event.client_x(), event.client_y()].into_iter().enumerate() {
            let delta = (current - drag.start[axis]) * drag.ratio[axis];
            let value = (drag.original[offset + axis] + delta).clamp(minimum, 1000.0);
            drag.pending[offset + axis] = (value * 100.0).round() / 100.0;
        }
        let card = element("designer-card");
        if let Ok(Some(node)) = card.query_selector(&format!("[data-layer=\"{}\"]", self.selected))
        {
            place(
                &node.unchecked_into(),
                drag.pending,
                self.template.dimensions(),
            );
            place(
                &element("designer-selection"),
                drag.pending,
                self.template.dimensions(),
            );
        }
    }

    fn finish_drag(&mut self, event: &PointerEvent, commit: bool) {
        if self
            .drag
            .as_ref()
            .is_none_or(|drag| drag.pointer != event.pointer_id())
        {
            return;
        }
        let drag = self.drag.take().unwrap();
        if commit && drag.pending != drag.original {
            let layer = self.layer();
            for (i, property) in BOUNDS.into_iter().enumerate() {
                if drag.original[i] != drag.pending[i] {
                    layer.set(property, &format!("{:.2}", drag.pending[i]));
                }
            }
            self.changed();
        } else {
            self.draw();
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
    let result = read_file(&file, MAX_IMAGE_BYTES).await;
    edit(|editor| {
        editor.set_busy(false);
        match (action, result) {
            (_, Err(error)) => notice(&error, true),
            (FileAction::Image, Ok(data)) => {
                let layer = editor.layer();
                match editor.template.set_image(&layer, data, stem(&file.name())) {
                    Ok(()) => editor.changed(),
                    Err(error) => notice(&error, true),
                }
            }
            (FileAction::Portrait, Ok(data)) => match PreviewImage::new(&data) {
                Ok(image) => {
                    editor.portrait = Some(image);
                    disabled("designer-clear-photo", false);
                    editor.draw();
                    editor.preview_notice();
                }
                Err(error) => notice(&error, true),
            },
            (FileAction::Template, Ok(_)) => unreachable!(),
        }
    });
}

fn on_change(id: &str, f: impl FnMut() + 'static) {
    let callback = Closure::<dyn FnMut()>::new(f);
    element(id).set_onchange(Some(callback.as_ref().unchecked_ref()));
    callback.forget();
}

pub fn setup() {
    EDITOR.with_borrow_mut(|slot| *slot = Some(Editor::new()));
    edit(|editor| editor.render());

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
                if editor.drag.take().is_some() {
                    editor.draw();
                }
                editor.set_busy(true);
                spawn_local(load_file(file, action));
            });
        });
    }

    on_click("designer-new", || {
        edit(|editor| editor.replace(Template::blank(), "Untitled card"))
    });
    on_click("designer-export", || {
        edit(|editor| match editor.export() {
            Ok(()) => notice("XML downloaded.", false),
            Err(error) => notice(&error, true),
        })
    });
    on_click("designer-add", || edit(Editor::add));
    on_change("designer-layers", || {
        edit(|editor| {
            if let Ok(index) = select("designer-layers").value().parse::<u32>()
                && index < editor.template.len()
            {
                editor.selected = index;
                editor.drag = None;
                editor.render_inspector();
                editor.draw();
            }
        })
    });
    for (id, forward) in [("designer-forward", true), ("designer-backward", false)] {
        on_click(id, move || {
            edit(|editor| {
                let index = editor.selected;
                let target = if forward {
                    index + 1
                } else {
                    index.saturating_sub(1)
                };
                if index > 0 && target > 0 && target < editor.template.len() {
                    editor.template.move_layer(index, target);
                    editor.selected = target;
                    editor.changed();
                }
            })
        });
    }
    on_click("designer-delete", || {
        edit(|editor| {
            if editor.selected != 0 {
                editor.template.delete(editor.selected);
                editor.selected = editor.selected.min(editor.template.len() - 1);
                editor.changed();
            }
        })
    });
    on_click("designer-clear-image", || {
        edit(|editor| {
            let layer = editor.layer();
            editor.template.clear_image(&layer);
            editor.changed();
        })
    });
    on_click("designer-clear-photo", || {
        edit(|editor| {
            editor.portrait = None;
            disabled("designer-clear-photo", true);
            editor.draw();
        })
    });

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
                    layer.set(property, &value);
                    if layer.kind() == Kind::Card
                        && let Some(offset) = match property {
                            "Width" => Some("LocationX"),
                            "Height" => Some("LocationY"),
                            _ => None,
                        }
                    {
                        layer.set(offset, &(-field.value_as_number() / 2.0).to_string());
                    }
                    editor.changed();
                }
            })
        });
    }
    for (id, property) in FLAGS {
        on_change(id, move || {
            edit(|editor| {
                editor
                    .layer()
                    .set(property, if input(id).checked() { "True" } else { "False" });
                editor.changed();
            })
        });
    }
    for (id, property) in [
        ("designer-align", "TextAlignment"),
        ("designer-fill", "ImageFill"),
    ] {
        on_change(id, move || {
            edit(|editor| {
                editor.layer().set(property, &select(id).value());
                editor.changed();
            })
        });
    }
    on_change("designer-field", || {
        edit(|editor| {
            editor
                .layer()
                .set_live_key(&select("designer-field").value());
            editor.changed();
        })
    });
    on_change("designer-color", || {
        edit(|editor| {
            let value = input("designer-color").value();
            if let Ok(rgb) = u32::from_str_radix(value.trim_start_matches('#'), 16) {
                editor
                    .layer()
                    .set("ForeColour", &((0xff000000 | rgb) as i32).to_string());
                editor.changed();
            }
        })
    });
    for id in SAMPLE_INPUTS {
        let callback = Closure::<dyn FnMut()>::new(|| edit(|editor| editor.draw()));
        input(id).set_oninput(Some(callback.as_ref().unchecked_ref()));
        callback.forget();
    }
    for (event, handler) in [
        (
            "pointerdown",
            Editor::start_drag as fn(&mut Editor, &PointerEvent),
        ),
        ("pointermove", Editor::move_drag),
        ("pointerup", |editor, event| editor.finish_drag(event, true)),
        ("pointercancel", |editor, event| {
            editor.finish_drag(event, false)
        }),
        ("lostpointercapture", |editor, event| {
            editor.finish_drag(event, false)
        }),
    ] {
        let callback = Closure::<dyn FnMut(PointerEvent)>::new(move |event| {
            edit(|editor| handler(editor, &event))
        });
        element("designer-card")
            .add_event_listener_with_callback(event, callback.as_ref().unchecked_ref())
            .unwrap();
        callback.forget();
    }
}
