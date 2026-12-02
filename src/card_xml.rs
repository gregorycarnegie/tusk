//! Read and write Net2 XML around the DOM used by the designer.
use std::borrow::Cow;

use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Node, ProcessingInstruction};
use xml::{
    EmitterConfig, Encoding, EventWriter, ParserConfig,
    common::{XmlVersion, is_xml10_char},
    escape::{escape_str_attribute, escape_str_pcdata},
    namespace::{NS_XML_PREFIX, NS_XMLNS_PREFIX, NS_XMLNS_URI},
    reader::XmlEvent as ReadEvent,
    writer::XmlEvent as WriteEvent,
};

const MALFORMED: &str = "The template contains malformed XML.";
const WRITE_ERROR: &str = "Could not write the Net2 XML.";

fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, &'static str> {
    const INVALID: &str = "Use an XML file encoded as UTF-8 or UTF-16.";
    let (bytes, little_endian) = match bytes {
        [0xff, 0xfe, rest @ ..] => (rest, true),
        [0xfe, 0xff, rest @ ..] => (rest, false),
        [b'<', 0, ..] => (bytes, true),
        [0, b'<', ..] => (bytes, false),
        _ => {
            return std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
                .map(Cow::Borrowed)
                .map_err(|_| INVALID);
        }
    };
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(INVALID);
    }
    let units: Vec<_> = if little_endian {
        pairs.iter().copied().map(u16::from_le_bytes).collect()
    } else {
        pairs.iter().copied().map(u16::from_be_bytes).collect()
    };
    String::from_utf16(&units)
        .map(Cow::Owned)
        .map_err(|_| INVALID)
}

pub fn parse(bytes: &[u8]) -> Result<Document, &'static str> {
    let source = decode(bytes)?;
    let source = source.trim_start();
    if source.is_empty() {
        return Err("The XML template is empty.");
    }
    // Some Net2 templates declare UTF-16 even though the bytes are UTF-8.
    let events = ParserConfig::new()
        .override_encoding(Some(Encoding::Utf8))
        .ignore_invalid_encoding_declarations(true)
        .allow_multiple_root_elements(false)
        .ignore_comments(false)
        .create_reader(source.as_bytes());
    let doc = Document::new().map_err(|_| "Could not read the XML template.")?;
    let mut parent = Node::from(doc.clone());
    for event in events {
        let node: Node = match event.map_err(|_| MALFORMED)? {
            ReadEvent::StartElement {
                name,
                attributes,
                namespace,
            } => {
                let element = doc
                    .create_element_ns(name.namespace_ref(), &name.borrow().to_repr())
                    .map_err(|_| MALFORMED)?;
                for (prefix, uri) in namespace.iter() {
                    if matches!(prefix, NS_XML_PREFIX | NS_XMLNS_PREFIX) {
                        continue;
                    }
                    let inherited = parent.lookup_namespace_uri(Some(prefix));
                    if inherited.as_deref().unwrap_or("") == uri {
                        continue;
                    }
                    let name = if prefix.is_empty() {
                        "xmlns".to_owned()
                    } else {
                        format!("xmlns:{prefix}")
                    };
                    element
                        .set_attribute_ns(Some(NS_XMLNS_URI), &name, uri)
                        .map_err(|_| MALFORMED)?;
                }
                for attr in attributes {
                    element
                        .set_attribute_ns(
                            attr.name.namespace_ref(),
                            &attr.name.borrow().to_repr(),
                            &attr.value,
                        )
                        .map_err(|_| MALFORMED)?;
                }
                parent.append_child(&element).map_err(|_| MALFORMED)?;
                parent = element.into();
                continue;
            }
            ReadEvent::EndElement { .. } => {
                parent = parent.parent_node().ok_or(MALFORMED)?;
                continue;
            }
            ReadEvent::Characters(text) | ReadEvent::Whitespace(text) => {
                doc.create_text_node(&text).into()
            }
            ReadEvent::CData(text) => doc
                .create_cdata_section(&text)
                .map_err(|_| MALFORMED)?
                .into(),
            ReadEvent::Comment(text) => doc.create_comment(&text).into(),
            ReadEvent::ProcessingInstruction { name, data } => doc
                .create_processing_instruction(&name, data.as_deref().unwrap_or(""))
                .map_err(|_| MALFORMED)?
                .into(),
            ReadEvent::Doctype { .. } => {
                return Err("Net2 templates must not contain a document type declaration.");
            }
            _ => continue,
        };
        parent.append_child(&node).map_err(|_| MALFORMED)?;
    }
    Ok(doc)
}

