//! The invoice PDF: one invoice page, then the sales agreement with the customer's signature.
//!
//! Every page carries the Hoksi Haus logo (see `logo.rs`). Text uses the PDF standard fonts (Helvetica, not embedded) in WinAnsi encoding, so only
//! Latin-1 characters plus € and typographic quotes print; anything else becomes "?". The typed
//! signature uses Playwrite TZ (SIL Open Font License, see fonts/OFL-PlaywriteTZ.txt), embedded.

use orders::agreement as ag;
use orders::api::{InvoiceItem, SignatureMode, SignatureRecord, fmt_euro};
use orders::form::{Delivery, OrderKind, Payment};
use pdf_writer::types::{LineCapStyle, LineJoinStyle};
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use crate::logo::Logo;

static SIGNATURE_FONT: &[u8] = include_bytes!("../fonts/PlaywriteTZ-latin-400.ttf");

/// The seller's details, from Worker secrets (never in the repo).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seller {
    pub name: String,
    /// Lines separated by commas or newlines.
    pub address: String,
    pub phone: String,
    pub email: String,
    pub iban: String,
    pub bic: String,
    /// Printed under the total, e.g. the small-business VAT note. Empty: nothing.
    pub tax_note: String,
}

pub struct InvoiceInput<'a> {
    pub seller: &'a Seller,
    pub order_number: &'a str,
    pub kind: OrderKind,
    pub buy_ball: bool,
    /// RFC 3339.
    pub created_at: &'a str,
    /// YYYY-MM-DD.
    pub needed_by: &'a str,
    pub delivery: Delivery,
    pub payment: Payment,
    pub customer_name: &'a str,
    pub customer_email: &'a str,
    pub customer_phone: &'a str,
    /// Empty for pick-up.
    pub customer_address: &'a str,
    pub items: &'a [InvoiceItem],
    /// RFC 3339.
    pub invoice_date: &'a str,
    pub photo_permission: Option<bool>,
    pub signature: Option<&'a SignatureRecord>,
}

const PAGE_W: f32 = 595.28;
const PAGE_H: f32 = 841.89;
const MARGIN: f32 = 56.0;
const BOTTOM: f32 = 64.0;
const TEXT_W: f32 = PAGE_W - 2.0 * MARGIN;
/// The logo sits centred at the top of every page, as on the paper contract.
const LOGO_W: f32 = 120.0;
const LOGO_TOP: f32 = PAGE_H - 34.0;
const LOGO_NAME: Name<'static> = Name(b"Logo");

#[derive(Clone, Copy, PartialEq, Eq)]
enum F {
    Regular,
    Bold,
    Script,
}

impl F {
    fn name(self) -> Name<'static> {
        match self {
            F::Regular => Name(b"F1"),
            F::Bold => Name(b"F2"),
            F::Script => Name(b"F3"),
        }
    }
}

/// One char to its WinAnsi byte, or `?`.
fn winansi_byte(c: char) -> u8 {
    match c {
        ' '..='~' => c as u8,
        '\u{A0}'..='\u{FF}' => c as u32 as u8,
        '€' => 0x80,
        '‚' => 0x82,
        '„' => 0x84,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        'Š' => 0x8A,
        'š' => 0x9A,
        'Œ' => 0x8C,
        'œ' => 0x9C,
        'Ž' => 0x8E,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        '\t' | '\n' | '\r' => b' ',
        _ => b'?',
    }
}

/// The char a WinAnsi byte stands for (for widths).
fn winansi_char(b: u8) -> Option<char> {
    Some(match b {
        0x20..=0x7E | 0xA0..=0xFF => b as char,
        0x80 => '€',
        0x82 => '‚',
        0x84 => '„',
        0x85 => '…',
        0x91 => '‘',
        0x92 => '’',
        0x93 => '“',
        0x94 => '”',
        0x95 => '•',
        0x96 => '–',
        0x97 => '—',
        0x8A => 'Š',
        0x9A => 'š',
        0x8C => 'Œ',
        0x9C => 'œ',
        0x8E => 'Ž',
        0x9E => 'ž',
        0x9F => 'Ÿ',
        _ => return None,
    })
}

fn encode(s: &str) -> Vec<u8> {
    s.chars().map(winansi_byte).collect()
}

