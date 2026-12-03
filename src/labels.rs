use typst::foundations::{Dict, IntoValue, Value};
use typst_as_lib::typst_kit_options::TypstKitFontOptions;
use typst_as_lib::{TypstEngine, TypstTemplateMainFile};
use typst_layout::PagedDocument;

use crate::report::Recipient;

pub const LABELS_PER_PAGE: usize = 14;

const LABEL_SHEET_TEMPLATE: &str = include_str!("./templates/shipping_labels.typ");

#[derive(Debug, Clone)]
pub enum LabelCell {
    Placeholder(String),
    Customer {
        name: String,
        lines: Vec<String>,
        no_address: bool,
    },
}

impl IntoValue for LabelCell {
    fn into_value(self) -> Value {
        let mut dict = Dict::new();
        match self {
            LabelCell::Placeholder(text) => {
                dict.insert("kind".into(), "placeholder".into_value());
                dict.insert("text".into(), text.into_value());
            }
            LabelCell::Customer {
                name,
                lines,
                no_address,
            } => {
                dict.insert("kind".into(), "customer".into_value());
                dict.insert("name".into(), name.into_value());
                dict.insert("lines".into(), lines.into_value());
                dict.insert("no_address".into(), no_address.into_value());
            }
        }
        Value::Dict(dict)
    }
}

struct SheetInput {
    pages: Vec<Vec<LabelCell>>,
}

impl From<SheetInput> for Dict {
    fn from(value: SheetInput) -> Self {
        let mut dict = Dict::new();
        dict.insert("pages".into(), value.pages.into_value());
        dict
    }
}

pub fn build_typst_engine() -> TypstEngine<TypstTemplateMainFile> {
    TypstEngine::builder()
        .main_file(LABEL_SHEET_TEMPLATE)
        .search_fonts_with(
            TypstKitFontOptions::default()
                .include_system_fonts(false)
                .include_embedded_fonts(true),
        )
        .build()
}

pub fn pages(recipients: &[Recipient]) -> Vec<Vec<LabelCell>> {
    if recipients.is_empty() {
        return vec![vec![LabelCell::Placeholder(
            "No subscribers found.".to_string(),
        )]];
    }
    recipients
        .chunks(LABELS_PER_PAGE)
        .map(|page| {
            page.iter()
                .map(|recipient| LabelCell::Customer {
                    name: recipient.name.clone(),
                    lines: recipient.lines.clone(),
                    no_address: recipient.lines.is_empty(),
                })
                .collect()
        })
        .collect()
}

pub fn render_pdf(
    engine: &TypstEngine<TypstTemplateMainFile>,
    pages: Vec<Vec<LabelCell>>,
) -> Result<Vec<u8>, String> {
    let doc: PagedDocument = engine
        .compile_with_input(SheetInput { pages })
        .output
        .map_err(|err| format!("typst compilation failed: {err}"))?;
    typst_pdf::pdf(&doc, &typst_pdf::PdfOptions::default())
        .map_err(|err| format!("typst PDF export failed: {err:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Kind;
    use chrono::NaiveDate;

    fn recipient(index: usize, lines: Vec<String>) -> Recipient {
        Recipient {
            name: format!("Comrade {index} & Co."),
            email: format!("c{index}@example.com"),
            lines,
            kind: Kind::Monthly,
            amount_cents: 500,
            last_order: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            order_id: format!("ORDER-{index}"),
            note: String::new(),
        }
    }

    #[test]
    fn label_sheet_compiles_to_multi_page_pdf() {
        let mut recipients: Vec<Recipient> = (0..16)
            .map(|i| {
                recipient(
                    i,
                    vec![
                        "1 Union St".to_string(),
                        "Ipswich QLD 4305".to_string(),
                        "Australia".to_string(),
                    ],
                )
            })
            .collect();
        recipients.push(recipient(16, Vec::new()));

        let pages = pages(&recipients);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].len(), 3);

        let pdf = render_pdf(&build_typst_engine(), pages).expect("label sheet should compile");
        let document = lopdf::Document::load_mem(&pdf).expect("output should be a PDF");
        assert_eq!(document.get_pages().len(), 2);
    }

    #[test]
    fn empty_list_still_renders() {
        let pdf =
            render_pdf(&build_typst_engine(), pages(&[])).expect("empty sheet should compile");
        assert!(pdf.starts_with(b"%PDF"));
    }
}
