//! SLS12 barcode label sheets. Replaces `SLS12_TitleBarcodes.V6_2.py` (pylibdmtx + fpdf2 + PyPDF2).
//!
//! Default [`Layout`] reproduces the V6.2 script exactly (verified by rasterized diff against the
//! original toolchain); every value is a user setting so print alignment can be tuned.
//! See `docs/label-layout.md`.

pub mod dm;
mod helvetica;

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
use serde::{Deserialize, Serialize};

const PT_PER_MM: f64 = 72.0 / 25.4;
/// US Letter in mm (fpdf `format='letter'`).
const PAGE_W_MM: f64 = 215.9;
const PAGE_H_MM: f64 = 279.4;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("barcode {0:?} must be 1-10 digits (DataMatrix 8x18 capacity)")]
    BadBarcode(String),
    #[error("position {0} is outside the sheet (1-{1})")]
    BadPosition(u32, u32),
    #[error("unknown media format {0}")]
    BadFormat(u32),
}
pub type Result<T> = std::result::Result<T, Error>;

/// One media format (label colour coding). Legacy ids: 1 DVD, 2 Blu-ray, 3 4K UHD,
/// 4 Nintendo, 5 Xbox, 6 PlayStation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaFormat {
    pub id: u32,
    pub name: String,
    pub rgb: [u8; 3],
}

pub fn default_formats() -> Vec<MediaFormat> {
    let f = |id, name: &str, rgb| MediaFormat { id, name: name.into(), rgb };
    vec![
        f(1, "DVD", [255, 255, 255]),
        f(2, "Blu-ray", [110, 175, 225]),
        f(3, "4K UHD", [255, 165, 0]),
        f(4, "Nintendo", [255, 255, 0]),
        f(5, "Xbox", [0, 255, 0]),
        f(6, "PlayStation", [0, 0, 139]),
    ]
}

/// A DataMatrix copy on the label, relative to the label origin (mm).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CodePlacement {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// rotated 90 degrees clockwise (PIL `rotate(-90, expand=True)`)
    pub rotated: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum SquareFill {
    Format,
    Black,
    /// Not drawn (turns a square off without losing its position, #10).
    None,
}

/// Filled "security" square, relative to the label origin (mm).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Square {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub fill: SquareFill,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum TextPart {
    /// barcode digits [0..5)
    BarcodeHead,
    /// barcode digits [5..)
    BarcodeTail,
    /// first half of the title code
    TitleHead,
    /// second half of the title code
    TitleTail,
}

/// Right-aligned text cell (fpdf `set_xy(x, y); cell(w, h, text, align='R')`), relative to the
/// label origin (mm).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextCell {
    pub x: f64,
    pub y: f64,
    pub part: TextPart,
}

/// Full label-sheet geometry. Defaults = V6.2 script.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    pub columns: u32,
    pub rows: u32,
    /// The script places 1 sheet-inch at 24 mm (not 25.4) - deliberate printer tuning.
    pub sheet_scale_mm_per_in: f64,
    pub margin_left_in: f64,
    pub margin_top_in: f64,
    pub label_width_in: f64,
    pub label_height_in: f64,
    pub spacing_h_in: f64,
    pub spacing_v_in: f64,
    /// Label origin = sheet cell origin + this offset (script: `center_x = base_x + 15`).
    pub origin_offset_x_mm: f64,
    pub origin_offset_y_mm: f64,
    /// Whole-sheet nudge for printer alignment (not in the script; 0 = script output).
    pub nudge_x_mm: f64,
    pub nudge_y_mm: f64,
    pub codes: Vec<CodePlacement>,
    pub squares: Vec<Square>,
    pub texts: Vec<TextCell>,
    pub font_size_pt: f64,
    pub text_cell_w_mm: f64,
    pub text_cell_h_mm: f64,
    /// fpdf cell margin (1 mm)
    pub text_cell_margin_mm: f64,
    /// pylibdmtx output geometry: module size and quiet zone in source pixels
    pub dm_module_px: f64,
    pub dm_margin_px: f64,
}

