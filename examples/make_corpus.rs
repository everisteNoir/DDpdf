//! Generates the DDpdf PDF test corpus.
//!
//! ```text
//! cargo run --release --example make_corpus -- <output-dir>
//! ```
//!
//! Every file is written from scratch by this program, so the corpus has no
//! third-party content: it is covered by the repository's MIT licence, needs
//! no source attribution, and is never committed (it is reproducible and some
//! files are tens of megabytes). The output is deterministic.
//!
//! Groups (see `docs/pdf-corpus.md`): plain text, fonts and encodings, vector
//! art, shadings and patterns, image-heavy and scan-like pages, page geometry,
//! transparency and blend modes, annotations and forms, outline / named
//! destinations / attachments / metadata / signature field, encryption, a
//! 3000-page document, and a set of damaged or hostile files.

use std::fmt::Write as _;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Small deterministic random source
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    /// A value in `0.0..1.0`.
    fn unit(&mut self) -> f32 {
        self.next() as f32 / (1_u32 << 31) as f32
    }
}

// ---------------------------------------------------------------------------
// Minimal PDF writer
// ---------------------------------------------------------------------------

enum Obj {
    Raw(Vec<u8>),
    Stream { dict: String, data: Vec<u8> },
}

/// A document under construction. Object 1 is the catalog and object 2 the
/// page tree; everything else is allocated by `add*`.
struct Doc {
    objects: Vec<Obj>,
    kids: Vec<usize>,
}

impl Doc {
    fn new() -> Self {
        Self {
            objects: vec![Obj::Raw(Vec::new()), Obj::Raw(Vec::new())],
            kids: Vec::new(),
        }
    }

    fn reserve(&mut self) -> usize {
        self.objects.push(Obj::Raw(Vec::new()));
        self.objects.len()
    }

