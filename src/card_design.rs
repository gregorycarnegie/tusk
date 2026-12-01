//! Net2 template XML. Keep the imported document so an edit only touches
//! the properties it changes, including when the preview cannot draw a layer.
use std::{collections::HashMap, fmt::Write};

use js_sys::{Array, Uint8Array};
use web_sys::{
    Blob, BlobPropertyBag, Document, DomParser, Element, SupportedType, Url, XmlSerializer,
};

pub const MAX_XML_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_LAYERS: u32 = 250;

const PREFIX: &str = "Paxton.Net2.CardDesigner.";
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

fn decode(bytes: &[u8]) -> Result<String, String> {
    let invalid = || "Use an XML file encoded as UTF-8 or UTF-16.".to_owned();
    let (bytes, little_endian) = match bytes {
        [0xff, 0xfe, rest @ ..] => (rest, true),
        [0xfe, 0xff, rest @ ..] => (rest, false),
        [b'<', 0, ..] => (bytes, true),
        [0, b'<', ..] => (bytes, false),
        _ => {
            return String::from_utf8(
                bytes
                    .strip_prefix(&[0xef, 0xbb, 0xbf])
                    .unwrap_or(bytes)
                    .into(),
            )
            .map_err(|_| invalid());
        }
    };
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(invalid());
    }
    let units: Vec<_> = pairs
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes(*pair)
            } else {
                u16::from_be_bytes(*pair)
            }
        })
        .collect();
    String::from_utf16(&units).map_err(|_| invalid())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Card,
    Text,
    Image,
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

const NAME_FIELDS: &str = "FirstInitial, SecondInitial, FirstName, MiddleName, Surname";

// The HWSF templates place 300013 next to Forename and 300014 next to
// Surname. The NIoT template uses 300012 for its single name line.
pub const LIVE_FIELDS: [(&str, &str, &str, &str); 5] = [
    ("full", NAME_FIELDS, "300012", "Name"),
    ("first", NAME_FIELDS, "300013", "Name"),
    ("last", NAME_FIELDS, "300014", "Name"),
    ("position", "Field10_50", "", "Position"),
    ("personnel", "Field14_50", "", "Personnel number"),
];

pub const BOUNDS: [&str; 4] = ["LocationX", "LocationY", "Width", "Height"];

pub struct Layer(Element);