impl Default for Layout {
    fn default() -> Self {
        let code = |x, y, w, h, rotated| CodePlacement { x, y, w, h, rotated };
        let sq = |x, y, fill| Square { x, y, size: 6.0, fill };
        let tx = |x, y, part| TextCell { x, y, part };
        Layout {
            columns: 4,
            rows: 5,
            sheet_scale_mm_per_in: 24.0,
            margin_left_in: 0.68,
            margin_top_in: 0.68,
            label_width_in: 1.57,
            label_height_in: 1.57,
            spacing_h_in: 0.35,
            spacing_v_in: 0.35,
            origin_offset_x_mm: 15.0,
            origin_offset_y_mm: 10.0,
            nudge_x_mm: 0.0,
            nudge_y_mm: 0.0,
            codes: vec![
                code(0.0, 4.0, 14.0, 6.0, false),
                code(0.0, 32.0, 14.0, 6.0, false),
                code(-10.0, 14.0, 6.0, 14.0, true),
                code(18.0, 14.0, 6.0, 14.0, true),
            ],
            squares: vec![
                sq(15.0, 7.0, SquareFill::Format),
                sq(-6.0, 7.0, SquareFill::Black),
                sq(-6.0, 29.0, SquareFill::Format),
                sq(15.0, 29.0, SquareFill::Black),
            ],
            texts: vec![
                tx(-4.0, 31.0, TextPart::BarcodeHead),
                tx(-4.0, 33.0, TextPart::BarcodeTail),
                tx(7.0, 20.0, TextPart::TitleHead),
                tx(7.0, 22.0, TextPart::TitleTail),
            ],
            font_size_pt: 5.0,
            text_cell_w_mm: 4.0,
            text_cell_h_mm: 1.0,
            text_cell_margin_mm: 1.0,
            dm_module_px: 5.0,
            dm_margin_px: 10.0,
        }
    }
}

impl Layout {
    pub fn positions(&self) -> u32 {
        self.columns * self.rows
    }

    /// Label origin (mm, top-left page coordinates) for a 1-based, row-major position.
    pub fn origin(&self, position: u32) -> Result<(f64, f64)> {
        if position == 0 || position > self.positions() {
            return Err(Error::BadPosition(position, self.positions()));
        }
        let p = position - 1;
        let (row, col) = ((p / self.columns) as f64, (p % self.columns) as f64);
        let s = self.sheet_scale_mm_per_in;
        let x = s * (self.margin_left_in + col * (self.label_width_in + self.spacing_h_in));
        let y = s * (self.margin_top_in + row * (self.label_height_in + self.spacing_v_in));
        Ok((x + self.origin_offset_x_mm + self.nudge_x_mm, y + self.origin_offset_y_mm + self.nudge_y_mm))
    }
}

/// One label to print.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub position: u32,
    pub barcode: String,
    pub format_id: u32,
    pub title: String,
}

/// First 6 + last 6 alphanumeric characters of the title, uppercased (`extract_title_code`).
pub fn title_code(title: &str) -> String {
    let clean: String = title.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect();
    let chars: Vec<char> = clean.chars().collect();
    let first: String = chars.iter().take(6).collect();
    let last: String = chars[chars.len().saturating_sub(6)..].iter().collect();
    first + &last
}

fn split_at_char(s: &str, n: usize) -> (String, String) {
    let i = s.char_indices().nth(n).map(|(i, _)| i).unwrap_or(s.len());
    (s[..i].to_string(), s[i..].to_string())
}

pub fn validate_barcode(barcode: &str) -> Result<()> {
    if barcode.is_empty() || barcode.len() > 10 || !barcode.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadBarcode(barcode.to_string()));
    }
    Ok(())
}

/// Render a one-page Letter PDF with the given labels.
pub fn render_sheet(labels: &[Label], layout: &Layout, formats: &[MediaFormat]) -> Result<Vec<u8>> {
    let mut content = Content::new();
    for l in labels {
        draw_label(&mut content, l, layout, formats)?;
    }
    let content = content.finish();

    let (catalog, tree, page, font, stream) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5));
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree).kids([page]).count(1);
    let mut p = pdf.page(page);
    p.media_box(Rect::new(0.0, 0.0, (PAGE_W_MM * PT_PER_MM) as f32, (PAGE_H_MM * PT_PER_MM) as f32));
    p.parent(tree);
    p.contents(stream);
    p.resources().fonts().pair(Name(b"F1"), font);
    p.finish();
    pdf.type1_font(font).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.stream(stream, &content);
    let mut info = pdf.document_info(Ref::new(6));
    info.producer(pdf_writer::TextStr("RB TitleManager"));
    info.finish();
    Ok(pdf.finish())
}

/// mm (top-left origin) -> PDF points (bottom-left origin)
fn px(x_mm: f64) -> f32 {
    (x_mm * PT_PER_MM) as f32
}
fn py(y_mm: f64) -> f32 {
    ((PAGE_H_MM - y_mm) * PT_PER_MM) as f32
}

fn fill_rect(c: &mut Content, x: f64, y: f64, w: f64, h: f64) {
    c.rect(px(x), py(y + h), (w * PT_PER_MM) as f32, (h * PT_PER_MM) as f32);
    c.fill_nonzero();
}