    fn set(&mut self, id: usize, body: impl Into<Vec<u8>>) {
        self.objects[id - 1] = Obj::Raw(body.into());
    }

    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        let id = self.reserve();
        self.set(id, body);
        id
    }

    /// `dict` holds the stream dictionary entries without `/Length`.
    fn add_stream(&mut self, dict: &str, data: impl Into<Vec<u8>>) -> usize {
        self.objects.push(Obj::Stream {
            dict: dict.to_owned(),
            data: data.into(),
        });
        self.objects.len()
    }

    /// A standard-14 Type 1 font.
    fn font(&mut self, base_font: &str) -> usize {
        self.add(format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{base_font} /Encoding /WinAnsiEncoding >>"
        ))
    }

    /// Adds a page whose content is `content`. `extra` carries the page's
    /// remaining entries (MediaBox, Resources, Annots, ...).
    fn page(&mut self, extra: &str, content: impl Into<Vec<u8>>) -> usize {
        let content = self.add_stream("", content);
        let page = self.add(format!(
            "<< /Type /Page /Parent 2 0 R /Contents {content} 0 R {extra} >>"
        ));
        self.kids.push(page);
        page
    }

    fn finish(self, catalog_extra: &str, info: Option<usize>) -> Vec<u8> {
        self.write(catalog_extra, info, None)
    }

    fn write(
        mut self,
        catalog_extra: &str,
        info: Option<usize>,
        enc: Option<&Encryption>,
    ) -> Vec<u8> {
        let kids: String = self.kids.iter().fold(String::new(), |mut text, kid| {
            let _ = write!(text, "{kid} 0 R ");
            text
        });
        self.set(
            1,
            format!("<< /Type /Catalog /Pages 2 0 R {catalog_extra} >>"),
        );
        self.set(
            2,
            format!(
                "<< /Type /Pages /Kids [{kids}] /Count {} >>",
                self.kids.len()
            ),
        );

        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in self.objects.iter().enumerate() {
            let id = index + 1;
            offsets.push(out.len());
            out.extend(format!("{id} 0 obj\n").as_bytes());
            match object {
                Obj::Raw(body) => out.extend(body),
                Obj::Stream { dict, data } => {
                    let data = match enc {
                        Some(enc) => enc.encrypt(id as u32, data),
                        None => data.clone(),
                    };
                    out.extend(format!("<< {dict} /Length {} >>\nstream\n", data.len()).as_bytes());
                    out.extend(&data);
                    out.extend(b"\nendstream");
                }
            }
            out.extend(b"\nendobj\n");
        }
        let mut size = self.objects.len() + 1;
        let mut trailer = format!("/Root 1 0 R /ID [<{ID_HEX}> <{ID_HEX}>]");
        if let Some(info) = info {
            let _ = write!(trailer, " /Info {info} 0 R");
        }
        if let Some(enc) = enc {
            let id = size;
            offsets.push(out.len());
            out.extend(format!("{id} 0 obj\n{}\nendobj\n", enc.dictionary).as_bytes());
            let _ = write!(trailer, " /Encrypt {id} 0 R");
            size += 1;
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
        for offset in offsets {
            out.extend(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend(
            format!("trailer\n<< /Size {size} {trailer} >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        out
    }
}

const ID_HEX: &str = "00112233445566778899AABBCCDDEEFF";
const ID_BYTES: [u8; 16] = [
    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF,
];

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// A PDF text string in UTF-16BE with byte-order mark.
fn utf16_hex(text: &str) -> String {
    let mut out = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

/// Lines of text starting at `(x, y)`, one `leading` apart.
fn text_block(font: &str, size: f32, x: f32, y: f32, leading: f32, lines: &[String]) -> Vec<u8> {
    let mut out = format!("BT /{font} {size} Tf {x} {y} Td {leading} TL\n");
    for line in lines {
        let _ = writeln!(out, "({}) Tj T*", escape(line));
    }
    out.push_str("ET\n");
    out.into_bytes()
}

const LETTER: &str = "/MediaBox [0 0 612 792]";

// ---------------------------------------------------------------------------
// MD5 and RC4, for the encrypted samples (std only)
// ---------------------------------------------------------------------------

fn md5(data: &[u8]) -> [u8; 16] {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let constants: Vec<u32> = (0..64)
        .map(|i| ((f64::from(i + 1)).sin().abs() * 4_294_967_296.0) as u32)
        .collect();
    let (mut a0, mut b0, mut c0, mut d0) = (
        0x6745_2301_u32,
        0xefcd_ab89_u32,
        0x98ba_dcfe_u32,
        0x1032_5476_u32,
    );
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend(((data.len() as u64) * 8).to_le_bytes());
    for chunk in message.as_chunks::<64>().0 {
        let words: Vec<u32> = chunk
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a
                .wrapping_add(f)
                .wrapping_add(constants[i])
                .wrapping_add(words[g])
                .rotate_left(SHIFTS[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotated);
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut digest = [0_u8; 16];
    for (slot, word) in digest
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([a0, b0, c0, d0])
    {
        *slot = word.to_le_bytes();
    }
    digest
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut state: Vec<u8> = (0..=255).collect();
    let mut j = 0_usize;
    for i in 0..256 {
        j = (j + usize::from(state[i]) + usize::from(key[i % key.len()])) % 256;
        state.swap(i, j);
    }
    let (mut i, mut j) = (0_usize, 0_usize);
    data.iter()
        .map(|byte| {
            i = (i + 1) % 256;
            j = (j + usize::from(state[i])) % 256;
            state.swap(i, j);
            byte ^ state[(usize::from(state[i]) + usize::from(state[j])) % 256]
        })
        .collect()
}

const PASSWORD_PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

fn padded(password: &[u8]) -> Vec<u8> {
    let mut out = password.iter().copied().take(32).collect::<Vec<u8>>();
    out.extend(&PASSWORD_PAD[..32 - out.len()]);
    out
}

/// The standard security handler, revision 3 (RC4, 128-bit key).
struct Encryption {
    key: Vec<u8>,
    dictionary: String,
}

impl Encryption {
    fn new(user_password: &[u8], owner_password: &[u8]) -> Self {
        // O entry.
        let mut hash = md5(&padded(owner_password));
        for _ in 0..50 {
            hash = md5(&hash);
        }
        let owner_key = hash[..16].to_vec();
        let mut owner_entry = rc4(&owner_key, &padded(user_password));
        for round in 1..=19_u8 {
            let round_key: Vec<u8> = owner_key.iter().map(|byte| byte ^ round).collect();
            owner_entry = rc4(&round_key, &owner_entry);
        }
        // File encryption key.
        let permissions: i32 = -4;
        let mut input = padded(user_password);
        input.extend(&owner_entry);
        input.extend(permissions.to_le_bytes());
        input.extend(ID_BYTES);
        let mut hash = md5(&input);
        for _ in 0..50 {
            hash = md5(&hash[..16]);
        }
        let key = hash[..16].to_vec();
        // U entry.
        let mut input = PASSWORD_PAD.to_vec();
        input.extend(ID_BYTES);
        let mut user_entry = rc4(&key, &md5(&input));
        for round in 1..=19_u8 {
            let round_key: Vec<u8> = key.iter().map(|byte| byte ^ round).collect();
            user_entry = rc4(&round_key, &user_entry);
        }
        user_entry.extend([0_u8; 16]);
        let hex = |bytes: &[u8]| {
            bytes.iter().fold(String::new(), |mut text, byte| {
                let _ = write!(text, "{byte:02X}");
                text
            })
        };
        let dictionary = format!(
            "<< /Filter /Standard /V 2 /R 3 /Length 128 /P {permissions} /O <{}> /U <{}> >>",
            hex(&owner_entry),
            hex(&user_entry)
        );
        Self { key, dictionary }
    }

    fn encrypt(&self, object: u32, data: &[u8]) -> Vec<u8> {
        let mut input = self.key.clone();
        input.extend(&object.to_le_bytes()[..3]);
        input.extend([0, 0]);
        let object_key = md5(&input);
        rc4(&object_key[..(self.key.len() + 5).min(16)], data)
    }
}

// ---------------------------------------------------------------------------
// The samples
// ---------------------------------------------------------------------------

fn sentence(index: usize) -> String {
    const WORDS: [&str; 12] = [
        "dragon", "reader", "render", "vector", "margin", "glyph", "kernel", "pixel", "scroll",
        "zoom", "theorem", "lattice",
    ];
    let mut rng = Rng(index as u64 + 1);
    (0..11)
        .map(|_| WORDS[rng.next() as usize % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

fn simple_text() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    for page in 0..3 {
        let lines: Vec<String> = (0..52).map(|line| sentence(page * 100 + line)).collect();
        doc.page(
            &format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>"),
            text_block("F1", 11.0, 54.0, 740.0, 13.5, &lines),
        );
    }
    doc.finish("", None)
}

/// Pages like those of a mathematics text, for Smart Margin: wide margins with
/// a running header and page number, two columns, coloured graph lines, and
/// tiny superscripts at the edge of the content.
fn math_pages() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Times-Roman");
    let resources = format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>");
    let body = |page: usize, x: f32, width_lines: usize, chars: usize| {
        let lines: Vec<String> = (0..width_lines)
            .map(|line| sentence(page * 100 + line).chars().take(chars).collect())
            .collect();
        text_block("F1", 11.0, x, 690.0, 14.0, &lines)
    };
    let running = |page: usize| {
        let mut out = text_block("F1", 9.0, 120.0, 740.0, 10.0, &["Chapter 2 Limits".into()]);
        out.extend(text_block(
            "F1",
            9.0,
            300.0,
            40.0,
            10.0,
            &[format!("{}", page + 1)],
        ));
        out
    };
    // One column, wide margins.
    let mut content = body(0, 120.0, 40, 70);
    content.extend(running(0));
    doc.page(&resources, content);
    // Two columns.
    let mut content = body(1, 90.0, 40, 38);
    content.extend(body(1, 320.0, 40, 38));
    content.extend(running(1));
    doc.page(&resources, content);
    // A graph: grid, axes and three coloured curves.
    let mut graph = String::from(
        "0.85 G 0.5 w
",
    );
    for step in 0..=20 {
        let at = 100 + step * 20;
        let _ = writeln!(
            graph,
            "{at} 300 m {at} 600 l S 100 {} m 500 {} l S",
            at + 200,
            at + 200
        );
    }
    graph.push_str(
        "0 G 1 w 100 450 m 500 450 l S 300 300 m 300 600 l S
",
    );
    for (rgb, bend) in [
        ("0.8 0.1 0.1", 120),
        ("0.1 0.5 0.1", -120),
        ("0.1 0.1 0.8", 60),
    ] {
        let _ = writeln!(
            graph,
            "{rgb} RG 2 w 100 450 m 200 {} 400 {} 500 450 c S",
            450 + bend,
            450 - bend
        );
    }
    let mut content = graph.into_bytes();
    content.extend(running(2));
    doc.page(&resources, content);
    // Text near the left edge with a tiny superscript beyond the text block.
    let mut content = body(3, 40.0, 30, 70);
    content.extend(text_block("F1", 4.0, 30.0, 705.0, 4.0, &["1".into()]));
    content.extend(running(3));
    doc.page(&resources, content);
    doc.finish("", None)
}

fn fonts_mixed() -> Vec<u8> {
    let names = [
        "Helvetica",
        "Helvetica-Bold",
        "Helvetica-Oblique",
        "Helvetica-BoldOblique",
        "Times-Roman",
        "Times-Bold",
        "Times-Italic",
        "Times-BoldItalic",
        "Courier",
        "Courier-Bold",
        "Courier-Oblique",
        "Courier-BoldOblique",
    ];
    let mut doc = Doc::new();
    let mut resources = String::new();
    let mut content = Vec::new();
    content.extend(b"BT 40 750 Td 20 TL\n");
    for (index, name) in names.iter().enumerate() {
        let font = doc.font(name);
        let _ = write!(resources, "/F{index} {font} 0 R ");
        // WinAnsi accents written as raw bytes: é à ü Ä Ö ß € •
        content.extend(
            format!("/F{index} 12 Tf ({name}: Sphinx of black quartz 0123456789 ").as_bytes(),
        );
        content.extend([0xE9, 0xE0, 0xFC, 0xC4, 0xD6, 0xDF, 0x80, 0x95]);
        content.extend(b") Tj T*\n");
    }
    // Symbol and ZapfDingbats use their built-in encodings.
    for (slot, name) in [(20, "Symbol"), (21, "ZapfDingbats")] {
        let font = doc.add(format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{name} >>"
        ));
        let _ = write!(resources, "/F{slot} {font} 0 R ");
        content.extend(format!("/F{slot} 12 Tf (abcdefghij ABCDEF 12345) Tj T*\n").as_bytes());
    }
    // A /Differences encoding that moves two glyphs.
    let custom = doc.add(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [65 /Euro /bullet] >> >>",
    );
    let _ = write!(resources, "/F30 {custom} 0 R ");
    content.extend(b"/F30 12 Tf (ABC differences: A and B are replaced) Tj T*\n");
    // A Type 3 font whose glyph 'a' is a filled square and 'b' a triangle.
    let glyph_a = doc.add_stream("", b"1000 0 0 0 750 750 d1 0 0 750 750 re f".to_vec());
    let glyph_b = doc.add_stream(
        "",
        b"1000 0 0 0 750 750 d1 0 0 m 750 0 l 375 750 l f".to_vec(),
    );
    let type3 = doc.add(format!(
        "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 750 750] /FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << /sq {glyph_a} 0 R /tri {glyph_b} 0 R >> /Encoding << /Type /Encoding /Differences [97 /sq /tri] >> /FirstChar 97 /LastChar 98 /Widths [1000 1000] >>"
    ));
    let _ = write!(resources, "/F31 {type3} 0 R ");
    content.extend(b"/F31 24 Tf (abab) Tj T*\n");
    content.extend(b"ET\n");
    doc.page(
        &format!("{LETTER} /Resources << /Font << {resources} >> >>"),
        content,
    );
    doc.finish("", None)
}

/// Fonts that are named but not embedded, which a viewer has to supply from
/// the system: common TrueType families and the four CJK character
/// collections (Japan1, GB1, CNS1, Korea1) with their predefined CMaps.
fn fonts_nonembedded() -> Vec<u8> {
    let mut doc = Doc::new();
    let mut resources = String::new();
    let mut content = String::from("BT 40 740 Td 30 TL\n");
    for (index, (base, label)) in [
        ("ArialMT", "Arial"),
        ("Arial-BoldMT", "Arial Bold"),
        ("TimesNewRomanPSMT", "Times New Roman"),
        ("TimesNewRomanPS-ItalicMT", "Times New Roman Italic"),
        ("CourierNewPSMT", "Courier New"),
        ("Verdana", "Verdana"),
        ("Calibri", "Calibri"),
    ]
    .iter()
    .enumerate()
    {
        let font = doc.add(format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /{base} /Encoding /WinAnsiEncoding >>"
        ));
        let _ = write!(resources, "/T{index} {font} 0 R ");
        let _ = writeln!(
            content,
            "/T{index} 16 Tf ({label}: Sphinx of black quartz 0123456789) Tj T*"
        );
    }
    // (base font, ordering, CMap, text as UTF-16BE hex, label)
    for (index, (base, ordering, cmap, text)) in [
        (
            "HeiseiMin-W3",
            "Japan1",
            "UniJIS-UCS2-H",
            "65E5672C8A9E306E30C630AD30B930C8",
        ),
        (
            "STSong-Light",
            "GB1",
            "UniGB-UCS2-H",
            "7B804F534E2D65876587672C",
        ),
        ("MSung-Light", "CNS1", "UniCNS-UCS2-H", "7E419AD44E2D6587"),
        (
            "HYSMyeongJo-Medium",
            "Korea1",
            "UniKS-UCS2-H",
            "D55CAD6DC5B40020D14DC2A4D2B8",
        ),
    ]
    .iter()
    .enumerate()
    {
        let descendant = doc.add(format!(
            "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{base} /CIDSystemInfo << /Registry (Adobe) /Ordering ({ordering}) /Supplement 2 >> /DW 1000 >>"
        ));
        let font = doc.add(format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{base} /Encoding /{cmap} /DescendantFonts [{descendant} 0 R] >>"
        ));
        let _ = write!(resources, "/C{index} {font} 0 R ");
        let _ = writeln!(content, "/C{index} 20 Tf <{text}> Tj T*");
    }
    content.push_str("ET\n");
    doc.page(
        &format!("{LETTER} /Resources << /Font << {resources} >> >>"),
        content.into_bytes(),
    );
    doc.finish("", None)
}

fn vector_heavy() -> Vec<u8> {
    let mut doc = Doc::new();
    let mut rng = Rng(7);

    // Page 1: 4000 stroked curves with varying colours, widths, caps and dashes.
    let mut content = String::new();
    for index in 0..4000 {
        let c = |rng: &mut Rng| rng.unit() * 612.0;
        let d = |rng: &mut Rng| rng.unit() * 792.0;
        let _ = writeln!(
            content,
            "{:.2} {:.2} {:.2} RG {:.2} w {} J {} j [{} {}] 0 d {:.1} {:.1} m {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} c S",
            rng.unit(),
            rng.unit(),
            rng.unit(),
            0.2 + rng.unit() * 3.0,
            index % 3,
            index % 3,
            1 + index % 5,
            1 + index % 4,
            c(&mut rng),
            d(&mut rng),
            c(&mut rng),
            d(&mut rng),
            c(&mut rng),
            d(&mut rng),
            c(&mut rng),
            d(&mut rng)
        );
    }
    doc.page(LETTER, content.into_bytes());

    // Page 2: shadings, a shading pattern, a tiling pattern, clipping and even-odd fills.
    let axial = doc.add(
        "<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [50 0 550 0] /Function << /FunctionType 2 /Domain [0 1] /C0 [1 0 0] /C1 [0 0 1] /N 1 >> /Extend [true true] >>",
    );
    let stitched = doc.add(
        "<< /ShadingType 3 /ColorSpace /DeviceRGB /Coords [300 300 0 300 300 150] /Function << /FunctionType 3 /Domain [0 1] /Functions [<< /FunctionType 2 /Domain [0 1] /C0 [1 1 0] /C1 [0 0.6 0] /N 1 >> << /FunctionType 2 /Domain [0 1] /C0 [0 0.6 0] /C1 [0 0 0.3] /N 2 >>] /Bounds [0.4] /Encode [0 1 0 1] >> /Extend [false true] >>",
    );
    let tiling = doc.add_stream(
        "/Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 20 20] /XStep 20 /YStep 20 /Resources << >>",
        b"1 0 0 rg 0 0 10 10 re f 0 0 1 rg 10 10 10 10 re f".to_vec(),
    );
    let shading_pattern = doc.add(format!(
        "<< /Type /Pattern /PatternType 2 /Shading {axial} 0 R >>"
    ));
    let content = String::from(
        "q 50 600 500 150 re W n /Sh1 sh Q\n\
         q 0 0 612 500 re W n 1 0 0 1 0 0 cm /Sh2 sh Q\n\
         /Pattern cs /P1 scn 50 380 200 100 re f\n\
         /Pattern cs /P2 scn 300 380 250 100 re f\n\
         0.2 0.4 0.8 rg 100 150 m 300 150 l 300 250 l 100 250 l h 150 180 m 250 180 l 250 220 l 150 220 l h f*\n\
         q 400 100 m 500 100 l 450 200 l h W n 0 g 380 80 150 150 re f Q\n"
    );
    doc.page(
        &format!("{LETTER} /Resources << /Shading << /Sh1 {axial} 0 R /Sh2 {stitched} 0 R >> /Pattern << /P1 {tiling} 0 R /P2 {shading_pattern} 0 R >> >>"),
        content.into_bytes(),
    );

    // Page 3: 40000 tiny filled rectangles.
    let mut content = String::new();
    for row in 0..200 {
        for column in 0..200 {
            let shade = ((row * 7 + column * 13) % 100) as f32 / 100.0;
            let _ = writeln!(
                content,
                "{shade:.2} {:.2} {:.2} rg {} {} 2.5 3.5 re f",
                1.0 - shade,
                0.5,
                20 + column * 3,
                20 + row * 3
            );
        }
    }
    doc.page(LETTER, content.into_bytes());
    doc.finish("", None)
}

fn image_heavy() -> Vec<u8> {
    let mut doc = Doc::new();
    let mut rng = Rng(11);
    let font = doc.font("Helvetica");

    // A scan-like page: 2480 x 3508 one-bit image mask (A4 at 300 dpi) with
    // a blotchy pattern, plus invisible text over it, as an OCR layer has.
    let (width, height) = (2480_usize, 3508_usize);
    let row_bytes = width.div_ceil(8);
    let mut bits = vec![0_u8; row_bytes * height];
    for y in 0..height {
        for byte in 0..row_bytes {
            let line = (y / 40) % 2 == 0 && (y % 40) < 6;
            bits[y * row_bytes + byte] = if line { rng.next() as u8 | 0x0F } else { 0xFF };
        }
    }
    let scan = doc.add_stream(
        &format!("/Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceGray /BitsPerComponent 1"),
        bits,
    );
    let ocr: Vec<String> = (0..30)
        .map(|line| format!("scanned page line {line} dragon ocr"))
        .collect();
    let mut content = b"q 595 0 0 842 0 0 cm /Scan Do Q\n".to_vec();
    content.extend(b"BT 3 Tr\n");
    content.extend(&text_block("F1", 12.0, 60.0, 780.0, 24.0, &ocr)[3..]);
    doc.page(
        &format!("/MediaBox [0 0 595 842] /Resources << /XObject << /Scan {scan} 0 R >> /Font << /F1 {font} 0 R >> >>"),
        content,
    );

    // A large RGB photo-like image (1500 x 1000, 8-bit).
    let mut rgb = Vec::with_capacity(1500 * 1000 * 3);
    for y in 0..1000_u32 {
        for x in 0..1500_u32 {
            rgb.extend([
                (x * 255 / 1500) as u8,
                (y * 255 / 1000) as u8,
                ((x ^ y) & 0xFF) as u8,
            ]);
        }
    }
    let photo = doc.add_stream(
        "/Type /XObject /Subtype /Image /Width 1500 /Height 1000 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Interpolate true",
        rgb,
    );
    doc.page(
        &format!("{LETTER} /Resources << /XObject << /Im {photo} 0 R >> >>"),
        b"q 540 0 0 360 36 400 cm /Im Do Q q 200 0 0 133 36 200 cm /Im Do Q".to_vec(),
    );

    // Indexed 4-bit, CMYK, 16-bit gray, an image with a soft mask, a stencil
    // mask painted in colour, an inverted /Decode and an inline image.
    let palette: String = (0..16).fold(String::new(), |mut text, i| {
        let _ = write!(
            text,
            "{:02X}{:02X}{:02X}",
            i * 17,
            255 - i * 17,
            (i * 40) % 256
        );
        text
    });
    let indexed = doc.add_stream(
        &format!("/Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace [/Indexed /DeviceRGB 15 <{palette}>] /BitsPerComponent 4"),
        (0..64 * 32).map(|i| (i % 256) as u8).collect::<Vec<u8>>(),
    );
    let cmyk = doc.add_stream(
        "/Type /XObject /Subtype /Image /Width 100 /Height 100 /ColorSpace /DeviceCMYK /BitsPerComponent 8",
        (0..100 * 100 * 4).map(|i| ((i * 7) % 256) as u8).collect::<Vec<u8>>(),
    );
    let gray16 = doc.add_stream(
        "/Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace /DeviceGray /BitsPerComponent 16",
        (0..64 * 64 * 2).map(|i| ((i * 3) % 256) as u8).collect::<Vec<u8>>(),
    );
    let mask = doc.add_stream(
        "/Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace /DeviceGray /BitsPerComponent 8",
        (0..64 * 64).map(|i| ((i % 64) * 4) as u8).collect::<Vec<u8>>(),
    );
    let masked = doc.add_stream(
        &format!("/Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace /DeviceRGB /BitsPerComponent 8 /SMask {mask} 0 R"),
        (0..64 * 64 * 3).map(|i| ((i * 5) % 256) as u8).collect::<Vec<u8>>(),
    );
    let stencil = doc.add_stream(
        "/Type /XObject /Subtype /Image /Width 32 /Height 32 /ImageMask true /BitsPerComponent 1",
        (0..32 * 4)
            .map(|i| if i % 8 < 4 { 0xF0 } else { 0x0F })
            .collect::<Vec<u8>>(),
    );
    let inverted = doc.add_stream(
        "/Type /XObject /Subtype /Image /Width 32 /Height 32 /ColorSpace /DeviceGray /BitsPerComponent 8 /Decode [1 0]",
        (0..32 * 32).map(|i| (i % 256) as u8).collect::<Vec<u8>>(),
    );
    let mut content = Vec::new();
    for (index, name) in ["Ix", "Cm", "G16", "Ma", "Inv"].iter().enumerate() {
        content
            .extend(format!("q 120 0 0 120 {} 600 cm /{name} Do Q\n", 40 + index * 110).as_bytes());
    }
    content.extend(b"1 0 0 rg q 150 0 0 150 40 400 cm /St Do Q\n");
    content.extend(b"q 100 0 0 100 300 400 cm BI /W 4 /H 4 /CS /G /BPC 8 ID ");
    content.extend((0..16).map(|i| (i * 16) as u8));
    content.extend(b"\nEI Q\n");
    doc.page(
        &format!("{LETTER} /Resources << /XObject << /Ix {indexed} 0 R /Cm {cmyk} 0 R /G16 {gray16} 0 R /Ma {masked} 0 R /Inv {inverted} 0 R /St {stencil} 0 R >> >>"),
        content,
    );
    doc.finish("", None)
}

fn page_geometry() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    let resources = format!("/Resources << /Font << /F1 {font} 0 R >> >>");
    let label =
        |text: &str, size: f32| text_block("F1", size, 20.0, 40.0, size, &[text.to_owned()]);

    // The largest page the format allows (200 in = 14400 pt), with a grid.
    let mut content = String::from("0.6 G 4 w\n");
    for step in 0..=36 {
        let at = step * 400;
        let _ = writeln!(content, "{at} 0 m {at} 14400 l S 0 {at} m 14400 {at} l S");
    }
    let mut big = content.into_bytes();
    big.extend(label("14400 x 14400 pt page", 600.0));
    doc.page(&format!("/MediaBox [0 0 14400 14400] {resources}"), big);
    doc.page(
        &format!("/MediaBox [0 0 20 20] {resources}"),
        b"0 0 1 rg 2 2 16 16 re f".to_vec(),
    );
    // Crop box inside the media box, and a media box with a negative origin.
    doc.page(
        &format!("/MediaBox [0 0 612 792] /CropBox [100 100 400 500] {resources}"),
        [
            b"0.9 g 0 0 612 792 re f 0 g\n".to_vec(),
            label("cropped", 24.0),
            b"1 0 0 rg 100 100 50 50 re f".to_vec(),
        ]
        .concat(),
    );
    doc.page(
        &format!("/MediaBox [-300 -300 300 300] {resources}"),
        [
            b"0 0.5 0 rg -300 -300 100 100 re f".to_vec(),
            label("negative origin", 24.0),
        ]
        .concat(),
    );
    for rotate in [90, 180, 270] {
        doc.page(
            &format!("{LETTER} /Rotate {rotate} {resources}"),
            [
                b"0 0 1 rg 0 0 60 60 re f 0 g\n".to_vec(),
                label(&format!("rotate {rotate}"), 40.0),
            ]
            .concat(),
        );
    }
    doc.page(
        &format!("{LETTER} /UserUnit 2 {resources}"),
        label("user unit 2", 40.0),
    );
    // Extreme aspect ratio.
    doc.page(
        &format!("/MediaBox [0 0 40 14000] {resources}"),
        label("tall", 20.0),
    );
    doc.finish("", None)
}

fn transparency() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Helvetica-Bold");
    let blend_modes = [
        "Normal",
        "Multiply",
        "Screen",
        "Overlay",
        "Darken",
        "Lighten",
        "ColorDodge",
        "ColorBurn",
        "HardLight",
        "SoftLight",
        "Difference",
        "Exclusion",
        "Hue",
        "Saturation",
        "Color",
        "Luminosity",
    ];
    let mut graphics = String::new();
    for (index, mode) in blend_modes.iter().enumerate() {
        let _ = write!(graphics, "/BM{index} << /BM /{mode} >> ");
    }
    graphics.push_str("/A50 << /ca 0.5 /CA 0.5 >> /A25 << /ca 0.25 >> ");

    // Page 1: overlapping translucent shapes and translucent text.
    let content = "/A50 gs 1 0 0 rg 100 400 200 200 re f 0 0 1 rg 200 450 200 200 re f \
                   0 0.7 0 rg 150 300 200 200 re f 0 G 8 w 100 100 m 500 300 l S \
                   /A25 gs 0 0 0 rg BT /F1 72 Tf 60 150 Td (translucent) Tj ET"
        .to_owned();
    doc.page(
        &format!(
            "{LETTER} /Resources << /ExtGState << {graphics} >> /Font << /F1 {font} 0 R >> >>"
        ),
        content.into_bytes(),
    );

    // Page 2: all 16 blend modes over a striped backdrop.
    let mut content = String::new();
    for index in 0..16 {
        let (column, row) = (index % 4, index / 4);
        let (x, y) = (30 + column * 145, 600 - row * 170);
        let _ = writeln!(
            content,
            "q /BM0 gs 0.9 0.8 0.2 rg {x} {y} 130 150 re f 0.1 0.5 0.9 rg {x} {y} 65 150 re f Q\n\
             q /BM{index} gs 0.8 0.2 0.5 rg {} {} 100 110 re f Q",
            x + 15,
            y + 20
        );
    }
    doc.page(
        &format!("{LETTER} /Resources << /ExtGState << {graphics} >> >>"),
        content.into_bytes(),
    );

    // Page 3: a luminosity soft mask built from a gradient.
    let gradient = doc.add(
        "<< /ShadingType 2 /ColorSpace /DeviceGray /Coords [0 0 400 0] /Function << /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >> /Extend [true true] >>",
    );
    let mask_group = doc.add_stream(
        &format!("/Type /XObject /Subtype /Form /BBox [0 0 612 792] /Group << /S /Transparency /CS /DeviceGray >> /Resources << /Shading << /Sh1 {gradient} 0 R >> >>"),
        b"/Sh1 sh".to_vec(),
    );
    let soft = doc.add(format!(
        "<< /Type /ExtGState /SMask << /Type /Mask /S /Luminosity /G {mask_group} 0 R >> >>"
    ));
    let content = "0.9 g 0 0 612 792 re f /Soft gs 0.8 0 0 rg 100 200 400 400 re f";
    doc.page(
        &format!("{LETTER} /Resources << /ExtGState << /Soft {soft} 0 R >> >>"),
        content.as_bytes().to_vec(),
    );

    // Page 4: isolated and knockout groups holding overlapping translucent shapes.
    let shapes = "/A50 gs 1 0 0 rg 20 20 120 120 re f 0 0 1 rg 80 60 120 120 re f";
    let group = |doc: &mut Doc, flags: &str| {
        doc.add_stream(
            &format!("/Type /XObject /Subtype /Form /BBox [0 0 220 200] /Group << /S /Transparency {flags} >> /Resources << /ExtGState << /A50 << /ca 0.5 >> >> >>"),
            shapes.as_bytes().to_vec(),
        )
    };
    let plain = group(&mut doc, "");
    let isolated = group(&mut doc, "/I true");
    let knockout = group(&mut doc, "/I true /K true");
    let content = "0.8 0.9 0.8 rg 0 0 612 792 re f q 1 0 0 1 40 540 cm /G1 Do Q q 1 0 0 1 300 540 cm /G2 Do Q q 1 0 0 1 40 300 cm /G3 Do Q";
    doc.page(
        &format!("{LETTER} /Resources << /XObject << /G1 {plain} 0 R /G2 {isolated} 0 R /G3 {knockout} 0 R >> >>"),
        content.as_bytes().to_vec(),
    );
    doc.finish("", None)
}

fn annotations_forms() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    let helv = doc.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Name /Helv >>");
    let form = |doc: &mut Doc, width: u32, height: u32, content: &str| {
        doc.add_stream(
            &format!("/Type /XObject /Subtype /Form /BBox [0 0 {width} {height}] /Resources << /Font << /Helv {helv} 0 R >> >>"),
            content.as_bytes().to_vec(),
        )
    };
    let page_two = doc.reserve();

    let highlight_ap = form(&mut doc, 200, 20, "1 1 0 rg 0 0 200 20 re f");
    let note_ap = form(
        &mut doc,
        24,
        24,
        "1 0.9 0.3 rg 0 0 24 24 re f 0 g 4 4 16 16 re S",
    );
    let square_ap = form(&mut doc, 100, 60, "0.2 0.5 1 RG 3 w 2 2 96 56 re S");
    let freetext_ap = form(
        &mut doc,
        160,
        40,
        "1 1 0.8 rg 0 0 160 40 re f 0 g BT /Helv 12 Tf 6 14 Td (free text) Tj ET",
    );
    let stamp_ap = form(
        &mut doc,
        120,
        40,
        "1 0 0 RG 2 w 1 1 118 38 re S 1 0 0 rg BT /Helv 16 Tf 14 12 Td (APPROVED) Tj ET",
    );
    let field_ap = form(
        &mut doc,
        180,
        24,
        "1 g 0 0 180 24 re f 0 G 1 1 178 22 re S 0 g BT /Helv 12 Tf 4 7 Td (DDpdf) Tj ET",
    );
    let combo_ap = form(
        &mut doc,
        120,
        24,
        "0.95 g 0 0 120 24 re f 0 G 0.5 0.5 119 23 re S 0 g BT /Helv 12 Tf 4 7 Td (second) Tj ET",
    );
    let yes_ap = form(
        &mut doc,
        20,
        20,
        "0 G 1 1 18 18 re S 4 4 m 16 16 l 4 16 m 16 4 l S",
    );
    let off_ap = form(&mut doc, 20, 20, "0 G 1 1 18 18 re S");
    let radio_ap = form(
        &mut doc,
        20,
        20,
        "0 g 10 10 m 10 14 l 14 10 l 10 6 l 6 10 l f",
    );
    let button_ap = form(
        &mut doc,
        100,
        28,
        "0.8 g 0 0 100 28 re f 0 g BT /Helv 12 Tf 10 9 Td (Submit) Tj ET",
    );

    let annots = [
        "<< /Type /Annot /Subtype /Link /Rect [54 700 250 720] /Border [0 0 1] /A << /S /URI /URI (https://example.com/corpus) >> >>".to_owned(),
        format!("<< /Type /Annot /Subtype /Link /Rect [54 670 250 690] /Border [0 0 1] /Dest [{page_two} 0 R /Fit] >>"),
        format!("<< /Type /Annot /Subtype /Highlight /Rect [54 640 254 660] /QuadPoints [54 660 254 660 54 640 254 640] /C [1 1 0] /AP << /N {highlight_ap} 0 R >> >>"),
        format!("<< /Type /Annot /Subtype /Text /Rect [300 700 324 724] /Contents (A sticky note) /Name /Note /AP << /N {note_ap} 0 R >> >>"),
        format!("<< /Type /Annot /Subtype /Square /Rect [300 620 400 680] /C [0.2 0.5 1] /AP << /N {square_ap} 0 R >> >>"),
        format!("<< /Type /Annot /Subtype /FreeText /Rect [420 640 580 680] /DA (/Helv 12 Tf 0 g) /Contents (free text) /AP << /N {freetext_ap} 0 R >> >>"),
        format!("<< /Type /Annot /Subtype /Stamp /Rect [420 560 540 600] /Name /Approved /AP << /N {stamp_ap} 0 R >> >>"),
    ];
    let mut annot_refs = String::new();
    for body in annots {
        let id = doc.add(body);
        let _ = write!(annot_refs, "{id} 0 R ");
    }
    // Widgets (form fields).
    let widgets = [
        format!("<< /Type /Annot /Subtype /Widget /FT /Tx /T (name) /V (DDpdf) /Rect [54 500 234 524] /DA (/Helv 12 Tf 0 g) /F 4 /AP << /N {field_ap} 0 R >> >>"),
        format!("<< /Type /Annot /Subtype /Widget /FT /Ch /Ff 131072 /T (combo) /V (second) /Opt [(first) (second)] /Rect [54 460 174 484] /DA (/Helv 12 Tf 0 g) /F 4 /AP << /N {combo_ap} 0 R >> >>"),
        format!("<< /Type /Annot /Subtype /Widget /FT /Btn /T (agree) /V /Yes /AS /Yes /Rect [54 420 74 440] /F 4 /AP << /N << /Yes {yes_ap} 0 R /Off {off_ap} 0 R >> >> >>"),
        format!("<< /Type /Annot /Subtype /Widget /FT /Btn /Ff 32768 /T (choice) /V /A /AS /A /Rect [100 420 120 440] /F 4 /AP << /N << /A {radio_ap} 0 R /Off {off_ap} 0 R >> >> >>"),
        format!("<< /Type /Annot /Subtype /Widget /FT /Btn /Ff 65536 /T (submit) /Rect [54 370 154 398] /F 4 /AP << /N {button_ap} 0 R >> >>"),
    ];
    let mut field_refs = String::new();
    for body in widgets {
        let id = doc.add(body);
        let _ = write!(annot_refs, "{id} 0 R ");
        let _ = write!(field_refs, "{id} 0 R ");
    }
    let lines: Vec<String> = [
        "Link to a web page",
        "Link to page two",
        "Highlighted text",
        "",
        "",
        "",
        "Form fields below",
    ]
    .iter()
    .map(|line| (*line).to_owned())
    .collect();
    doc.page(
        &format!("{LETTER} /Annots [{annot_refs}] /Resources << /Font << /F1 {font} 0 R >> >>"),
        text_block("F1", 12.0, 54.0, 704.0, 30.0, &lines),
    );
    let two = doc.add_stream(
        "",
        text_block("F1", 24.0, 72.0, 700.0, 30.0, &["Page two".to_owned()]),
    );
    doc.set(
        page_two,
        format!("<< /Type /Page /Parent 2 0 R /Contents {two} 0 R {LETTER} /Resources << /Font << /F1 {font} 0 R >> >> >>"),
    );
    doc.kids.push(page_two);
    let catalog = format!(
        "/AcroForm << /Fields [{field_refs}] /DA (/Helv 0 Tf 0 g) /DR << /Font << /Helv {helv} 0 R >> >> >>"
    );
    doc.finish(&catalog, None)
}

fn outline_names_attachments() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    let pages: Vec<usize> = (0..12)
        .map(|index| {
            doc.page(
                &format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>"),
                text_block(
                    "F1",
                    24.0,
                    72.0,
                    700.0,
                    30.0,
                    &[format!("Page {}", index + 1)],
                ),
            )
        })
        .collect();

    // Outline: three levels, Vietnamese titles in UTF-16, explicit and named
    // destinations, and a GoTo action. Each item is (title, parent, page).
    let items: [(&str, Option<usize>, usize); 7] = [
        ("Chương 1 — Tổng quan", None, 0),
        ("1.1 Giới thiệu", Some(0), 1),
        ("1.2 Định nghĩa", Some(0), 2),
        ("1.2.1 Ví dụ", Some(2), 3),
        ("Chapter 2", None, 4),
        ("2.1 Named destination", Some(4), 5),
        ("Appendix with action", None, 6),
    ];
    let ids: Vec<usize> = items.iter().map(|_| doc.reserve()).collect();
    let root = doc.reserve();
    let children_of = |parent: Option<usize>| -> Vec<usize> {
        (0..items.len()).filter(|i| items[*i].1 == parent).collect()
    };
    for (index, (title, parent, page)) in items.iter().enumerate() {
        let siblings = children_of(*parent);
        let position = siblings
            .iter()
            .position(|sibling| *sibling == index)
            .unwrap_or(0);
        let children = children_of(Some(index));
        let parent_id = parent.map_or(root, |parent| ids[parent]);
        let mut body = format!("<< /Title {} /Parent {parent_id} 0 R", utf16_hex(title));
        if position > 0 {
            let _ = write!(body, " /Prev {} 0 R", ids[siblings[position - 1]]);
        }
        if position + 1 < siblings.len() {
            let _ = write!(body, " /Next {} 0 R", ids[siblings[position + 1]]);
        }
        if let (Some(first), Some(last)) = (children.first(), children.last()) {
            let _ = write!(
                body,
                " /First {} 0 R /Last {} 0 R /Count {}",
                ids[*first],
                ids[*last],
                children.len()
            );
        }
        match index {
            5 => body.push_str(" /Dest (chap2-1)"),
            6 => {
                let _ = write!(
                    body,
                    " /A << /S /GoTo /D [{} 0 R /XYZ 0 800 0] >>",
                    pages[*page]
                );
            }
            _ => {
                let _ = write!(body, " /Dest [{} 0 R /XYZ 0 800 0]", pages[*page]);
            }
        }
        body.push_str(" >>");
        doc.set(ids[index], body);
    }
    let top: Vec<usize> = children_of(None).into_iter().map(|i| ids[i]).collect();
    doc.set(
        root,
        format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            top[0],
            top[top.len() - 1],
            items.len()
        ),
    );

    // Embedded files, a name tree of destinations and an old-style /Dests dictionary.
    let text_file = doc.add_stream(
        "/Type /EmbeddedFile /Params << /Size 12 >>",
        b"hello corpus".to_vec(),
    );
    let binary_file = doc.add_stream(
        "/Type /EmbeddedFile /Params << /Size 256 >>",
        (0..=255).collect::<Vec<u8>>(),
    );
    let spec_one = doc.add(format!(
        "<< /Type /Filespec /F (notes.txt) /UF (notes.txt) /EF << /F {text_file} 0 R >> >>"
    ));
    let spec_two = doc.add(format!(
        "<< /Type /Filespec /F (bytes.bin) /UF (bytes.bin) /EF << /F {binary_file} 0 R >> >>"
    ));

    // A signature field with a (non-verifiable) signature dictionary.
    let signature = doc.add(format!(
        "<< /Type /Annot /Subtype /Widget /FT /Sig /T (Signature1) /Rect [72 72 200 120] /F 4 /P {} 0 R /V << /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached /Reason (Reviewed by the corpus) /M (D:20260102030405+07'00') /ByteRange [0 0 0 0] /Contents <{}> >> >>",
        pages[0],
        "00".repeat(64)
    ));
    // The first page needs the widget in its /Annots.
    if let Obj::Raw(body) = &mut doc.objects[pages[0] - 1] {
        let text =
            String::from_utf8_lossy(body).replace(" >>", &format!(" /Annots [{signature} 0 R] >>"));
        *body = text.into_bytes();
    }

    let info = doc.add(format!(
        "<< /Title {} /Author (Corpus Generator) /Subject {} /Keywords (outline, names, attachments) /Creator (make_corpus) /Producer (DDpdf test corpus) /CreationDate (D:20260102030405+07'00') /ModDate (D:20260103040506Z) >>",
        utf16_hex("Tài liệu thử nghiệm"),
        utf16_hex("Outline, tên đích và tệp đính kèm")
    ));
    let catalog = format!(
        "/Outlines {root} 0 R /Dests << /oldname [{} 0 R /Fit] >> /Names << /Dests << /Names [(chap2-1) [{} 0 R /Fit] (chap1) [{} 0 R /Fit]] >> /EmbeddedFiles << /Names [(bytes.bin) {spec_two} 0 R (notes.txt) {spec_one} 0 R] >> >> /AcroForm << /Fields [{signature} 0 R] /SigFlags 1 >>",
        pages[2], pages[5], pages[0]
    );
    doc.finish(&catalog, Some(info))
}

