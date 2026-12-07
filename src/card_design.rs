//! Net2 template XML. Keep the imported document so an edit only touches
//! the properties it changes, including when the preview cannot draw a layer.
use std::{cell::RefCell, collections::HashMap, fmt::Write, rc::Rc};

use js_sys::{Array, Uint8Array};
use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, Document, Element, HtmlImageElement, Url};

use crate::card_art::{self, Shape};
use crate::card_corners::{Corners, PATCH_NAMES};
use crate::card_fields::{self, CardField};
use crate::card_xml;
use crate::net2_image;

pub const MAX_XML_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_LAYERS: u32 = 250;

const PREFIX: &str = "Paxton.Net2.CardDesigner.";
const PROJECT: &str = "TuskVersion";
const PROJECT_CORNERS: &str = "TuskCorners";
const SOURCE_FORMAT: &str = "TuskSourceFormat";
const BLANK: &str = r#"<CardDocument UnitType="mm"><Images/><DisplayItems>
    <DisplayItem ItemType="Paxton.Net2.CardDesigner.CardItem">
        <Property name="LocationX" value="-42.8"/><Property name="LocationY" value="-26.99"/>
        <Property name="Width" value="85.6"/><Property name="Height" value="53.98"/>
        <Property name="ForeColour" value="-1"/><Property name="BackColour" value="0"/>
        <Property name="BorderColour" value="-1"/><Property name="BorderSize" value="0"/>
        <Property name="BorderStyle" value="Solid"/><Property name="ShapeType" value="Rectangle"/>
        <Property name="LabelId" value="300179"/><Property name="Transparency" value="100"/>
        <Property name="GradientFill" value="Left_Right"/><Property name="ImageFill" value="Stretch"/>
        <Property name="Locked" value="False"/><Property name="OriginIndex" value="-1"/>
    </DisplayItem>
</DisplayItems></CardDocument>"#;

fn children(element: &Element) -> impl Iterator<Item = Element> + use<> {
    let list = element.children();
    (0..list.length()).filter_map(move |i| list.item(i))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Card,
    Text,
    Image,
    Blank,
    LiveText,
    Photo,
    Unsupported,
}

impl Kind {
    fn xml_name(self) -> &'static str {
        match self {
            Self::Card => "CardItem",
            Self::Text => "TextItem",
            Self::Image => "ImageItem",
            Self::Blank => "BlankItem",
            Self::LiveText => "ContentTextItem",
            Self::Photo => "ContentImageItem",
            Self::Unsupported => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Card => "Card background",
            Self::Text => "Text",
            Self::Image => "Image",
            Self::Blank => "Blank area",
            Self::LiveText => "Live text",
            Self::Photo => "Photo field",
            Self::Unsupported => "Unsupported layer",
        }
    }

    pub fn is_text(self) -> bool {
        matches!(self, Self::Text | Self::LiveText)
    }

    pub fn has_image(self) -> bool {
        matches!(self, Self::Card | Self::Image)
    }
}

pub const BOUNDS: [&str; 4] = ["LocationX", "LocationY", "Width", "Height"];
pub const MIN_SIZE: f64 = 0.01;
pub const MAX_SIZE: f64 = 1000.0;

pub struct Layer(Element);

impl Layer {
    fn new(doc: &Document, kind: Kind) -> Self {
        let layer = Self(doc.create_element("DisplayItem").unwrap());
        layer
            .0
            .set_attribute("ItemType", &format!("{PREFIX}{}", kind.xml_name()))
            .unwrap();
        for (name, value) in [
            ("ForeColour", "-16777216"),
            ("BackColour", "0"),
            ("BorderColour", "-16777216"),
            ("BorderSize", "0"),
            ("BorderStyle", "Solid"),
            ("Transparency", "100"),
            ("Locked", "False"),
            ("OriginIndex", "0"),
        ] {
            layer.set(name, value);
        }
        layer
    }

    pub fn kind(&self) -> Kind {
        let name = self.0.get_attribute("ItemType").unwrap_or_default();
        [
            Kind::Card,
            Kind::Text,
            Kind::Image,
            Kind::Blank,
            Kind::LiveText,
            Kind::Photo,
        ]
        .into_iter()
        .find(|kind| name.strip_prefix(PREFIX) == Some(kind.xml_name()))
        .unwrap_or(Kind::Unsupported)
    }

    fn property(&self, name: &str) -> Option<Element> {
        children(&self.0).find(|node| {
            node.tag_name() == "Property" && node.get_attribute("name").as_deref() == Some(name)
        })
    }

    pub fn get(&self, name: &str) -> String {
        self.property(name)
            .and_then(|node| node.get_attribute("value"))
            .unwrap_or_default()
    }