fn draw_label(c: &mut Content, l: &Label, layout: &Layout, formats: &[MediaFormat]) -> Result<()> {
    validate_barcode(&l.barcode)?;
    let fmt = formats.iter().find(|f| f.id == l.format_id).ok_or(Error::BadFormat(l.format_id))?;
    let (ox, oy) = layout.origin(l.position)?;
    let modules = dm::encode_8x18(&l.barcode).ok_or_else(|| Error::BadBarcode(l.barcode.clone()))?;
    let (mr, mc) = (modules.len(), modules[0].len()); // 8 x 18
    let (m, q) = (layout.dm_module_px, layout.dm_margin_px);

    // DataMatrix copies: source image is (mc*m + 2q) x (mr*m + 2q) px, stretched into w x h mm.
    c.set_fill_gray(0.0);
    for p in &layout.codes {
        let (img_w, img_h) = if p.rotated {
            (mr as f64 * m + 2.0 * q, mc as f64 * m + 2.0 * q)
        } else {
            (mc as f64 * m + 2.0 * q, mr as f64 * m + 2.0 * q)
        };
        let (sx, sy) = (p.w / img_w, p.h / img_h);
        for (r, row) in modules.iter().enumerate() {
            for (col, &dark) in row.iter().enumerate() {
                if !dark {
                    continue;
                }
                // clockwise rotation: source (col, r) -> (mr-1-r, col)
                let (gx, gy) = if p.rotated { ((mr - 1 - r) as f64, col as f64) } else { (col as f64, r as f64) };
                fill_rect(c, ox + p.x + (q + gx * m) * sx, oy + p.y + (q + gy * m) * sy, m * sx, m * sy);
            }
        }
    }

    // security squares
    for s in &layout.squares {
        if s.size <= 0.0 {
            continue;
        }
        match s.fill {
            SquareFill::Format => {
                let [r, g, b] = fmt.rgb;
                c.set_fill_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            }
            SquareFill::Black => {
                c.set_fill_gray(0.0);
            }
            SquareFill::None => continue,
        }
        fill_rect(c, ox + s.x, oy + s.y, s.size, s.size);
    }

    // text
    c.set_fill_gray(0.0);
    let code = title_code(&l.title);
    let half = code.chars().count() / 2;
    let (bh, bt) = split_at_char(&l.barcode, 5);
    let (th, tt) = split_at_char(&code, half);
    let font_mm = layout.font_size_pt / PT_PER_MM;
    for t in &layout.texts {
        let s = match t.part {
            TextPart::BarcodeHead => &bh,
            TextPart::BarcodeTail => &bt,
            TextPart::TitleHead => &th,
            TextPart::TitleTail => &tt,
        };
        if s.is_empty() {
            continue;
        }
        let bytes = helvetica::win_ansi(s);
        let width_mm = helvetica::width(&bytes) * font_mm;
        let x = ox + t.x + layout.text_cell_w_mm - layout.text_cell_margin_mm - width_mm;
        let baseline = oy + t.y + 0.5 * layout.text_cell_h_mm + 0.3 * font_mm;
        c.begin_text();
        c.set_font(Name(b"F1"), layout.font_size_pt as f32);
        c.next_line(px(x), py(baseline));
        c.show(Str(&bytes));
        c.end_text();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_codes() {
        assert_eq!(title_code("The Phoenix Incident"), "THEPHOCIDENT");
        assert_eq!(title_code("A"), "AA");
        assert_eq!(title_code("3:10 to Yuma (2007)"), "310TOYMA2007");
        assert_eq!(title_code(""), "");
    }

    /// #10: a square with Fill = None (or size 0) draws nothing; only Format squares set an RGB fill.
    #[test]
    fn square_fill_none_draws_nothing() {
        let label = Label { position: 1, barcode: "200000001".into(), format_id: 6, title: "Test".into() };
        let formats = default_formats();
        let rgb_fills = |layout: &Layout| {
            let pdf = render_sheet(std::slice::from_ref(&label), layout, &formats).unwrap();
            String::from_utf8_lossy(&pdf).matches(" rg\n").count()
        };
        let mut l = Layout::default();
        let format_squares = l.squares.iter().filter(|s| s.fill == SquareFill::Format).count();
        assert_eq!(rgb_fills(&l), format_squares);
        l.squares[0].fill = SquareFill::None;
        assert_eq!(rgb_fills(&l), format_squares - 1);
        l.squares[2].size = 0.0;
        assert_eq!(rgb_fills(&l), format_squares - 2);
        // a fractional size is drawn at that size
        l.squares[1].size = 1.5;
        let pdf = String::from_utf8_lossy(&render_sheet(&[label.clone()], &l, &formats).unwrap()).to_string();
        let w = format!("{} {}", (1.5 * PT_PER_MM) as f32, (1.5 * PT_PER_MM) as f32);
        assert!(pdf.contains(&format!("{w} re")), "1.5 mm square missing");
    }

    #[test]
    fn origins_match_script() {
        let l = Layout::default();
        // position 7: row 1, col 2 -> base (108.48, 62.4) + (15, 10)
        let (x, y) = l.origin(7).unwrap();
        assert!((x - 123.48).abs() < 1e-9 && (y - 72.4).abs() < 1e-9);
        assert!(l.origin(21).is_err() && l.origin(0).is_err());
    }
}