fn encrypted(user_password: &[u8]) -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    doc.page(
        &format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>"),
        text_block(
            "F1",
            18.0,
            72.0,
            700.0,
            24.0,
            &[
                "Encrypted with RC4 128-bit".to_owned(),
                "secret dragon text".to_owned(),
            ],
        ),
    );
    let encryption = Encryption::new(user_password, b"owner-password");
    doc.write("", None, Some(&encryption))
}

fn long_document(pages: usize) -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Times-Roman");
    let resources = format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>");
    for page in 0..pages {
        let mut lines = vec![format!("Page {} of {pages} — marker{page}", page + 1)];
        lines.extend((0..38).map(|line| sentence(page * 50 + line)));
        doc.page(
            &resources,
            text_block("F1", 10.0, 54.0, 740.0, 12.5, &lines),
        );
    }
    doc.finish("", None)
}

// ---------------------------------------------------------------------------
// Damaged and hostile files
// ---------------------------------------------------------------------------

fn replace_first(data: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    match data.windows(from.len()).position(|window| window == from) {
        Some(at) => [&data[..at], to, &data[at + from.len()..]].concat(),
        None => data.to_vec(),
    }
}

fn damaged_files(base: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let mut files: Vec<(&'static str, Vec<u8>)> = Vec::new();
    files.push(("bad-truncated.pdf", base[..base.len() * 6 / 10].to_vec()));
    let xref = base
        .windows(4)
        .rposition(|w| w == b"xref")
        .unwrap_or(base.len());
    files.push((
        "bad-no-xref.pdf",
        [&base[..xref], b"%%EOF\n".as_slice()].concat(),
    ));
    files.push((
        "bad-startxref.pdf",
        replace_first(base, b"startxref\n", b"startxref\n99999"),
    ));
    let mut garbage_middle = base.to_vec();
    let mid = garbage_middle.len() / 2;
    let mut rng = Rng(3);
    for byte in &mut garbage_middle[mid..mid + 400] {
        *byte = rng.next() as u8;
    }
    files.push(("bad-garbage-middle.pdf", garbage_middle));
    files.push(("bad-empty.pdf", Vec::new()));
    files.push(("bad-header-only.pdf", b"%PDF-1.7\n".to_vec()));
    files.push((
        "bad-not-a-pdf.pdf",
        (0..4096).map(|_| rng.next() as u8).collect(),
    ));

    // Structural damage built with the writer.
    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    let content = text_block(
        "F1",
        12.0,
        50.0,
        700.0,
        14.0,
        &["wrong stream length".to_owned()],
    );
    let stream = doc.add_stream("", content);
    let page = doc.add(format!("<< /Type /Page /Parent 2 0 R /Contents {stream} 0 R {LETTER} /Resources << /Font << /F1 {font} 0 R >> >> >>"));
    doc.kids.push(page);
    let wrong_length = replace_first(&doc.finish("", None), b"/Length ", b"/Length 5 /Unused ");
    files.push(("bad-stream-length.pdf", wrong_length));

    let mut doc = Doc::new();
    let stream = doc.add_stream("/Filter /FlateDecode", b"this is not deflate data".to_vec());
    let page = doc.add(format!(
        "<< /Type /Page /Parent 2 0 R /Contents {stream} 0 R {LETTER} >>"
    ));
    doc.kids.push(page);
    files.push(("bad-flate-stream.pdf", doc.finish("", None)));

    // A page tree that contains itself, and a catalog without pages.
    let mut doc = Doc::new();
    doc.kids.push(2);
    files.push(("bad-page-tree-loop.pdf", doc.finish("", None)));
    let mut doc = Doc::new();
    let _ = doc.page(LETTER, b"0 g".to_vec());
    files.push((
        "bad-no-pages-key.pdf",
        replace_first(&doc.finish("", None), b"/Pages 2 0 R", b"/Other 2 0 R"),
    ));
    files.push(("odd-zero-pages.pdf", Doc::new().finish("", None)));

    // Resource exhaustion attempts.
    let mut doc = Doc::new();
    let mut content = "q ".repeat(50_000).into_bytes();
    content.extend(b"0 g 10 10 100 100 re f");
    doc.page(LETTER, content);
    files.push(("hostile-deep-q.pdf", doc.finish("", None)));

    let mut doc = Doc::new();
    let form = doc.reserve();
    doc.set(form, Vec::new());
    doc.objects[form - 1] = Obj::Stream {
        dict: format!("/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /Fm {form} 0 R >> >>"),
        data: b"0 g 0 0 50 50 re f /Fm Do".to_vec(),
    };
    doc.page(
        &format!("{LETTER} /Resources << /XObject << /Fm {form} 0 R >> >>"),
        b"/Fm Do".to_vec(),
    );
    files.push(("hostile-recursive-form.pdf", doc.finish("", None)));

    let mut doc = Doc::new();
    let mut content = "[".repeat(100_000).into_bytes();
    content.extend(b"0 g 10 10 100 100 re f");
    doc.page(LETTER, content);
    files.push(("hostile-deep-array.pdf", doc.finish("", None)));

    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    doc.page(
        &format!(
            "/MediaBox [0 0 1000000000 1000000000] /Resources << /Font << /F1 {font} 0 R >> >>"
        ),
        b"BT /F1 1000000000 Tf 0 0 Td (huge) Tj ET 0 0 1e9 1e9 re f".to_vec(),
    );
    doc.page(
        &format!("/MediaBox [0 0 1 100000000] /Resources << /Font << /F1 {font} 0 R >> >>"),
        b"0 0 1 1 re f".to_vec(),
    );
    doc.page(
        &format!("/MediaBox [0 0 0 0] /Resources << /Font << /F1 {font} 0 R >> >>"),
        b"0 0 1 1 re f".to_vec(),
    );
    doc.page(
        &format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>"),
        b"BT /Nope 12 Tf 10 10 Td (undefined font) Tj ET".to_vec(),
    );
    files.push(("hostile-huge-values.pdf", doc.finish("", None)));

    // Name and number trees whose /Kids point back at themselves, and page
    // labels with a start number and a prefix made to be huge.
    let mut doc = Doc::new();
    let _ = doc.page(LETTER, b"0 g".to_vec());
    let labels = doc.reserve();
    let long_prefix = "x".repeat(100_000);
    doc.set(
        labels,
        format!(
            "<< /Nums [0 << /S /A /St 9000000000000000000 /P ({long_prefix}) >>] /Kids [{labels} 0 R {labels} 0 R] >>"
        ),
    );
    let files_tree = doc.reserve();
    doc.set(
        files_tree,
        format!("<< /Kids [{files_tree} 0 R {files_tree} 0 R] >>"),
    );
    files.push((
        "hostile-trees.pdf",
        doc.finish(
            &format!("/PageLabels {labels} 0 R /Names << /EmbeddedFiles {files_tree} 0 R >>"),
            None,
        ),
    ));
    files
}

// ---------------------------------------------------------------------------

/// A two-column article for Split columns: a title and abstract across the
/// page, columns, a wide figure across both columns, and columns again.
fn two_column() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Times-Roman");
    let resources = format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>");
    let lines = |seed: usize, count: usize, chars: usize| -> Vec<String> {
        (0..count)
            .map(|line| sentence(seed * 100 + line).chars().take(chars).collect())
            .collect()
    };
    let columns = |seed: usize, top: f32, count: usize| {
        let mut out = text_block("F1", 11.0, 54.0, top, 13.0, &lines(seed, count, 38));
        out.extend(text_block(
            "F1",
            11.0,
            320.0,
            top,
            13.0,
            &lines(seed + 1, count, 38),
        ));
        out
    };
    // First page: title and abstract across, then two columns.
    let mut content = text_block(
        "F1",
        22.0,
        90.0,
        730.0,
        26.0,
        &[
            "A title that runs across both columns".into(),
            "of a two-column paper".into(),
        ],
    );
    content.extend(text_block("F1", 11.0, 90.0, 692.0, 13.0, &lines(90, 6, 85)));
    content.extend(columns(1, 590.0, 34));
    doc.page(&resources, content);
    // Following pages: columns only, and a page with a wide figure between them.
    for page in 2..5 {
        doc.page(&resources, columns(page * 2, 740.0, 54));
    }
    let mut content = columns(11, 740.0, 20);
    content.extend(
        b"0.5 w 60 440 492 120 re S 60 440 m 552 560 l S
",
    );
    content.extend(text_block("F1", 10.0, 90.0, 425.0, 12.0, &lines(95, 2, 85)));
    content.extend(columns(13, 395.0, 26));
    doc.page(&resources, content);
    doc.finish("", None)
}