// Helvetica and Helvetica-Bold advance widths (1/1000 em) for 0x20..=0x7E, from the AFM files.
#[rustfmt::skip]
const HELV: [u16; 95] = [
    278,278,355,556,556,889,667,191,333,333,389,584,278,333,278,278,556,556,556,556,556,556,556,556,
    556,556,278,278,584,584,584,556,1015,667,667,722,722,667,611,778,722,278,500,667,556,833,722,778,
    667,778,722,667,611,722,667,944,667,667,611,278,278,278,469,556,333,556,556,500,556,556,278,556,
    556,222,222,500,222,833,556,556,556,556,333,500,278,556,500,722,500,500,500,334,260,334,584,
];
#[rustfmt::skip]
const HELV_BOLD: [u16; 95] = [
    278,333,474,556,556,889,722,238,333,333,389,584,278,333,278,278,556,556,556,556,556,556,556,556,
    556,556,333,333,584,584,584,611,975,722,722,722,722,667,611,778,722,278,556,722,611,833,722,778,
    667,778,722,667,611,722,667,944,667,667,611,333,278,333,584,556,333,556,611,556,611,556,333,611,
    611,278,278,556,278,889,611,611,611,611,389,556,333,611,556,778,556,556,500,389,280,389,584,
];

/// Accented letters take the width of their base letter; other non-ASCII a typical width.
fn base_letter(c: char) -> char {
    match c {
        'À'..='Å' => 'A',
        'à'..='å' => 'a',
        'È'..='Ë' => 'E',
        'è'..='ë' => 'e',
        'Ì'..='Ï' => 'I',
        'ì'..='ï' => 'i',
        'Ò'..='Ö' | 'Ø' => 'O',
        'ò'..='ö' | 'ø' => 'o',
        'Ù'..='Ü' => 'U',
        'ù'..='ü' => 'u',
        'Ç' => 'C',
        'ç' => 'c',
        'Ñ' => 'N',
        'ñ' => 'n',
        'Ý' => 'Y',
        'ý' | 'ÿ' => 'y',
        _ => c,
    }
}

struct Fonts {
    /// Script font advance widths for WinAnsi codes 32..=255, in 1/1000 em.
    script: Vec<f32>,
    ascent: f32,
    descent: f32,
    bbox: Rect,
}

impl Fonts {
    fn load() -> Fonts {
        let mut script = vec![500.0; 224];
        let (mut ascent, mut descent, mut bbox) =
            (900.0, -250.0, Rect::new(-200.0, -300.0, 1200.0, 1000.0));
        if let Ok(face) = ttf_parser::Face::parse(SIGNATURE_FONT, 0) {
            let upem = face.units_per_em() as f32;
            let k = 1000.0 / upem;
            for (i, w) in script.iter_mut().enumerate() {
                let code = 32 + i as u8;
                if let Some(c) = winansi_char(code)
                    && let Some(g) = face.glyph_index(c)
                    && let Some(adv) = face.glyph_hor_advance(g)
                {
                    *w = adv as f32 * k;
                }
            }
            ascent = face.ascender() as f32 * k;
            descent = face.descender() as f32 * k;
            let b = face.global_bounding_box();
            bbox = Rect::new(
                b.x_min as f32 * k,
                b.y_min as f32 * k,
                b.x_max as f32 * k,
                b.y_max as f32 * k,
            );
        }
        Fonts {
            script,
            ascent,
            descent,
            bbox,
        }
    }

    fn width(&self, f: F, size: f32, s: &str) -> f32 {
        let units: f32 = s
            .chars()
            .map(|c| match f {
                F::Script => {
                    let b = winansi_byte(c);
                    self.script
                        .get(b.saturating_sub(32) as usize)
                        .copied()
                        .unwrap_or(500.0)
                }
                F::Regular | F::Bold => {
                    let table = if f == F::Bold { &HELV_BOLD } else { &HELV };
                    let c = base_letter(c);
                    if (' '..='~').contains(&c) {
                        table[c as usize - 32] as f32
                    } else {
                        556.0
                    }
                }
            })
            .sum();
        units * size / 1000.0
    }

    /// Greedy word wrap to `max` points.
    fn wrap(&self, f: F, size: f32, s: &str, max: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in s.split('\n') {
            let mut line = String::new();
            for word in para.split_whitespace() {
                let candidate = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if self.width(f, size, &candidate) <= max || line.is_empty() {
                    line = candidate;
                } else {
                    lines.push(std::mem::take(&mut line));
                    line = word.to_string();
                }
            }
            lines.push(line);
        }
        lines
    }
}