impl Layer {
    pub fn kind(&self) -> Kind {
        let name = self.0.get_attribute("ItemType").unwrap_or_default();
        [
            Kind::Card,
            Kind::Text,
            Kind::Image,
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
            self.0.append_child(&node).unwrap();
            node
        });
        node.set_attribute("value", value).unwrap();
    }

    pub fn unset(&self, name: &str) {
        if let Some(node) = self.property(name) {
            node.remove();
        }
    }

    pub fn bounds(&self) -> Option<[f64; 4]> {
        let bounds = BOUNDS.map(|name| self.get(name).parse::<f64>().unwrap_or(f64::NAN));
        bounds
            .iter()
            .enumerate()
            .all(|(i, number)| ((if i < 2 { -1000.0 } else { 0.01 })..=1000.0).contains(number))
            .then_some(bounds)
    }

    pub fn live_key(&self) -> &'static str {
        let field = self.get("LiveField");
        let format = self.get("LiveFormat");
        LIVE_FIELDS
            .iter()
            .find(|(_, source, code, _)| field == *source && format == *code)
            .map_or("imported", |(key, ..)| key)
    }

    pub fn set_live_key(&self, key: &str) {
        if let Some((_, field, code, label)) = LIVE_FIELDS.into_iter().find(|entry| entry.0 == key)
        {
            self.set("LiveField", field);
            self.set("Text", label);
            if code.is_empty() {
                self.unset("LiveFormat");
            } else {
                self.set("LiveFormat", code);
            }
        }
    }

    pub fn label(&self) -> String {
        let kind = self.kind();
        let text = self.get("Text");
        let name = match (kind, self.live_key()) {
            (Kind::LiveText, "first") => "First name",
            (Kind::LiveText, "last") => "Surname",
            (Kind::LiveText, "full") => "Full name",
            (Kind::Text | Kind::Image | Kind::LiveText, _) if !text.trim().is_empty() => &text,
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
    pub url: String,
}

impl PreviewImage {
    pub fn new(data: &Uint8Array) -> Result<Self, String> {
        let bytes = data.to_vec();
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            "image/jpeg"
        } else {
            return Err("Use a PNG or JPEG image.".into());
        };
        let size =
            imagesize::blob_size(&bytes).map_err(|_| "Could not read the image dimensions.")?;
        if size.width.saturating_mul(size.height) > 40_000_000
            || size.width == 0
            || size.height == 0
        {
            return Err("Use an image no larger than 40 megapixels.".into());
        }
        let options = BlobPropertyBag::new();
        options.set_type(mime);
        let blob = Blob::new_with_u8_array_sequence_and_options(&Array::of1(data), &options)
            .map_err(|_| "Could not prepare the image.")?;
        let url =
            Url::create_object_url_with_blob(&blob).map_err(|_| "Could not open the image.")?;
        Ok(Self { url })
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
    previews: HashMap<String, PreviewImage>,
}

impl Template {
    pub fn blank() -> Self {
        Self::parse(BLANK).expect("built-in blank card")
    }

    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_XML_BYTES {
            return Err("Use an XML file no larger than 32 MB.".into());
        }
        Self::parse(&decode(bytes)?)
    }

    fn parse(xml: &str) -> Result<Self, String> {
        if xml.contains("<!DOCTYPE") {
            return Err("Net2 templates must not contain a document type declaration.".into());
        }
        // DOMParser takes decoded text, but the declaration may still name
        // the original encoding. Parse without it, including mismatched exports.
        let xml = xml.trim_start();
        let xml = if xml.starts_with("<?xml ") {
            xml.split_once("?>")
                .ok_or("The XML declaration is incomplete.")?
                .1
        } else {
            xml
        };
        let doc = DomParser::new()
            .and_then(|parser| parser.parse_from_string(xml, SupportedType::ApplicationXml))
            .map_err(|_| "Could not read the XML template.")?;
        let root = doc.document_element().ok_or("The XML template is empty.")?;
        if doc.get_elements_by_tag_name("parsererror").length() != 0 {
            return Err("The template contains malformed XML.".into());
        }
        if root.tag_name() != "CardDocument"
            || root.get_attribute("UnitType").as_deref() != Some("mm")
        {
            return Err("Choose a Net2 CardDocument template in millimetres.".into());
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
        for node in children(&template.images).filter(|node| node.tag_name() == "Image") {
            if let Some(id) = node.get_attribute("Id")
                && let Some(data) = node.text_content()
                && let Ok(bytes) = Uint8Array::from_base64(&data)
                && let Ok(image) = PreviewImage::new(&bytes)
            {
                template.previews.entry(id).or_insert(image);
            }
        }
        Ok(template)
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

    pub fn has_preview_limits(&self) -> bool {
        children(&self.items).map(Layer).any(|layer| {
            let kind = layer.kind();
            kind == Kind::Unsupported
                || layer.bounds().is_none()
                || (!layer.get("ImageId").trim().is_empty() && self.image_url(&layer).is_none())
                || (kind == Kind::Photo && layer.get("LiveField") != "ImageData")
                || (kind == Kind::LiveText && layer.live_key() == "imported")
                || !matches!(
                    layer.get("ShapeType").as_str(),
                    "" | "Rectangle" | "Ellipse"
                )
                || !matches!(layer.get("BorderSize").as_str(), "" | "0")
                || !matches!(layer.get("ImageFill").as_str(), "" | "Fit" | "Stretch")
                || !matches!(layer.get("OriginIndex").as_str(), "" | "-1" | "0")
        })
    }

    pub fn add(&self, kind: Kind) -> u32 {
        let index = self.len();
        let layer = Layer(self.doc.create_element("DisplayItem").unwrap());
        layer
            .0
            .set_attribute("ItemType", &format!("{PREFIX}{}", kind.xml_name()))
            .unwrap();
        let (width, height) = self.dimensions();
        let (w, h) = match kind {
            Kind::Photo => (0.26, 0.58),
            Kind::Image => (0.30, 0.45),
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
            for (name, value) in [
                ("ShapeType", "Rectangle"),
                ("GradientFill", "Left_Right"),
                (
                    "ImageFill",
                    if kind == Kind::Photo {
                        "Stretch"
                    } else {
                        "Fit"
                    },
                ),
                ("LabelId", if kind == Kind::Photo { "300001" } else { "0" }),
                ("ImageId", " "),
            ] {
                layer.set(name, value);
            }
            if kind == Kind::Photo {
                layer.set("LiveField", "ImageData");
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

    pub fn delete(&mut self, index: u32) {
        let layer = self.layer(index).unwrap();
        layer.0.remove();
        self.remove_unused_image(&layer.get("ImageId"));
    }

    pub fn clear_image(&mut self, layer: &Layer) {
        let old = layer.get("ImageId");
        layer.set("ImageId", " ");
        layer.unset("Text");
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

    pub fn set_image(&mut self, layer: &Layer, data: Uint8Array, name: &str) -> Result<(), String> {
        let image = PreviewImage::new(&data)?;
        let mut random = [0; 19];
        web_sys::window()
            .unwrap()
            .crypto()
            .and_then(|crypto| crypto.get_random_values_with_u8_array(&mut random))
            .map_err(|_| "Could not create an image ID.")?;
        let mut id = String::new();
        for (index, byte) in random.iter().enumerate() {
            if matches!(index, 4 | 8 | 12 | 16) {
                id.push('-');
            }
            write!(&mut id, "{byte:02X}").unwrap();
        }
        let element = self.doc.create_element("Image").unwrap();
        element.set_attribute("Id", &id).unwrap();
        element.set_attribute("Name", name).unwrap();
        element.set_text_content(Some(&String::from(data.to_base64())));
        self.images.append_child(&element).unwrap();
        self.previews.insert(id.clone(), image);
        let old = layer.get("ImageId");
        layer.set("ImageId", &id);
        layer.set("Text", name);
        self.remove_unused_image(&old);
        Ok(())
    }

    pub fn export(&self) -> Result<Vec<u8>, String> {
        let body = XmlSerializer::new()
            .and_then(|serializer| {
                serializer.serialize_to_string(&self.doc.document_element().unwrap())
            })
            .map_err(|_| "Could not write the Net2 XML.")?;
        let bytes: Vec<_> = std::iter::once(0xfeffu16)
            .chain("<?xml version=\"1.0\" encoding=\"utf-16\"?>\r\n".encode_utf16())
            .chain(body.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        if bytes.len() > MAX_XML_BYTES {
            return Err("The exported XML would exceed 32 MB. Use smaller images.".into());
        }
        Ok(bytes)
    }
}