/// Page labels for the page counter: an unnumbered cover, roman front matter,
/// then arabic pages from 1, and an appendix with a prefix.
fn page_labels() -> Vec<u8> {
    let mut doc = Doc::new();
    let font = doc.font("Helvetica");
    for page in 0..10 {
        let lines: Vec<String> = (0..30).map(|line| sentence(page * 100 + line)).collect();
        doc.page(
            &format!("{LETTER} /Resources << /Font << /F1 {font} 0 R >> >>"),
            text_block("F1", 11.0, 54.0, 740.0, 13.5, &lines),
        );
    }
    doc.finish(
        "/PageLabels << /Nums [0 << /P (Cover) >> 1 << /S /r >> 3 << /S /D >> 8 << /S /D /P (A-) /St 1 >>] >>",
        None,
    )
}

fn main() {
    let Some(directory) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: make_corpus <output-dir>");
        std::process::exit(2);
    };
    std::fs::create_dir_all(&directory).expect("create output directory");

    let simple = simple_text();
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("simple-text.pdf".to_owned(), simple.clone()),
        ("math-pages.pdf".to_owned(), math_pages()),
        ("two-column.pdf".to_owned(), two_column()),
        ("page-labels.pdf".to_owned(), page_labels()),
        ("fonts-mixed.pdf".to_owned(), fonts_mixed()),
        ("fonts-nonembedded.pdf".to_owned(), fonts_nonembedded()),
        ("vector-heavy.pdf".to_owned(), vector_heavy()),
        ("image-heavy.pdf".to_owned(), image_heavy()),
        ("page-geometry.pdf".to_owned(), page_geometry()),
        ("transparency.pdf".to_owned(), transparency()),
        ("annotations-forms.pdf".to_owned(), annotations_forms()),
        (
            "outline-names-attachments.pdf".to_owned(),
            outline_names_attachments(),
        ),
        ("encrypted-empty-password.pdf".to_owned(), encrypted(b"")),
        (
            "encrypted-user-password.pdf".to_owned(),
            encrypted(b"ddpdf"),
        ),
        ("long-3000-pages.pdf".to_owned(), long_document(3000)),
    ];
    files.extend(
        damaged_files(&simple)
            .into_iter()
            .map(|(name, data)| (name.to_owned(), data)),
    );
    for (name, data) in &files {
        std::fs::write(directory.join(name), data).expect("write corpus file");
        println!("{name}\t{}", data.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn md5_matches_the_reference_vectors() {
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(&md5(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            )),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn rc4_matches_the_reference_vector() {
        assert_eq!(hex(&rc4(b"Key", b"Plaintext")), "bbf316e8d940af0ad3");
    }

    #[test]
    fn every_sample_starts_as_a_pdf_or_is_deliberately_not_one() {
        let simple = simple_text();
        assert!(simple.starts_with(b"%PDF-1.7"));
        let damaged = damaged_files(&simple);
        assert!(damaged
            .iter()
            .any(|(name, data)| *name == "bad-empty.pdf" && data.is_empty()));
        assert_eq!(two_column()[..5], *b"%PDF-");
        assert_eq!(page_labels()[..5], *b"%PDF-");
        assert_eq!(fonts_mixed()[..5], *b"%PDF-");
        assert_eq!(transparency()[..5], *b"%PDF-");
        assert_eq!(annotations_forms()[..5], *b"%PDF-");
        assert_eq!(outline_names_attachments()[..5], *b"%PDF-");
    }
}