struct Doc {
    fonts: Fonts,
    logo: Option<Logo>,
    pages: Vec<Content>,
    y: f32,
}

impl Doc {
    fn new() -> Doc {
        let mut d = Doc {
            fonts: Fonts::load(),
            logo: Logo::hoksi(),
            pages: Vec::new(),
            y: 0.0,
        };
        d.new_page();
        d
    }

    fn c(&mut self) -> &mut Content {
        self.pages.last_mut().expect("a page")
    }

    fn new_page(&mut self) {
        let mut c = Content::new();
        self.y = PAGE_H - MARGIN;
        if let Some(logo) = &self.logo {
            let k = LOGO_W / logo.w;
            let h = logo.h * k;
            c.save_state();
            c.transform([k, 0.0, 0.0, k, (PAGE_W - LOGO_W) / 2.0, LOGO_TOP - h]);
            c.x_object(LOGO_NAME);
            c.restore_state();
            self.y = LOGO_TOP - h - 26.0;
        }
        self.pages.push(c);
    }

    /// Starts a new page unless `h` points still fit above the bottom margin.
    fn ensure(&mut self, h: f32) {
        if self.y - h < BOTTOM {
            self.new_page();
        }
    }

    fn text_at(&mut self, x: f32, y: f32, f: F, size: f32, s: &str) {
        let bytes = encode(s);
        let c = self.c();
        c.begin_text();
        c.set_font(f.name(), size);
        c.next_line(x, y);
        c.show(Str(&bytes));
        c.end_text();
    }

    fn text_right(&mut self, right: f32, y: f32, f: F, size: f32, s: &str) {
        let w = self.fonts.width(f, size, s);
        self.text_at(right - w, y, f, size, s);
    }

    /// One line at the cursor, then moves down.
    fn line(&mut self, x: f32, f: F, size: f32, s: &str) {
        let lead = size * 1.4;
        self.ensure(lead);
        self.y -= size;
        let y = self.y;
        self.text_at(x, y, f, size, s);
        self.y -= lead - size;
    }

    /// A wrapped paragraph at the cursor.
    fn para(&mut self, x: f32, f: F, size: f32, s: &str, width: f32) {
        for l in self.fonts.wrap(f, size, s, width) {
            self.line(x, f, size, &l);
        }
    }

    fn gap(&mut self, h: f32) {
        self.y -= h;
    }

    fn heading(&mut self, s: &str) {
        // Keeps a heading with at least two lines of what follows.
        self.ensure(62.0);
        self.gap(8.0);
        self.line(MARGIN, F::Bold, 11.5, s);
        self.gap(2.0);
    }

    fn hline(&mut self, x1: f32, x2: f32, y: f32, width: f32, gray: f32) {
        let c = self.c();
        c.save_state();
        c.set_line_width(width);
        c.set_stroke_gray(gray);
        c.move_to(x1, y);
        c.line_to(x2, y);
        c.stroke();
        c.restore_state();
    }

    /// A checkbox and its label, wrapped.
    fn checkbox(&mut self, checked: bool, label: &str) {
        let size = 10.0;
        let lines = self.fonts.wrap(F::Regular, size, label, TEXT_W - 22.0);
        self.ensure(size * 1.4 * lines.len() as f32);
        let top = self.y;
        let (bx, by, s) = (MARGIN + 4.0, top - size + 0.5, 8.0);
        {
            let c = self.c();
            c.save_state();
            c.set_line_width(0.7);
            c.rect(bx, by - 1.0, s, s);
            c.stroke();
            if checked {
                c.set_line_width(1.2);
                c.move_to(bx + 1.5, by + 0.5);
                c.line_to(bx + s - 1.5, by + s - 2.5);
                c.move_to(bx + 1.5, by + s - 2.5);
                c.line_to(bx + s - 1.5, by + 0.5);
                c.stroke();
            }
            c.restore_state();
        }
        for l in lines {
            self.line(MARGIN + 18.0, F::Regular, size, &l);
        }
    }

    fn bullet(&mut self, s: &str) {
        let size = 10.0;
        let lines = self.fonts.wrap(F::Regular, size, s, TEXT_W - 22.0);
        self.ensure(size * 1.4);
        let y = self.y - size;
        self.text_at(MARGIN + 8.0, y, F::Regular, size, "•");
        for l in lines {
            self.line(MARGIN + 18.0, F::Regular, size, &l);
        }
    }

