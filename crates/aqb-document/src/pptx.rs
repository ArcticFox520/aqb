use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use aqb_application::document::{DocumentLimits, ParseError, ParsedDocument};
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use crate::ooxml::{
    check_page_count, failed_office_page, office_page, unescape_text, xml_error, OoxmlPackage,
};

pub(crate) async fn parse_pptx(
    bytes: &[u8],
    limits: &DocumentLimits,
    cancel: &AtomicBool,
) -> Result<ParsedDocument, ParseError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }
    let mut package = OoxmlPackage::open(bytes, "ppt/presentation.xml")?;
    let presentation_xml = package
        .read_xml("ppt/presentation.xml")?
        .ok_or_else(|| ParseError::permanent("PPTX 缺少必需的 presentation 结构"))?;
    let slide_ids = slide_relationship_ids(&presentation_xml)?;
    if slide_ids.is_empty() {
        return Err(ParseError::permanent("PPTX 没有可解析的幻灯片"));
    }
    check_page_count(slide_ids.len(), limits)?;

    let relationships = match package.read_xml("ppt/_rels/presentation.xml.rels")? {
        Some(xml) => parse_relationships(&xml)?,
        None => HashMap::new(),
    };

    let mut pages = Vec::with_capacity(slide_ids.len());
    for (index, relationship_id) in slide_ids.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return Err(ParseError::retryable("文档解析已取消"));
        }
        let page_no = index as i64 + 1;
        let Some(target) = relationships.get(relationship_id) else {
            pages.push(failed_office_page(page_no, "PPTX 幻灯片关系缺失"));
            continue;
        };
        let part = resolve_part("ppt", target);
        match package.read_xml(&part) {
            Ok(Some(xml)) => match extract_slide_text(&xml) {
                Ok(text) => pages.push(office_page(page_no, text, limits)),
                Err(_) => pages.push(failed_office_page(page_no, "幻灯片内容无法解析")),
            },
            Ok(None) => pages.push(failed_office_page(page_no, "幻灯片文件缺失")),
            Err(error) => pages.push(failed_office_page(page_no, error.message)),
        }
    }
    Ok(ParsedDocument { pages })
}

fn slide_relationship_ids(xml: &str) -> Result<Vec<String>, ParseError> {
    let mut reader = Reader::from_str(xml);
    let mut ids = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) | Ok(Event::Empty(event))
                if event.local_name().as_ref() == "sldId" =>
            {
                let mut relationship_id = None;
                for attribute in event.attributes() {
                    let attribute = attribute.map_err(|_| xml_error())?;
                    let key = attribute.key.as_ref();
                    if key != "id" && key.ends_with(":id") {
                        relationship_id = Some(
                            attribute
                                .normalized_value(XmlVersion::Implicit1_0)
                                .map_err(|_| xml_error())?
                                .into_owned(),
                        );
                    }
                }
                let relationship_id = relationship_id
                    .ok_or_else(|| ParseError::permanent("PPTX 幻灯片缺少关系标识"))?;
                ids.push(relationship_id);
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(xml_error()),
            _ => {}
        }
    }
    Ok(ids)
}

fn parse_relationships(xml: &str) -> Result<HashMap<String, String>, ParseError> {
    let mut reader = Reader::from_str(xml);
    let mut relationships = HashMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) | Ok(Event::Empty(event))
                if event.local_name().as_ref() == "Relationship" =>
            {
                let mut id = None;
                let mut target = None;
                for attribute in event.attributes() {
                    let attribute = attribute.map_err(|_| xml_error())?;
                    let value = attribute
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map_err(|_| xml_error())?
                        .into_owned();
                    match attribute.key.local_name().as_ref() {
                        "Id" => id = Some(value),
                        "Target" => target = Some(value),
                        _ => {}
                    }
                }
                if let (Some(id), Some(target)) = (id, target) {
                    relationships.insert(id, target);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(xml_error()),
            _ => {}
        }
    }
    Ok(relationships)
}

fn resolve_part(base: &str, target: &str) -> String {
    if let Some(target) = target.strip_prefix('/') {
        return target.to_owned();
    }
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn extract_slide_text(xml: &str) -> Result<String, ParseError> {
    let mut reader = Reader::from_str(xml);
    let mut paragraphs = Vec::new();
    let mut current = String::new();
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => match event.local_name().as_ref() {
                "p" => {
                    current.clear();
                }
                "t" => in_text = true,
                _ => {}
            },
            Ok(Event::End(event)) => match event.local_name().as_ref() {
                "t" => in_text = false,
                "p" => {
                    let text = current.trim();
                    if !text.is_empty() {
                        paragraphs.push(text.to_owned());
                    }
                    current.clear();
                }
                _ => {}
            },
            Ok(Event::Text(text)) => {
                if in_text {
                    current.push_str(&unescape_text(&text)?);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(xml_error()),
            _ => {}
        }
    }
    if !current.trim().is_empty() {
        paragraphs.push(current.trim().to_owned());
    }
    Ok(paragraphs.join("\n"))
}
