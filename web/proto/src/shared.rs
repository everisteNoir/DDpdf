//! The app's own PDF reading code, compiled for the web page as well: the
//! glyph layout and word/line finding (`text.rs`), the outline, page labels,
//! attachments and link reading (`objects.rs`), the one check for the address
//! of an external link (`document.rs`) and the plain data types they share.
//! Only a small stand-in for the app's `HayroDocument` lives here, with the
//! few fields those files read.
#![allow(dead_code, unused_imports, unused_variables)]

pub mod math {
    #[path = "../../../../../src/math/extract.rs"]
    mod extract;
    #[path = "../../../../../src/math/formula.rs"]
    pub mod formula;
    #[path = "../../../../../src/math/model.rs"]
    mod model;
    #[path = "../../../../../src/math/structure/mod.rs"]
    pub mod structure;
    pub use extract::build_page;
    pub use model::{
        ExtractedPage, ExtractionStatus, FontInfo, GlyphText, RawGlyph, TextBlock, TextLine,
    };
}

pub mod pdf {
    #[path = "../../../../../src/pdf/doc_types.rs"]
    pub mod doc_types;
    #[path = "../../../../../src/pdf/document.rs"]
    pub mod document;
    pub use doc_types::{AttachmentInfo, OutlineEntry, PdfLinkArea, PdfLinkTarget, SignatureInfo};

    pub mod hayro {
        use super::PdfLinkArea;
        use hayro::hayro_interpret::hayro_syntax::object::{Object, ObjectIdentifier};
        use hayro::hayro_interpret::hayro_syntax::page::Page;
        use hayro::hayro_interpret::hayro_syntax::Pdf;
        use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
        use std::cell::{OnceCell, RefCell};
        use std::collections::HashMap;

        pub struct HayroDocument<'p> {
            pub pdf: &'p Pdf,
            pub text_cache: InterpreterCache<'p>,
            pub settings: InterpreterSettings,
            pub page_ids: OnceCell<HashMap<ObjectIdentifier, usize>>,
            pub named_dests: OnceCell<HashMap<Vec<u8>, Object<'p>>>,
            pub link_pages: RefCell<HashMap<usize, Vec<PdfLinkArea>>>,
        }

        impl<'p> HayroDocument<'p> {
            pub fn new(pdf: &'p Pdf) -> Self {
                Self {
                    pdf,
                    text_cache: InterpreterCache::new(),
                    settings: InterpreterSettings::default(),
                    page_ids: OnceCell::new(),
                    named_dests: OnceCell::new(),
                    link_pages: RefCell::new(HashMap::new()),
                }
            }

            pub fn page(&self, page_index: usize) -> Option<&'p Page<'p>> {
                self.pdf.pages().get(page_index)
            }

            pub fn page_size(page: &Page<'_>) -> [f32; 2] {
                let (width, height) = page.render_dimensions();
                [width.max(1.0), height.max(1.0)]
            }

            pub fn page_ids(&self) -> &HashMap<ObjectIdentifier, usize> {
                self.page_ids.get_or_init(|| {
                    self.pdf
                        .pages()
                        .iter()
                        .enumerate()
                        .filter_map(|(index, page)| page.raw().obj_id().map(|id| (id, index)))
                        .collect()
                })
            }
        }

        use super::{AttachmentInfo, OutlineEntry};

        /// What the web page asks of the shared code.
        impl<'p> HayroDocument<'p> {
            /// The characters of a page in reading order with their boxes (page
            /// points, top-left origin); inferred spaces and breaks have none.
            pub fn chars(&self, page_index: usize) -> Option<Vec<(char, Option<[f32; 4]>)>> {
                let page = self.page(page_index)?;
                let glyphs = self.page_glyphs(page)?;
                Some(text::layout(&glyphs))
            }

            /// The page read for structure (the app's `extract_page`).
            pub fn extract(&self, page_index: usize) -> Option<crate::math::ExtractedPage> {
                let page = self.page(page_index)?;
                let [width, height] = Self::page_size(page);
                let (glyphs, fonts) = self.page_rich_glyphs(page)?;
                Some(crate::math::build_page(
                    page_index as u32,
                    width,
                    height,
                    glyphs,
                    fonts,
                ))
            }

            pub fn outline(&self) -> Vec<OutlineEntry> {
                self.collect_outline()
            }

            pub fn labels(&self, page_count: usize) -> Vec<String> {
                self.collect_page_labels(page_count)
            }

            pub fn attachments(&self) -> Vec<AttachmentInfo> {
                self.collect_attachments()
            }

            pub fn links(&self, page_index: usize) -> Vec<PdfLinkArea> {
                match self.page(page_index) {
                    Some(page) => self.page_links(page_index, page),
                    None => Vec::new(),
                }
            }

            pub fn attachment_file(&self, index: usize) -> Result<(String, Vec<u8>), String> {
                self.attachment_data(index)
            }

            pub fn page_attachment_file(
                &self,
                page_index: usize,
                annotation: usize,
            ) -> Result<(String, Vec<u8>), String> {
                self.page_attachment_data(page_index, annotation)
            }
        }

        #[path = "../../../../../../src/pdf/hayro/objects.rs"]
        mod objects;
        #[path = "../../../../../../src/pdf/hayro/text.rs"]
        pub mod text;
    }
}