    /// The signature, fitted into a box whose top left is (x, top).
    fn signature(&mut self, sig: &SignatureRecord, x: f32, top: f32, w: f32, h: f32) {
        match sig.mode {
            SignatureMode::Typed => {
                let mut size = 22.0;
                while size > 8.0 && self.fonts.width(F::Script, size, &sig.name) > w {
                    size -= 1.0;
                }
                let baseline = top - h + 12.0;
                self.text_at(x, baseline, F::Script, size, &sig.name);
            }
            SignatureMode::Drawn => {
                let (sw, sh) = (
                    orders::api::SIGNATURE_WIDTH as f32,
                    orders::api::SIGNATURE_HEIGHT as f32,
                );
                let k = (w / sw).min(h / sh);
                let c = self.c();
                c.save_state();
                c.set_line_width(1.1);
                c.set_line_cap(LineCapStyle::RoundCap);
                c.set_line_join(LineJoinStyle::RoundJoin);
                for stroke in &sig.strokes {
                    let mut pts = stroke.iter();
                    let Some(first) = pts.next() else { continue };
                    let p = |q: &[u16; 2]| (x + q[0] as f32 * k, top - q[1] as f32 * k);
                    let (x0, y0) = p(first);
                    c.move_to(x0, y0);
                    if stroke.len() == 1 {
                        c.line_to(x0 + 0.1, y0);
                    }
                    for q in pts {
                        let (xq, yq) = p(q);
                        c.line_to(xq, yq);
                    }
                    c.stroke();
                }
                c.restore_state();
            }
        }
    }
}

/// "2026-12-02T21:05:00Z" → "21:05 UTC".
fn utc_time(rfc: &str) -> String {
    rfc.get(11..16)
        .map(|t| format!("{t} UTC"))
        .unwrap_or_default()
}