    pub fn set(&self, name: &str, value: &str) {
        let node = self.property(name).unwrap_or_else(|| {
            let node = self
                .0
                .owner_document()
                .unwrap()
                .create_element("Property")
                .unwrap();
            node.set_attribute("name", name).unwrap();
            // Net2 applies properties in order and skips them once the item is locked.
            let lock = self.property("Locked");
            self.0
                .insert_before(&node, lock.as_ref().map(|node| node.as_ref()))
                .unwrap();
            node
        });
        node.set_attribute("value", value).unwrap();
    }

    pub fn unset(&self, name: &str) {
        if let Some(node) = self.property(name) {
            node.remove();
        }
    }

    pub fn art(&self, name: &str) -> String {
        self.0.get_attribute(name).unwrap_or_default()
    }

    pub fn set_art(&self, name: &str, value: &str) {
        if value.is_empty() {
            self.0.remove_attribute(name).unwrap();
        } else {
            self.0.set_attribute(name, value).unwrap();
        }
    }

    pub fn bounds(&self) -> Option<[f64; 4]> {
        let bounds = BOUNDS.map(|name| self.get(name).parse::<f64>().unwrap_or(f64::NAN));
        bounds
            .iter()
            .enumerate()
            .all(|(i, number)| {
                ((if i < 2 { -MAX_SIZE } else { MIN_SIZE })..=MAX_SIZE).contains(number)
            })
            .then_some(bounds)
    }

    pub fn supports_corners(&self) -> bool {
        matches!(self.kind(), Kind::Photo | Kind::Image)
            && matches!(self.get("ShapeType").as_str(), "" | "Rectangle")
            && matches!(self.get("OriginIndex").as_str(), "" | "0")
            && self.bounds().is_some()
    }

    fn image_defaults(&self, fill: &str, label: &str) {
        for (name, value) in [
            ("ShapeType", "Rectangle"),
            ("GradientFill", "Left_Right"),
            ("ImageFill", fill),
            ("LabelId", label),
            ("ImageId", " "),
        ] {
            self.set(name, value);
        }
    }

    pub fn live_field(&self) -> Option<&'static CardField> {
        let field = self.get("LiveField");
        let format = self.get("LiveFormat");
        card_fields::all().find(|entry| field == entry.binding && format == entry.format)
    }

    pub fn set_live_key(&self, key: &str) {
        if let Some(entry) = card_fields::all().find(|entry| entry.key == key) {
            self.set("LiveField", entry.binding);
            self.set("LabelId", entry.label_id);
            self.set(
                "Text",
                if entry.label_id == "1307" {
                    "Name"
                } else {
                    entry.label
                },
            );
            if entry.format.is_empty() {
                self.unset("LiveFormat");
            } else {
                self.set("LiveFormat", entry.format);
            }
        }
    }

    pub fn is_shape(&self) -> bool {
        self.kind() == Kind::Image
            && self.get("ImageId").trim().is_empty()
            && (self.get("ShapeType") == "Ellipse" || self.get("Text") != "Image")
    }

    pub fn is_fractal(&self) -> bool {
        self.kind() == Kind::Image && self.get("ShapeType") == "Fractal"
    }

    pub fn label(&self) -> String {
        let kind = self.kind();
        let text = self.get("Text");
        if self.is_fractal() {
            return "Fractal".into();
        }
        if self.is_shape() {
            let shape = self.get("ShapeType");
            return if Shape::parse(&shape).is_some() {
                shape
            } else {
                "Rectangle".into()
            };
        }
        let name = match (kind, self.live_field()) {
            (Kind::LiveText, Some(field)) => field.label,
            (Kind::Text | Kind::Image | Kind::LiveText, _)
                if !text.trim().is_empty() && (kind != Kind::Image || text != "Image") =>
            {
                &text
            }
            _ => return kind.label().into(),
        };
        format!(
            "{} · {}",
            kind.label(),
            name.chars().take(72).collect::<String>()
        )
    }
}

pub struct PreviewImage {
    /// SVG blob URLs run scripts in the app's origin if opened directly: only use in `<img>`.
    pub url: String,
    mime: &'static str,
}

impl PreviewImage {
    pub fn new(data: &Uint8Array) -> Result<Self, String> {
        Self::open(data, false)
    }

