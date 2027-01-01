use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};

use aqb_application::document::{DocumentLimits, ParseError, ParsedDocument};
use calamine::{open_workbook_from_rs, Reader, SheetType, Xlsx};

use crate::ooxml::{check_page_count, failed_office_page, office_page, OoxmlPackage};

pub(crate) async fn parse_xlsx(
    bytes: &[u8],
    limits: &DocumentLimits,
    cancel: &AtomicBool,
) -> Result<ParsedDocument, ParseError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }
    let _package = OoxmlPackage::open(bytes, "xl/workbook.xml")?;
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes))
        .map_err(|_| ParseError::permanent("XLSX 文件无法读取或已损坏"))?;
    let sheets: Vec<String> = workbook
        .sheets_metadata()
        .iter()
        .filter(|sheet| matches!(sheet.typ, SheetType::WorkSheet))
        .map(|sheet| sheet.name.clone())
        .collect();
    if sheets.is_empty() {
        return Err(ParseError::permanent("XLSX 没有可解析的工作表"));
    }
    check_page_count(sheets.len(), limits)?;

    let mut pages = Vec::with_capacity(sheets.len());
    for (index, sheet_name) in sheets.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return Err(ParseError::retryable("文档解析已取消"));
        }
        let page_no = index as i64 + 1;
        let page = match sheet_text(&mut workbook, sheet_name) {
            Ok(text) => office_page(page_no, text, limits),
            Err(message) => failed_office_page(page_no, message),
        };
        pages.push(page);
    }
    Ok(ParsedDocument { pages })
}

fn sheet_text(workbook: &mut Xlsx<Cursor<&[u8]>>, sheet_name: &str) -> Result<String, String> {
    let values = workbook
        .worksheet_range(sheet_name)
        .map_err(|_| "工作表内容无法读取".to_owned())?;
    let formulas = workbook
        .worksheet_formula(sheet_name)
        .map_err(|_| "工作表公式无法读取".to_owned())?;

    let mut rows: BTreeMap<u32, BTreeMap<u32, String>> = BTreeMap::new();
    let (start_row, start_col) = values.start().unwrap_or((0, 0));
    for (row, column, data) in values.used_cells() {
        let text = data.to_string();
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        rows.entry(start_row + row as u32)
            .or_default()
            .insert(start_col + column as u32, text.to_owned());
    }
    let (formula_start_row, formula_start_col) = formulas.start().unwrap_or((0, 0));
    for (row, column, formula) in formulas.used_cells() {
        let formula = formula.trim();
        if formula.is_empty() {
            continue;
        }
        rows.entry(formula_start_row + row as u32)
            .or_default()
            .insert(formula_start_col + column as u32, formula.to_owned());
    }

    let sheet_header = sheet_name.replace(['\t', '\n', '\r'], " ");
    let mut lines = vec![sheet_header];
    for columns in rows.values() {
        let last_column = columns.keys().next_back().copied().unwrap_or(0);
        let mut cells = Vec::with_capacity(last_column as usize + 1);
        for column in 0..=last_column {
            cells.push(columns.get(&column).map(String::as_str).unwrap_or(""));
        }
        lines.push(cells.join("\t"));
    }
    Ok(lines.join("\n"))
}