fn address_lines(s: &str) -> Vec<String> {
    s.split([',', '\n', ';'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

pub fn total_cents(items: &[InvoiceItem]) -> i64 {
    items.iter().map(InvoiceItem::total_cents).sum()
}

/// The finished PDF.
pub fn render(inp: &InvoiceInput) -> Vec<u8> {
    let mut d = Doc::new();
    invoice_page(&mut d, inp);
    d.new_page();
    agreement_pages(&mut d, inp);
    finish(d, inp)
}

fn invoice_page(d: &mut Doc, inp: &InvoiceInput) {
    let s = inp.seller;
    let right = PAGE_W - MARGIN;
    let top = d.y;
    // Seller, top left, as on the paper invoice.
    d.line(MARGIN, F::Regular, 11.0, s.name.trim());
    for l in address_lines(&s.address) {
        d.line(MARGIN, F::Regular, 11.0, &l);
    }
    for l in [&s.phone, &s.email] {
        if !l.trim().is_empty() {
            d.line(MARGIN, F::Regular, 11.0, l.trim());
        }
    }
    let after_seller = d.y;
    // Invoice number and dates, top right.
    let meta = [
        (F::Bold, format!("Invoice {}", inp.order_number)),
        (
            F::Regular,
            format!("Date: {}", ag::long_date(inp.invoice_date)),
        ),
        (
            F::Regular,
            format!("Order date: {}", ag::long_date(inp.created_at)),
        ),
    ];
    for (i, (f, m)) in meta.iter().enumerate() {
        d.text_right(right, top - 11.0 - 15.4 * i as f32, *f, 10.0, m);
    }
    d.y = after_seller.min(top - 15.4 * 3.0) - 14.0;

    // Customer: label in the body size, the details a little smaller.
    let mut cust = vec![("Customer Name:", inp.customer_name.trim().to_string())];
    let addr = address_lines(inp.customer_address).join(", ");
    for (label, v) in [
        ("Email:", inp.customer_email),
        ("Phone:", inp.customer_phone),
        ("Address:", addr.as_str()),
    ] {
        if !v.trim().is_empty() {
            cust.push((label, v.trim().to_string()));
        }
    }
    for (label, v) in cust {
        d.ensure(16.0);
        let base = d.y - 11.0;
        d.text_at(MARGIN, base, F::Regular, 11.0, label);
        let x = MARGIN + d.fonts.width(F::Regular, 11.0, label) + 4.0;
        let lines = d.fonts.wrap(F::Regular, 9.0, &v, right - x);
        for (i, l) in lines.iter().enumerate() {
            d.text_at(x, base - 12.0 * i as f32, F::Regular, 9.0, l);
        }
        d.y -= 15.4 + 12.0 * (lines.len().max(1) - 1) as f32;
    }
    d.gap(40.0);

    // Items: "Item" and "Price" over ruled lines, at least four rows like the paper form.
    let price_w = 70.0;
    let desc_w = right - price_w - 10.0 - MARGIN;
    let base = d.y - 10.0;
    d.text_at(MARGIN + 2.0, base, F::Regular, 9.5, "Item");
    d.text_right(right - 18.0, base, F::Regular, 9.5, "Price");
    d.hline(MARGIN, right, base - 3.0, 0.8, 0.0);
    d.y = base - 3.0;
    let row_h = 18.5;
    let rows = inp.items.len().max(4);
    for i in 0..rows {
        let it = inp.items.get(i);
        let lines = it
            .map(|it| {
                let text = format!("{} x {}", it.quantity, it.description.trim());
                d.fonts.wrap(F::Regular, 9.0, &text, desc_w)
            })
            .unwrap_or_default();
        let h = row_h + 11.0 * lines.len().saturating_sub(1) as f32;
        d.ensure(h + 4.0);
        let top = d.y;
        if let Some(it) = it {
            let first = top - row_h + 5.0 - 11.0 * (lines.len().max(1) - 1) as f32;
            for (j, l) in lines.iter().enumerate() {
                d.text_at(
                    MARGIN + 2.0,
                    first + 11.0 * (lines.len() - 1 - j) as f32,
                    F::Regular,
                    9.0,
                    l,
                );
            }
            d.text_right(
                right - 18.0,
                top - row_h + 5.0,
                F::Regular,
                9.0,
                &fmt_euro(it.total_cents()),
            );
        }
        d.hline(MARGIN, right, top - h, 0.6, 0.0);
        d.y = top - h;
    }

    // Total in a box, right.
    d.ensure(60.0);
    d.gap(32.0);
    let (box_w, box_h) = (90.0, 16.0);
    let box_x = right - box_w;
    let box_y = d.y - box_h;
    {
        let c = d.c();
        c.save_state();
        c.set_line_width(0.8);
        c.rect(box_x, box_y, box_w, box_h);
        c.stroke();
        c.restore_state();
    }
    let total = fmt_euro(total_cents(inp.items));
    let tw = d.fonts.width(F::Bold, 9.5, &total);
    d.text_at(
        box_x + (box_w - tw) / 2.0,
        box_y + 4.8,
        F::Bold,
        9.5,
        &total,
    );
    d.text_right(box_x - 26.0, box_y + 4.8, F::Regular, 10.0, "Total");
    d.y = box_y - 6.0;
    if !s.tax_note.trim().is_empty() {
        d.gap(6.0);
        d.para(MARGIN, F::Regular, 9.0, s.tax_note.trim(), TEXT_W);
    }
    d.gap(26.0);

    // Payment, in a quiet small print.
    d.para(
        MARGIN,
        F::Regular,
        9.0,
        &format!("Payment method chosen: {}.", inp.payment.label()),
        TEXT_W,
    );
    if inp.payment == Payment::IbanTransfer {
        d.para(
            MARGIN,
            F::Regular,
            9.0,
            &format!(
                "Please use {} as the payment reference. Bank details are below.",
                inp.order_number
            ),
            TEXT_W,
        );
    }

    // Bank line at the foot of the invoice page.
    let mut bank = vec![s.name.trim().to_string()];
    if !s.iban.trim().is_empty() {
        bank.push(format!("IBAN: {}", s.iban.trim()));
    }
    if !s.bic.trim().is_empty() {
        bank.push(format!("BIC: {}", s.bic.trim()));
    }
    let bank = bank.join(" | ");
    let w = d.fonts.width(F::Regular, 9.5, &bank);
    d.text_at((PAGE_W - w) / 2.0, BOTTOM - 4.0, F::Regular, 9.5, &bank);
}

fn agreement_pages(d: &mut Doc, inp: &InvoiceInput) {
    let sig = inp.signature;
    d.line(MARGIN, F::Bold, 18.0, ag::TITLE);
    d.gap(2.0);
    d.line(
        MARGIN,
        F::Regular,
        10.0,
        &format!(
            "Order {}: {}, between {} and {}",
            inp.order_number,
            inp.kind.label(),
            inp.seller.name.trim(),
            inp.customer_name.trim()
        ),
    );
    d.gap(4.0);

    d.heading(ag::PAYMENT_TITLE);
    d.para(MARGIN, F::Regular, 10.0, ag::PAYMENT, TEXT_W);

    d.heading(ag::DELIVERY_TITLE);
    d.para(MARGIN, F::Regular, 10.0, ag::DELIVERY_LEAD, TEXT_W);
    d.checkbox(inp.delivery == Delivery::PickUp, ag::PICKED_UP);
    d.checkbox(inp.delivery == Delivery::Delivery, ag::DELIVERED);
    d.gap(2.0);
    d.para(
        MARGIN,
        F::Regular,
        10.0,
        &format!("{} {}", ag::DATE_LEAD, ag::long_date(inp.needed_by)),
        TEXT_W,
    );

    d.heading(ag::PROOF_TITLE);
    d.para(MARGIN, F::Regular, 10.0, ag::PROOF_INTRO, TEXT_W);
    d.gap(3.0);
    d.para(MARGIN, F::Regular, 10.0, ag::PROOF_CHECK_LEAD, TEXT_W);
    for b in ag::PROOF_CHECKLIST {
        d.bullet(b);
    }
    d.gap(3.0);
    d.para(MARGIN, F::Regular, 10.0, ag::PROOF_CORRECTIONS, TEXT_W);
    d.gap(3.0);
    d.para(MARGIN, F::Regular, 10.0, "Proof status:", TEXT_W);
    d.checkbox(sig.is_some(), ag::PROOF_APPROVED);
    d.gap(3.0);
    d.para(MARGIN, F::Regular, 10.0, ag::PROOF_PRODUCTION, TEXT_W);
    d.gap(3.0);
    let approved = sig
        .map(|s| ag::long_date(&s.signed_at))
        .unwrap_or_else(|| "not approved online".into());
    d.para(
        MARGIN,
        F::Regular,
        10.0,
        &format!("Proof approval date: {approved}"),
        TEXT_W,
    );

    d.heading(ag::RETURNS_TITLE);
    d.para(MARGIN, F::Regular, 10.0, ag::RETURNS, TEXT_W);

    if ag::can_cancel(inp.kind, inp.buy_ball) {
        d.heading(ag::CANCELLATION_TITLE);
        d.para(MARGIN, F::Regular, 10.0, ag::CANCELLATION, TEXT_W);
    } else {
        d.heading(ag::NO_WITHDRAWAL_TITLE);
        d.para(MARGIN, F::Regular, 10.0, ag::NO_WITHDRAWAL, TEXT_W);
    }

    d.heading(ag::PHOTO_TITLE);
    d.checkbox(inp.photo_permission == Some(true), ag::PHOTO_YES);
    d.checkbox(inp.photo_permission == Some(false), ag::PHOTO_NO);
    if inp.photo_permission.is_none() {
        d.para(
            MARGIN,
            F::Regular,
            9.0,
            "(Not asked when this order was placed.)",
            TEXT_W,
        );
    }

    d.heading(ag::AGREEMENT_TITLE);
    d.para(MARGIN, F::Regular, 10.0, ag::AGREEMENT, TEXT_W);
    d.gap(10.0);

    // Signature table: Date | Name (printed) | Signature, for the customer then the seller.
    let cols = [MARGIN, MARGIN + 110.0, MARGIN + 270.0];
    let sig_w = PAGE_W - MARGIN - cols[2];
    let row_h = 64.0;
    let signed_on = sig.map(|s| s.signed_at.clone());
    let rows: [(&str, &str, &str, &str); 2] = [
        (
            "Date",
            "Customer's name (printed)",
            "Customer's signature",
            "customer",
        ),
        (
            "Date",
            "Seller's name (printed)",
            "Seller's signature",
            "seller",
        ),
    ];
    for (date_l, name_l, sig_l, who) in rows {
        d.ensure(row_h + 20.0);
        let top = d.y;
        let line_y = top - row_h + 16.0;
        let (date, name) = match who {
            "customer" => (
                signed_on.as_deref().map(ag::long_date).unwrap_or_default(),
                sig.map(|s| s.name.clone())
                    .unwrap_or_else(|| inp.customer_name.trim().to_string()),
            ),
            _ => (
                ag::long_date(signed_on.as_deref().unwrap_or(inp.invoice_date)),
                inp.seller.name.trim().to_string(),
            ),
        };
        d.text_at(cols[0], line_y + 5.0, F::Regular, 10.0, &date);
        d.text_at(cols[1], line_y + 5.0, F::Regular, 10.0, &name);
        match (who, sig) {
            ("customer", Some(s)) => d.signature(s, cols[2], top, sig_w, row_h - 18.0),
            ("customer", None) => {
                d.text_at(cols[2], line_y + 5.0, F::Regular, 9.0, "Not signed online")
            }
            _ => {
                let seller_sig = SignatureRecord {
                    mode: SignatureMode::Typed,
                    name: inp.seller.name.trim().to_string(),
                    ..Default::default()
                };
                d.signature(&seller_sig, cols[2], top, sig_w, row_h - 18.0);
            }
        }
        for (i, label) in [date_l, name_l, sig_l].into_iter().enumerate() {
            let x2 = if i < 2 {
                cols[i + 1] - 14.0
            } else {
                PAGE_W - MARGIN
            };
            d.hline(cols[i], x2, line_y, 0.6, 0.0);
            d.text_at(cols[i], line_y - 10.0, F::Regular, 8.0, label);
        }
        d.y = top - row_h - 6.0;
    }
    if let Some(s) = sig {
        let how = match s.mode {
            SignatureMode::Drawn => "drawn",
            SignatureMode::Typed => "typed",
        };
        let proof = s
            .proof_id
            .map(|p| format!(" when approving proof no. {p}"))
            .unwrap_or_default();
        d.gap(4.0);
        d.para(
            MARGIN,
            F::Regular,
            8.5,
            &format!(
                "The customer signed electronically ({how}) on the Hoksi Haus order page on {} at {}{proof}.",
                ag::long_date(&s.signed_at),
                utc_time(&s.signed_at),
            ),
            TEXT_W,
        );
    }
}

fn finish(d: Doc, inp: &InvoiceInput) -> Vec<u8> {
    let n = d.pages.len();
    let mut pdf = Pdf::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let info = Ref::new(3);
    let (f1, f2, f3, f3_desc, f3_file) = (
        Ref::new(4),
        Ref::new(5),
        Ref::new(6),
        Ref::new(7),
        Ref::new(8),
    );
    let first_page = 20;
    let page_ids: Vec<Ref> = (0..n)
        .map(|i| Ref::new(first_page + 2 * i as i32))
        .collect();

    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(page_ids.iter().copied())
        .count(n as i32);
    pdf.document_info(info)
        .title(TextStr(&format!("Invoice {}", inp.order_number)))
        .producer(TextStr("Hoksi Haus"));

    pdf.type1_font(f1)
        .base_font(Name(b"Helvetica"))
        .encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f2)
        .base_font(Name(b"Helvetica-Bold"))
        .encoding_predefined(Name(b"WinAnsiEncoding"));
    {
        let mut font = pdf.indirect(f3).dict();
        font.pair(Name(b"Type"), Name(b"Font"));
        font.pair(Name(b"Subtype"), Name(b"TrueType"));
        font.pair(Name(b"BaseFont"), Name(b"PlaywriteTZ-Regular"));
        font.pair(Name(b"FirstChar"), 32i32);
        font.pair(Name(b"LastChar"), 255i32);
        font.insert(Name(b"Widths"))
            .array()
            .items(d.fonts.script.iter().copied());
        font.pair(Name(b"FontDescriptor"), f3_desc);
        font.pair(Name(b"Encoding"), Name(b"WinAnsiEncoding"));
    }
    pdf.font_descriptor(f3_desc)
        .name(Name(b"PlaywriteTZ-Regular"))
        .flags(pdf_writer::types::FontFlags::NON_SYMBOLIC | pdf_writer::types::FontFlags::SCRIPT)
        .bbox(d.fonts.bbox)
        .italic_angle(0.0)
        .ascent(d.fonts.ascent)
        .descent(d.fonts.descent)
        .cap_height(d.fonts.ascent * 0.7)
        .stem_v(80.0)
        .font_file2(f3_file);
    pdf.stream(f3_file, SIGNATURE_FONT)
        .pair(Name(b"Length1"), SIGNATURE_FONT.len() as i32);
    let logo_id = Ref::new(9);
    if let Some(logo) = &d.logo {
        pdf.form_xobject(logo_id, &logo.content())
            .bbox(Rect::new(0.0, 0.0, logo.w, logo.h));
    }

    let has_logo = d.logo.is_some();
    for (i, mut content) in d.pages.into_iter().enumerate() {
        // Footer.
        let label = format!(
            "{}  |  Order {}  |  Page {} of {n}",
            ag::SELLER,
            inp.order_number,
            i + 1
        );
        let bytes = encode(&label);
        content.begin_text();
        content.set_fill_gray(0.45);
        content.set_font(F::Regular.name(), 8.0);
        content.next_line(MARGIN, 28.0);
        content.show(Str(&bytes));
        content.end_text();
        let page_id = page_ids[i];
        let content_id = Ref::new(page_id.get() + 1);
        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, PAGE_W, PAGE_H))
            .parent(tree)
            .contents(content_id);
        let mut res = page.resources();
        let mut fonts = res.fonts();
        fonts.pair(F::Regular.name(), f1);
        fonts.pair(F::Bold.name(), f2);
        fonts.pair(F::Script.name(), f3);
        fonts.finish();
        if has_logo {
            res.x_objects().pair(LOGO_NAME, logo_id);
        }
        res.finish();
        page.finish();
        pdf.stream(content_id, &content.finish());
    }
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winansi_maps_german_and_euro() {
        assert_eq!(
            encode("Schön € ß"),
            vec![b'S', b'c', b'h', 0xF6, b'n', b' ', 0x80, b' ', 0xDF]
        );
        assert_eq!(encode("日"), vec![b'?']);
    }

    #[test]
    fn wraps_to_width() {
        let f = Fonts::load();
        let lines = f.wrap(F::Regular, 10.0, "one two three four five six seven", 60.0);
        assert!(lines.len() > 1);
        for l in &lines {
            assert!(f.width(F::Regular, 10.0, l) <= 60.0 || !l.contains(' '));
        }
        assert!(f.width(F::Script, 20.0, "Sam") > 0.0);
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;

    /// Writes the sample to $INVOICE_SAMPLE when set, for a look by eye.
    #[test]
    fn renders_a_sample() {
        let seller = Seller {
            name: "Sample Seller".into(),
            address: "Musterstr. 1, 12345 Musterstadt".into(),
            phone: "0123 456789".into(),
            email: "studio@example.com".into(),
            iban: "DE00 0000 0000 0000 0000 00".into(),
            bic: "TESTDEFFXXX".into(),
            tax_note: "No VAT is charged (small business, § 19 UStG).".into(),
        };
        let strokes = vec![
            vec![
                [20, 150],
                [60, 40],
                [90, 150],
                [120, 60],
                [160, 140],
                [200, 90],
            ],
            vec![[230, 120], [300, 100], [380, 130], [460, 80], [560, 110]],
        ];
        for (mode, name, strokes) in [
            (SignatureMode::Drawn, "Jördis Müller", strokes),
            (SignatureMode::Typed, "Jördis Müller", vec![]),
        ] {
            let sig = SignatureRecord {
                mode,
                name: name.into(),
                strokes,
                signed_at: "2026-12-02T21:05:00Z".into(),
                proof_id: Some(7),
            };
            let items = vec![
                InvoiceItem {
                    description: "Medium banner, birthday, dinosaurs in green and orange with the name and age painted large".into(),
                    quantity: 1,
                    unit_price_cents: 3500,
                },
                InvoiceItem {
                    description: "Rush fee".into(),
                    quantity: 1,
                    unit_price_cents: 1500,
                },
            ];
            let pdf = render(&InvoiceInput {
                seller: &seller,
                order_number: "HH-ABCD2345",
                kind: OrderKind::PaintedBall,
                buy_ball: mode == SignatureMode::Typed,
                created_at: "2026-11-20T10:00:00Z",
                needed_by: "2026-12-13",
                delivery: Delivery::Delivery,
                payment: Payment::IbanTransfer,
                customer_name: "Jördis Müller",
                customer_email: "jm@example.com",
                customer_phone: "0170 000000",
                customer_address: "Beispielweg 2, 54321 Beispielstadt",
                items: &items,
                invoice_date: "2026-12-02T21:05:01Z",
                photo_permission: Some(true),
                signature: Some(&sig),
            });
            assert!(pdf.starts_with(b"%PDF-"));
            if let Ok(dir) = std::env::var("INVOICE_SAMPLE") {
                let f = format!("{dir}/invoice-{mode:?}.pdf");
                std::fs::write(f, &pdf).unwrap();
            }
        }
    }
}