    fn open(data: &Uint8Array, artwork: bool) -> Result<Self, String> {
        let bytes = data.to_vec();
        // Tusk's Net2 exports hold TIFFs, which browsers cannot show: preview them as PNG.
        if let Some((width, height, rgba)) = net2_image::decode_tiff(&bytes) {
            Self::check_size(width as usize, height as usize)?;
            let url = card_art::png_url(width, height, &rgba)?;
            return Ok(Self {
                url,
                mime: "image/tiff",
            });
        }
        use imagesize::ImageType;
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a") {
            "image/gif"
        } else if artwork {
            match imagesize::image_type(&bytes) {
                Ok(ImageType::Webp) => "image/webp",
                Ok(ImageType::Bmp) => "image/bmp",
                _ if bytes.starts_with(&[0xff, 0xfe])
                    || bytes.starts_with(&[0xfe, 0xff])
                    || bytes.starts_with(&[0, b'<'])
                    || std::str::from_utf8(&bytes).is_ok_and(|s| {
                        s.trim_start_matches('\u{feff}')
                            .trim_start()
                            .starts_with('<')
                    }) =>
                {
                    "image/svg+xml"
                }
                _ => return Err("Choose a PNG, JPEG, GIF, SVG, WebP or BMP image.".into()),
            }
        } else {
            return Err("Use a PNG, JPEG or GIF image.".into());
        };
        if mime != "image/svg+xml" {
            let size =
                imagesize::blob_size(&bytes).map_err(|_| "Could not read the image dimensions.")?;
            Self::check_size(size.width, size.height)?;
        }
        let options = BlobPropertyBag::new();
        options.set_type(mime);
        let blob = Blob::new_with_u8_array_sequence_and_options(&Array::of1(data), &options)
            .map_err(|_| "Could not prepare the image.")?;
        let url =
            Url::create_object_url_with_blob(&blob).map_err(|_| "Could not open the image.")?;
        Ok(Self { url, mime })
    }

    fn check_size(width: usize, height: usize) -> Result<(), String> {
        if width == 0 || height == 0 || width.saturating_mul(height) > 40_000_000 {
            return Err(
                "Use an image no larger than 40 megapixels with nonzero dimensions.".into(),
            );
        }
        Ok(())
    }

    fn needs_png(&self) -> bool {
        !matches!(
            self.mime,
            "image/png" | "image/jpeg" | "image/gif" | "image/tiff"
        )
    }

    pub async fn artwork(data: &Uint8Array) -> Result<Self, String> {
        let image = Self::open(data, true)?;
        image.decode().await?;
        Ok(image)
    }

    async fn decode(&self) -> Result<HtmlImageElement, String> {
        let image = HtmlImageElement::new().map_err(|_| "Could not open the image.")?;
        // The browser treats SVG in an image element as non-interactive artwork.
        image.set_src(&self.url);
        image.decode().await.map_err(
            |_| "Could not decode the image. Use a self-contained SVG or a valid bitmap.",
        )?;
        // Firefox gives an SVG with only a viewBox no intrinsic size.
        if image.natural_width() == 0 || image.natural_height() == 0 {
            return Err("This image has no size. Give an SVG a width and height.".into());
        }
        Self::check_size(
            image.natural_width() as usize,
            image.natural_height() as usize,
        )?;
        Ok(image)
    }
}

impl Drop for PreviewImage {
    fn drop(&mut self) {
        let _ = Url::revoke_object_url(&self.url);
    }
}

pub struct Template {
    doc: Document,
    items: Element,
    images: Element,
    previews: HashMap<String, Rc<PreviewImage>>,
    corners: Vec<LayerCorners>,
}

struct LayerCorners {
    layer: Element,
    settings: Corners,
    mask: RefCell<Option<CornerMask>>,
}

#[derive(Clone)]
struct CornerMask {
    size: [f64; 2],
    url: Rc<str>,
}

