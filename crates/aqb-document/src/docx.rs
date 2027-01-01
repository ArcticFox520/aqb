use std::sync::atomic::{AtomicBool, Ordering};

use aqb_application::document::{DocumentLimits, ParseError, ParsedDocument};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::ooxml::{check_page_count, office_page, unescape_text, xml_error, OoxmlPackage};

#[derive(Default)]
struct DocxBuilder {
    pages: Vec<Vec<String>>,
    current_page: Vec<String>,
    paragraph: String,
    in_text: usize,
    in_table: bool,
    in_cell: bool,
    cell_text: String,
    row_cells: Vec<String>,
}

impl DocxBuilder {
    fn finish_page(&mut self) {
        let page = std::mem::take(&mut self.current_page);
        self.pages.push(page);
    }

    fn page_break(&mut self) {
        if self.in_cell {
            self.paragraph.push(' ');
            return;
        }
        let text = self.paragraph.trim().to_owned();
        self.paragraph.clear();
        if !text.is_empty() {
            self.current_page.push(text);
        }
        self.finish_page();
    }

    fn finish_paragraph(&mut self) {
        let text = self.paragraph.trim().to_owned();
        self.paragraph.clear();
        if self.in_cell {
            if !text.is_empty() {
                if !self.cell_text.is_empty() {
                    self.cell_text.push(' ');
                }
                self.cell_text.push_str(&text);
            }
        } else if !text.is_empty() {
            self.current_page.push(text);
        }
    }

    fn finish(mut self) -> Vec<Vec<String>> {
        if !self.paragraph.trim().is_empty() {
            self.finish_paragraph();
        }
        if !self.current_page.is_empty() || self.pages.is_empty() {
            self.finish_page();
        }
        self.pages
    }
}

pub(crate) async fn parse_docx(
    bytes: &[u8],
    limits: &DocumentLimits,
    cancel: &AtomicBool,
) -> Result<ParsedDocument, ParseError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }
    let mut package = OoxmlPackage::open(bytes, "word/document.xml")?;
    let xml = package
        .read_xml("word/document.xml")?
        .ok_or_else(|| ParseError::permanent("Office 文档缺少必需的内部结构"))?;
    let pages = extract_docx_pages(&xml)?;
    check_page_count(pages.len(), limits)?;
    let parsed = pages
        .into_iter()
        .enumerate()
        .map(|(index, lines)| office_page(index as i64 + 1, lines.join("\n"), limits))
        .collect();
    Ok(ParsedDocument { pages: parsed })
}

fn extract_docx_pages(xml: &str) -> Result<Vec<Vec<String>>, ParseError> {
    let mut reader = Reader::from_str(xml);
    let mut state = DocxBuilder::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let local = event.local_name().into_inner().to_owned();
                match local.as_str() {
                    "t" => state.in_text += 1,
                    "tbl" => {
                        if !state.in_cell {
                            state.in_table = true;
                        }
                    }
                    "tr" => {
                        if state.in_table && !state.in_cell {
                            state.row_cells.clear();
                        }
                    }
                    "tc" => {
                        if state.in_table && !state.in_cell {
                            state.in_cell = true;
                            state.cell_text.clear();
                        }
                    }
                    "br" => {
                        if is_page_break(&event)? {
                            state.page_break();
                        } else {
                            state.paragraph.push(' ');
                        }
                    }
                    "lastRenderedPageBreak" => state.page_break(),
                    "tab" => state.paragraph.push('\t'),
                    "cr" => state.paragraph.push('\n'),
                    _ => {}
                }
            }
            Ok(Event::Empty(event)) => {
                let local = event.local_name().into_inner().to_owned();
                match local.as_str() {
                    "br" => {
                        if is_page_break(&event)? {
                            state.page_break();
                        } else {
                            state.paragraph.push(' ');
                        }
                    }
                    "lastRenderedPageBreak" => state.page_break(),
                    "tab" => state.paragraph.push('\t'),
                    "cr" => state.paragraph.push('\n'),
                    _ => {}
                }
            }
            Ok(Event::Text(text)) => {
                if state.in_text > 0 {
                    state.paragraph.push_str(&unescape_text(&text)?);
                }
            }
            Ok(Event::End(event)) => {
                let local = event.local_name().into_inner().to_owned();
                match local.as_str() {
                    "t" => state.in_text = state.in_text.saturating_sub(1),
                    "p" => state.finish_paragraph(),
                    "tc" => {
                        if state.in_cell {
                            let text = state.cell_text.trim().to_owned();
                            state.row_cells.push(text);
                            state.cell_text.clear();
                            state.in_cell = false;
                        }
                    }
                    "tr" => {
                        if state.in_table && !state.in_cell && !state.row_cells.is_empty() {
                            let row = state.row_cells.join("\t");
                            if !row.trim().is_empty() {
                                state.current_page.push(row);
                            }
                            state.row_cells.clear();
                        }
                    }
                    "tbl" => {
                        if !state.in_cell {
                            state.in_table = false;
                            state.row_cells.clear();
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(xml_error()),
            _ => {}
        }
    }
    Ok(state.finish())
}

fn is_page_break(element: &BytesStart<'_>) -> Result<bool, ParseError> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| xml_error())?;
        if attribute.key.local_name().as_ref() == "type" {
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| xml_error())?;
            return Ok(value.eq_ignore_ascii_case("page"));
        }
    }
    Ok(false)
}