fn write_start(
    writer: &mut EventWriter<Vec<u8>>,
    element: &Element,
    default_namespace: &mut Option<String>,
) -> Result<(), &'static str> {
    let attributes = element.attributes();
    let mut attributes: Vec<_> = (0..attributes.length())
        .filter_map(|index| attributes.item(index))
        .map(|attr| (attr.name(), attr.value()))
        .collect();
    if let Some((_, uri)) = attributes.iter().find(|(name, _)| name == "xmlns") {
        *default_namespace = (!uri.is_empty()).then(|| uri.clone());
    } else if element.prefix().is_none() {
        let uri = element.namespace_uri();
        if uri != *default_namespace {
            // A newly created Net2 node can be in no namespace inside an imported default one.
            attributes.push(("xmlns".into(), uri.clone().unwrap_or_default()));
            *default_namespace = uri;
        }
    }
    let values: Vec<_> = attributes
        .iter()
        .map(|(_, value)| {
            if !value.chars().all(is_xml10_char) {
                return Err(WRITE_ERROR);
            }
            let escaped = escape_str_attribute(value);
            // The crate escapes CR and LF in attributes. XML normalizes literal tabs too.
            Ok(if escaped.contains('\t') {
                Cow::Owned(escaped.replace('\t', "&#x9;"))
            } else {
                escaped
            })
        })
        .collect::<Result<_, _>>()?;
    let tag = element.tag_name();
    let mut start = WriteEvent::start_element(tag.as_str());
    for ((name, _), value) in attributes.iter().zip(&values) {
        start = start.attr(name.as_str(), value);
    }
    writer.write(start).map_err(|_| WRITE_ERROR)
}

fn write_content(writer: &mut EventWriter<Vec<u8>>, node: &Node) -> Result<(), &'static str> {
    let data = node.node_value().unwrap_or_default();
    if !data.chars().all(is_xml10_char) {
        return Err(WRITE_ERROR);
    }
    match node.node_type() {
        Node::TEXT_NODE => {
            let escaped = escape_str_pcdata(&data);
            if escaped.contains('\r') {
                writer.write(WriteEvent::characters(&escaped.replace('\r', "&#xD;")))
            } else {
                writer.write(WriteEvent::characters(&escaped))
            }
        }
        Node::CDATA_SECTION_NODE => writer.write(WriteEvent::CData(&data)),
        Node::COMMENT_NODE => writer.write(WriteEvent::Comment(&data)),
        Node::PROCESSING_INSTRUCTION_NODE => writer.write(WriteEvent::processing_instruction(
            &node.unchecked_ref::<ProcessingInstruction>().target(),
            (!data.is_empty()).then_some(data.as_str()),
        )),
        _ => Ok(()),
    }
    .map_err(|_| WRITE_ERROR)
}

pub fn write(root: &Element) -> Result<Vec<u8>, &'static str> {
    let mut config = EmitterConfig::new().autopad_comments(false);
    config.perform_escaping = false;
    let mut writer = config.create_writer(Vec::new());
    writer
        .write(WriteEvent::StartDocument {
            version: XmlVersion::Version10,
            encoding: Some("utf-16"),
            standalone: None,
        })
        .and_then(|_| writer.write(WriteEvent::characters("\r\n")))
        .map_err(|_| WRITE_ERROR)?;

    let root: &Node = root.as_ref();
    let mut node = root.clone();
    let mut namespaces = vec![None];
    loop {
        if let Some(element) = node.dyn_ref::<Element>() {
            let mut default_namespace = namespaces.last().cloned().flatten();
            write_start(&mut writer, element, &mut default_namespace)?;
            namespaces.push(default_namespace);
        } else {
            write_content(&mut writer, &node)?;
        }
        if let Some(child) = node.first_child() {
            node = child;
            continue;
        }
        loop {
            if node.node_type() == Node::ELEMENT_NODE {
                writer
                    .write(WriteEvent::end_element())
                    .map_err(|_| WRITE_ERROR)?;
                namespaces.pop();
            }
            if node.is_same_node(Some(root)) {
                let body = writer.into_inner();
                let text = std::str::from_utf8(&body).map_err(|_| WRITE_ERROR)?;
                return Ok(std::iter::once(0xfeff)
                    .chain(text.encode_utf16())
                    .flat_map(u16::to_le_bytes)
                    .collect());
            }
            if let Some(sibling) = node.next_sibling() {
                node = sibling;
                break;
            }
            node = node.parent_node().ok_or(WRITE_ERROR)?;
        }
    }
}