impl Template {
    pub fn blank() -> Self {
        Self::open(BLANK.as_bytes()).expect("built-in blank card")
    }

    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_XML_BYTES {
            return Err("Use an XML file no larger than 32 MB.".into());
        }
        let doc = card_xml::parse(bytes)?;
        let root = doc.document_element().ok_or("The XML template is empty.")?;
        if root.tag_name() != "CardDocument"
            || root.get_attribute("UnitType").as_deref() != Some("mm")
        {
            return Err("Choose a Net2 CardDocument template in millimetres.".into());
        }
        let project = root.get_attribute(PROJECT);
        if project.as_deref().is_some_and(|version| version != "1") {
            return Err("This Tusk design uses an unsupported file version.".into());
        }
        let section = |tag| {
            let mut matches = children(&root).filter(move |node| node.tag_name() == tag);
            matches.next().filter(|_| matches.next().is_none())
        };
        let items = section("DisplayItems").ok_or("The card has no DisplayItems section.")?;
        let images = section("Images").ok_or("The card has no Images section.")?;
        let mut template = Self {
            doc,
            items,
            images,
            previews: HashMap::new(),
            corners: Vec::new(),
        };
        if template.len() > MAX_LAYERS {
            return Err("This template has more than 250 layers.".into());
        }
        if template
            .layer(0)
            .is_none_or(|layer| layer.kind() != Kind::Card || layer.bounds().is_none())
            || children(&template.items)
                .skip(1)
                .any(|node| Layer(node).kind() == Kind::Card)
        {
            return Err("The template needs one card background with valid dimensions.".into());
        }
        template.restore_corners();
        for layer in children(&template.items)
            .map(Layer)
            .filter(Layer::is_fractal)
        {
            card_art::validate_fractal(card_art::FRACTAL_FIELDS.map(|name| layer.art(name)))
                .map_err(|error| format!("Invalid fractal in this design. {error}"))?;
        }
        // Net2 draws a two-colour shape as a gradient: edit it as Tusk's linear fill.
        for layer in children(&template.items).map(Layer).filter(|layer| {
            layer.is_shape()
                && !layer.is_fractal()
                && layer.art(card_art::FILL).is_empty()
                && card_art::argb(&layer.get("ForeColour"), 0) != 0
                && card_art::argb(&layer.get("BackColour"), 0) != 0
        }) {
            layer.set_art(card_art::FILL, "linear");
            layer.set_art(card_art::SECONDARY, &layer.get("BackColour"));
            if layer.get("GradientFill") == "Top_Bottom" {
                layer.set_art(card_art::DIRECTION, "90");
            }
        }
        if project.is_some() {
            for layer in children(&template.items).map(Layer) {
                if let Some(settings) = Corners::from_name(&layer.art(PROJECT_CORNERS))
                    && layer.supports_corners()
                {
                    template.set_corners(&layer, Some(settings));
                }
                layer.set_art(PROJECT_CORNERS, "");
            }
        }
        for node in children(&template.images).filter(|node| node.tag_name() == "Image") {
            if let Some(id) = node.get_attribute("Id")
                && let Some(data) = node.text_content()
                && let Ok(bytes) = Uint8Array::from_base64(&data)
                // Plain Net2 XML keeps other formats untouched, as an unsupported layer.
                && let Ok(image) = PreviewImage::open(&bytes, project.is_some())
            {
                if image.needs_png() {
                    node.set_attribute(SOURCE_FORMAT, image.mime).unwrap();
                }
                template
                    .previews
                    .entry(id)
                    .or_insert_with(|| Rc::new(image));
            }
        }
        Ok(template)
    }

    pub fn snapshot(&self) -> Self {
        let doc: Document = self
            .doc
            .clone_node_with_deep(true)
            .unwrap()
            .unchecked_into();
        let root = doc.document_element().unwrap();
        let child = |tag| children(&root).find(|node| node.tag_name() == tag).unwrap();
        let items = child("DisplayItems");
        let images = child("Images");
        let corners = children(&self.items)
            .zip(children(&items))
            .filter_map(|(original, layer)| {
                let entry = self.applied_corners(&Layer(original))?;
                Some(LayerCorners {
                    layer,
                    settings: entry.settings,
                    mask: RefCell::new(entry.mask.borrow().clone()),
                })
            })
            .collect();
        Self {
            doc,
            items,
            images,
            previews: self.previews.clone(),
            corners,
        }
    }

    pub fn len(&self) -> u32 {
        self.items.child_element_count()
    }

    pub fn layer(&self, index: u32) -> Option<Layer> {
        self.items.children().item(index).map(Layer)
    }

    pub fn dimensions(&self) -> (f64, f64) {
        let [_, _, width, height] = self.layer(0).unwrap().bounds().unwrap();
        (width, height)
    }

    pub fn image_url(&self, layer: &Layer) -> Option<&str> {
        self.previews
            .get(&layer.get("ImageId"))
            .map(|image| image.url.as_str())
    }

    fn needs_png(&self, layer: &Layer) -> bool {
        if card_art::has_effects(layer) {
            return true;
        }
        let id = layer.get("ImageId");
        !id.trim().is_empty()
            && children(&self.images).any(|node| {
                node.has_attribute(SOURCE_FORMAT)
                    && node.get_attribute("Id").as_deref() == Some(&id)
            })
    }

    /// Net2 export would flatten artwork or drop Tusk-only settings.
    pub fn loses_tusk_data(&self) -> bool {
        children(&self.items).map(Layer).any(|layer| {
            let native = card_art::native_gradient(&layer).is_some() && layer.is_shape();
            self.needs_png(&layer)
                || card_art::ATTRIBUTES.iter().any(|name| {
                    layer.0.has_attribute(name)
                        && !(native
                            && [card_art::FILL, card_art::SECONDARY, card_art::DIRECTION]
                                .contains(name))
                })
        })
    }

    fn applied_corners(&self, layer: &Layer) -> Option<&LayerCorners> {
        self.corners
            .iter()
            .find(|entry| entry.layer.is_same_node(Some(&layer.0)))
    }

    pub fn corners(&self, layer: &Layer) -> Option<Corners> {
        self.applied_corners(layer).map(|entry| entry.settings)
    }

    pub fn set_corners(&mut self, layer: &Layer, settings: Option<Corners>) {
        self.corners
            .retain(|entry| !entry.layer.is_same_node(Some(&layer.0)));
        if let Some(settings) = settings {
            self.corners.push(LayerCorners {
                layer: layer.0.clone(),
                settings,
                mask: RefCell::new(None),
            });
        }
    }

    pub fn corner_image(&self, layer: &Layer) -> Result<Option<Rc<str>>, String> {
        let Some(entry) = self.applied_corners(layer) else {
            return Ok(None);
        };
        let [_, _, width, height] = layer
            .bounds()
            .ok_or("The corner image needs valid dimensions.")?;
        let size = [width, height];
        let mut cache = entry.mask.borrow_mut();
        if let Some(mask) = cache.as_ref().filter(|mask| mask.size == size) {
            return Ok(Some(mask.url.clone()));
        }
        let url: Rc<str> = entry.settings.image(width, height)?.into();
        *cache = Some(CornerMask {
            size,
            url: url.clone(),
        });
        Ok(Some(url))
    }

    fn restore_corners(&mut self) {
        let layers: Vec<_> = children(&self.items).map(Layer).collect();
        for (index, layer) in layers.iter().enumerate() {
            let following = &layers[index + 1..];
            let Some(overlay) = following.first() else {
                break;
            };
            let marker = overlay.get("Text");
            let name = marker.strip_suffix(" TL").unwrap_or(&marker);
            let Some(settings) = Corners::from_name(name) else {
                continue;
            };
            let Some(bounds) = layer.bounds().filter(|_| layer.supports_corners()) else {
                continue;
            };
            if Corners::from_name(&layer.get("Text")).is_some() {
                continue;
            }
            let [left, top, width, height] = bounds;
            // Older Tusk templates also stored corners as a single full-size overlay.
            let ids = if let Some(id) = self.corner_overlay_id(overlay, name, bounds) {
                Some(vec![id])
            } else {
                following.get(..PATCH_NAMES.len()).and_then(|overlays| {
                    overlays
                        .iter()
                        .zip(settings.patches(width, height))
                        .zip(PATCH_NAMES)
                        .map(|((overlay, [x, y, w, h]), corner)| {
                            let name = format!("{name} {corner}");
                            self.corner_overlay_id(overlay, &name, [left + x, top + y, w, h])
                        })
                        .collect()
                })
            };
            let Some(ids) = ids else {
                continue;
            };
            self.set_corners(layer, Some(settings));
            for (overlay, id) in following.iter().zip(ids) {
                overlay.0.remove();
                self.remove_unused_image(&id);
            }
        }
    }

    fn corner_overlay_id(&self, layer: &Layer, name: &str, bounds: [f64; 4]) -> Option<String> {
        if layer.kind() != Kind::Image
            || BOUNDS
                .into_iter()
                .zip(bounds)
                .any(|(property, value)| layer.get(property).parse::<f64>().ok() != Some(value))
            || [
                ("Text", name),
                ("ShapeType", "Rectangle"),
                ("OriginIndex", "0"),
                ("Locked", "True"),
                ("ImageFill", "Stretch"),
                ("Transparency", "100"),
                ("BorderSize", "0"),
            ]
            .into_iter()
            .any(|(property, value)| layer.get(property) != value)
        {
            return None;
        }
        let id = layer.get("ImageId");
        children(&self.images)
            .find(|node| {
                node.tag_name() == "Image"
                    && node.get_attribute("Id").as_deref() == Some(&id)
                    && node.get_attribute("Name").as_deref() == Some(name)
            })?
            .text_content()
            .filter(|data| {
                (data.starts_with("iVBORw0KGgo") || data.starts_with("R0lGODlh"))
                    && Uint8Array::from_base64(data).is_ok()
            })?;
        Some(id)
    }

    pub fn has_preview_limits(&self) -> bool {
        children(&self.items).map(Layer).any(|layer| {
            let kind = layer.kind();
            kind == Kind::Unsupported
                || layer.bounds().is_none()
                || (!layer.get("ImageId").trim().is_empty() && self.image_url(&layer).is_none())
                || (kind == Kind::Photo && layer.get("LiveField") != "ImageData")
                || (kind == Kind::LiveText && layer.live_field().is_none())
                || (!layer.is_fractal()
                    && !layer.get("ShapeType").is_empty()
                    && Shape::parse(&layer.get("ShapeType")).is_none())
                || (!matches!(layer.get("BorderSize").as_str(), "" | "0")
                    && card_art::outline(&layer).is_none())
                || !matches!(
                    layer.get("ImageFill").as_str(),
                    "" | "Fit" | "Stretch" | "Cover"
                )
                || !matches!(layer.get("OriginIndex").as_str(), "" | "-1" | "0")
        })
    }

    pub fn has_blank_overlap(&self) -> bool {
        let bounds = |kind| {
            children(&self.items)
                .map(Layer)
                .filter(move |layer| {
                    let layer_kind = layer.kind();
                    layer_kind != Kind::Card && (layer_kind == Kind::Blank) == kind
                })
                .filter_map(|layer| {
                    Some(card_art::rotated_bounds(
                        layer.bounds()?,
                        card_art::rotation(&layer),
                    ))
                })
        };
        bounds(true).any(|[x, y, w, h]| {
            bounds(false).any(|[left, top, width, height]| {
                x < left + width && left < x + w && y < top + height && top < y + h
            })
        })
    }

    pub fn add(&self, kind: Kind, shape: Option<&str>) -> u32 {
        let index = self.len();
        let layer = Layer::new(&self.doc, kind);
        let (width, height) = self.dimensions();
        let (w, h) = match kind {
            Kind::Photo => (0.26, 0.58),
            Kind::Image => (0.30, 0.45),
            Kind::Blank => (0.30, 0.35),
            _ => (0.50, 0.10),
        };
        let bounds = [
            width * 0.12,
            height * 0.12,
            (width * w).max(0.01),
            (height * h).max(0.01),
        ];
        for (name, value) in BOUNDS.into_iter().zip(bounds) {
            layer.set(name, &format!("{value:.2}"));
        }
        if kind.is_text() {
            for (name, value) in [
                ("TextAlignment", "Left"),
                ("FontName", "Arial"),
                ("FontSize", "10"),
                ("FontBold", "False"),
                ("FontUnderline", "False"),
                ("FontItalic", "False"),
                ("Text", "Text"),
                ("LabelId", if kind == Kind::LiveText { "1307" } else { "0" }),
            ] {
                layer.set(name, value);
            }
            if kind == Kind::LiveText {
                layer.set_live_key("full");
            }
        } else {
            if kind == Kind::Photo {
                layer.image_defaults("Stretch", "300001");
                layer.set("LiveField", "ImageData");
            } else if kind == Kind::Blank {
                layer.image_defaults("Stretch", "300102");
                layer.set("ForeColour", "-1777215");
            } else {
                layer.image_defaults("Fit", "0");
                if let Some(shape) = shape {
                    layer.set("ShapeType", shape);
                    layer.set("ForeColour", "-4210753");
                    // No image ID: Net2's one-colour mode. " " would show its empty-image cross.
                    layer.set("ImageId", "");
                    if layer.is_fractal() {
                        for (name, value) in card_art::FRACTAL_FIELDS
                            .into_iter()
                            .zip(card_art::FRACTAL_DEFAULTS)
                        {
                            layer.set_art(name, value);
                        }
                    }
                } else {
                    layer.set("Text", "Image");
                }
            }
        }
        self.items.append_child(&layer.0).unwrap();
        index
    }

    pub fn move_layer(&self, from: u32, to: u32) {
        let layer = self.layer(from).unwrap();
        let before = self.layer(if from < to { to + 1 } else { to });
        self.items
            .insert_before(&layer.0, before.as_ref().map(|layer| layer.0.as_ref()))
            .unwrap();
    }

    /// Copy a layer, with its corner settings, into the slot above it.
    pub fn duplicate(&mut self, index: u32) -> u32 {
        let layer = self.layer(index).unwrap();
        let copy = Layer(layer.0.clone_node_with_deep(true).unwrap().unchecked_into());
        self.items
            .insert_before(&copy.0, layer.0.next_sibling().as_ref())
            .unwrap();
        if let Some(settings) = self.corners(&layer) {
            self.set_corners(&copy, Some(settings));
        }
        index + 1
    }

    pub fn delete(&mut self, index: u32) {
        let layer = self.layer(index).unwrap();
        self.set_corners(&layer, None);
        layer.0.remove();
        self.remove_unused_image(&layer.get("ImageId"));
    }

    pub fn clear_image(&mut self, layer: &Layer) {
        let old = layer.get("ImageId");
        layer.set("ImageId", " ");
        if layer.kind() == Kind::Image {
            layer.set("Text", "Image");
        } else {
            layer.unset("Text");
        }
        self.remove_unused_image(&old);
    }

    fn remove_unused_image(&mut self, id: &str) {
        if id.trim().is_empty() {
            return;
        }
        let properties = self.doc.get_elements_by_tag_name("Property");
        if (0..properties.length())
            .filter_map(|i| properties.item(i))
            .any(|property| property.get_attribute("value").as_deref() == Some(id))
        {
            return;
        }
        if let Some(node) = children(&self.images).find(|node| {
            node.tag_name() == "Image" && node.get_attribute("Id").as_deref() == Some(id)
        }) {
            node.remove();
            self.previews.remove(id);
        }
    }

    pub fn set_image(
        &mut self,
        layer: &Layer,
        data: &Uint8Array,
        image: PreviewImage,
        name: &str,
    ) -> Result<(), String> {
        let mut random = [0; 19];
        web_sys::window()
            .unwrap()
            .crypto()
            .and_then(|crypto| crypto.get_random_values_with_u8_array(&mut random))
            .map_err(|_| "Could not create an image ID.")?;
        let id = Self::format_image_id(&random);
        let element = Self::embed_image(&self.images, &String::from(data.to_base64()), name, &id)?;
        if image.needs_png() {
            element.set_attribute(SOURCE_FORMAT, image.mime).unwrap();
        }
        self.previews.insert(id.clone(), Rc::new(image));
        let old = layer.get("ImageId");
        layer.set("ImageId", &id);
        layer.set("Text", name);
        self.remove_unused_image(&old);
        Ok(())
    }

    fn format_image_id(bytes: &[u8]) -> String {
        let mut id = String::new();
        for (index, byte) in bytes.iter().enumerate() {
            if matches!(index, 4 | 8 | 12 | 16) {
                id.push('-');
            }
            write!(&mut id, "{byte:02X}").unwrap();
        }
        id
    }

    fn embed_image(images: &Element, data: &str, name: &str, id: &str) -> Result<Element, String> {
        if let Some(image) = children(images).find(|node| {
            node.tag_name() == "Image" && node.get_attribute("Id").as_deref() == Some(id)
        }) {
            if image.get_attribute("Name").as_deref() == Some(name)
                && image.text_content().as_deref() == Some(data)
            {
                return Ok(image);
            }
            return Err("Two embedded images have the same Net2 image ID.".into());
        }
        let element = images
            .owner_document()
            .unwrap()
            .create_element("Image")
            .unwrap();
        element.set_attribute("Id", id).unwrap();
        element.set_attribute("Name", name).unwrap();
        element.set_text_content(Some(data));
        images.append_child(&element).unwrap();
        Ok(element)
    }

    fn write(&self) -> Result<Vec<u8>, String> {
        let bytes = card_xml::write(&self.doc.document_element().unwrap())?;
        if bytes.len() > MAX_XML_BYTES {
            return Err("The file would exceed 32 MB. Use smaller images.".into());
        }
        Ok(bytes)
    }

    pub fn save_project(&self) -> Result<Vec<u8>, String> {
        let copy = self.snapshot();
        copy.doc
            .document_element()
            .unwrap()
            .set_attribute(PROJECT, "1")
            .unwrap();
        for entry in &copy.corners {
            Layer(entry.layer.clone()).set_art(PROJECT_CORNERS, &entry.settings.name());
        }
        copy.write()
    }

    fn append_corner_overlays(&self) -> Result<(), String> {
        let overlays = self.corners.len() * PATCH_NAMES.len();
        if self.len() as usize + overlays > MAX_LAYERS as usize {
            return Err(
                "This design would export more than 250 layers including corner images.".into(),
            );
        }
        // Work backwards so inserting an overlay never shifts the next layer.
        for index in (1..self.len()).rev() {
            let layer = self.layer(index).unwrap();
            let Some(settings) = self.corners(&layer) else {
                continue;
            };
            let [left, top, width, height] = layer
                .bounds()
                .ok_or("The corner image needs valid dimensions.")?;
            let name = settings.name();
            let after = self.layer(index + 1);
            for (index, (corner, [x, y, w, h])) in PATCH_NAMES
                .into_iter()
                .zip(settings.patches(width, height))
                .enumerate()
            {
                let name = format!("{name} {corner}");
                let gif = settings.gif(index);
                let id = net2_image::image_id(&gif, &name);
                Self::embed_image(
                    &self.images,
                    &String::from(Uint8Array::from(gif.as_slice()).to_base64()),
                    &name,
                    &id,
                )?;
                let overlay = Layer::new(&self.doc, Kind::Image);
                overlay.image_defaults("Stretch", "0");
                for (property, value) in BOUNDS.into_iter().zip([left + x, top + y, w, h]) {
                    overlay.set(property, &value.to_string());
                }
                overlay.set("ForeColour", "-1");
                overlay.set("Locked", "True");
                overlay.set("ImageId", &id);
                overlay.set("Text", &name);
                self.items
                    .insert_before(&overlay.0, after.as_ref().map(|layer| layer.0.as_ref()))
                    .unwrap();
            }
        }
        Ok(())
    }

    async fn flatten(&mut self, layer: &Layer) -> Result<usize, String> {
        let kind = layer.kind();
        let [x, y, w, h] = layer
            .bounds()
            .ok_or("Artwork needs valid dimensions for Net2 export.")?;
        let (width, height) = self.dimensions();
        let bounds = if kind == Kind::Card {
            [0.0, 0.0, w, h]
        } else {
            [x, y, w, h]
        };
        let [left, top, w, h] = card_art::rotated_bounds(bounds, card_art::rotation(layer));
        let (right, bottom) = ((left + w).min(width), (top + h).min(height));
        let (left, top) = (left.max(0.0), top.max(0.0));
        let area = [left, top, right - left, bottom - top];
        let old_id = layer.get("ImageId");
        if area[2] <= 0.0 || area[3] <= 0.0 {
            self.set_corners(layer, None);
            layer.0.remove();
            self.remove_unused_image(&old_id);
            return Ok(0);
        }
        let image = if old_id.trim().is_empty() {
            None
        } else {
            Some(
                self.previews
                    .get(&old_id)
                    .ok_or("A source image could not be opened for Net2 export.")?
                    .decode()
                    .await?,
            )
        };
        let corners = self.corners(layer);
        let (pixel_width, pixel_height, rgba) =
            card_art::rasterize(layer, bounds, area, image.as_ref(), corners)?;
        let tiff = net2_image::tiff(pixel_width, pixel_height, &rgba);
        let name = net2_image::ascii_name(&format!("Tusk artwork {}", layer.label()));
        let id = net2_image::image_id(&tiff, &name);
        Self::embed_image(&self.images, &Self::base64(&tiff), &name, &id)?;
        if kind == Kind::Card {
            layer.set("ImageId", &id);
            layer.set("ImageFill", "Stretch");
        } else {
            let raster = Layer::new(&self.doc, Kind::Image);
            raster.image_defaults("Stretch", "0");
            for (property, value) in BOUNDS.into_iter().zip(area) {
                raster.set(property, &value.to_string());
            }
            raster.set("ForeColour", "-1");
            raster.set("ImageId", &id);
            raster.set("Text", &name);
            for property in ["Transparency", "Locked"] {
                let value = layer.get(property);
                if !value.is_empty() {
                    raster.set(property, &value);
                }
            }
            self.items.replace_child(&raster.0, &layer.0).unwrap();
        }
        self.set_corners(layer, None);
        self.remove_unused_image(&old_id);
        Ok(tiff.len())
    }

    fn base64(bytes: &[u8]) -> String {
        Uint8Array::from(bytes).to_base64().into()
    }

    /// Re-encode images Tusk added as TIFFs whose IDs survive Net2 import. Images that
    /// already carry Net2's ID for their bytes, as in Net2's own templates, stay as they are.
    async fn convert_images(&mut self) -> Result<usize, String> {
        let mut bytes = 0;
        let nodes: Vec<Element> = children(&self.images)
            .filter(|node| node.tag_name() == "Image")
            .collect();
        for node in nodes {
            let (Some(old_id), Some(data)) = (node.get_attribute("Id"), node.text_content()) else {
                continue;
            };
            let name = node.get_attribute("Name").unwrap_or_default();
            let Some(preview) = self.previews.get(&old_id).cloned() else {
                continue;
            };
            if Uint8Array::from_base64(&data)
                .is_ok_and(|file| net2_image::image_id(&file.to_vec(), &name) == old_id)
            {
                continue;
            }
            let (width, height, rgba) =
                card_art::image_pixels(&preview.decode().await?, card_art::MAX_EXPORT_PIXELS)?;
            let tiff = net2_image::tiff(width, height, &rgba);
            let name = net2_image::ascii_name(&name);
            let id = net2_image::image_id(&tiff, &name);
            let properties = self.doc.get_elements_by_tag_name("Property");
            for property in (0..properties.length()).filter_map(|i| properties.item(i)) {
                if property.get_attribute("name").as_deref() == Some("ImageId")
                    && property.get_attribute("value").as_deref() == Some(&old_id)
                {
                    property.set_attribute("value", &id).unwrap();
                }
            }
            node.remove();
            // Identical images under one name share an ID, and so one element.
            Self::embed_image(&self.images, &Self::base64(&tiff), &name, &id)?;
            bytes += tiff.len();
        }
        Ok(bytes)
    }

    pub async fn export(mut self) -> Result<Vec<u8>, String> {
        self.doc
            .document_element()
            .unwrap()
            .remove_attribute(PROJECT)
            .unwrap();
        let mut image_bytes = 0;
        for index in (0..self.len()).rev() {
            let layer = self.layer(index).unwrap();
            if self.needs_png(&layer) {
                if !matches!(layer.kind(), Kind::Card | Kind::Image | Kind::Text) {
                    return Err(
                        "A source image is used by a layer that Net2 export cannot convert.".into(),
                    );
                }
                image_bytes += self.flatten(&layer).await?;
                if image_bytes > MAX_XML_BYTES / 2 {
                    return Err("The exported XML would exceed 32 MB. Use smaller images.".into());
                }
            } else if layer.is_shape() {
                // Net2 fills with one colour when BackColour is 0, else a gradient to it.
                layer.set("ImageId", "");
                match card_art::native_gradient(&layer) {
                    Some(direction) => {
                        let second = card_art::argb(&layer.art(card_art::SECONDARY), 0xff2070b0);
                        layer.set("BackColour", &(second as i32).to_string());
                        layer.set("GradientFill", direction);
                    }
                    None => layer.set("BackColour", "0"),
                }
            }
            for name in card_art::ATTRIBUTES
                .into_iter()
                .chain(card_art::FRACTAL_FIELDS)
                .chain([PROJECT_CORNERS])
            {
                layer.set_art(name, "");
            }
        }
        let source_ids: Vec<_> = children(&self.images)
            .filter(|node| node.has_attribute(SOURCE_FORMAT))
            .filter_map(|node| node.get_attribute("Id"))
            .collect();
        for id in source_ids {
            self.remove_unused_image(&id);
        }
        if children(&self.images).any(|node| node.has_attribute(SOURCE_FORMAT)) {
            return Err(
                "A source image is still used by a layer that Net2 export cannot convert.".into(),
            );
        }
        if image_bytes + self.convert_images().await? > MAX_XML_BYTES / 2 {
            return Err("The exported XML would exceed 32 MB. Use smaller images.".into());
        }
        self.append_corner_overlays()?;
        self.write()
    }
}
