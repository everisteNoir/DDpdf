//! Applying results that the PDF worker sends back to the UI.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn poll_worker(&mut self, ctx: &egui::Context) {
        // Bound UI-thread work per frame. A burst of rendered RGBA pages can be
        // large; draining it all at once increases peak memory and causes visible
        // frame stalls while textures are uploaded.
        const MAX_EVENTS_PER_FRAME: usize = 4;
        let mut processed = 0_usize;
        while processed < MAX_EVENTS_PER_FRAME {
            let Some(event) = self.worker.as_ref().and_then(PdfWorker::try_event) else {
                break;
            };
            processed += 1;
            match event {
                PdfEvent::DocumentOpened {
                    generation,
                    page_count,
                    first_page_size,
                    page_labels,
                } if generation == self.generation => {
                    self.page_count = page_count;
                    self.pdf_names_pages = page_labels.iter().enumerate().any(|(index, label)| {
                        !label.is_empty() && *label != (index + 1).to_string()
                    });
                    self.page_labels = page_labels;
                    self.printed_labels.clear();
                    self.thumbnail_followed = None;
                    self.document_ready = true;
                    if let Some(path) = self.document_path.clone() {
                        // Requests sent to an earlier open of this document are gone.
                        self.margins.forget_outstanding(&path);
                        self.structure.forget_outstanding(&path);
                    }
                    self.refresh_trust();
                    self.restore_margin_analysis();
                    self.restore_notes();
                    if let Some(index) = self.active_tab {
                        if let Some(tab) = self.tabs.get_mut(index) {
                            tab.page_count = page_count;
                        }
                    }
                    let mut page_sizes = vec![first_page_size; page_count];
                    let mut page_sizes_known = vec![false; page_count];
                    let previous_len = page_count
                        .min(self.page_sizes.len())
                        .min(self.page_sizes_known.len());
                    for index in 0..previous_len {
                        if self.page_sizes_known[index] {
                            page_sizes[index] = self.page_sizes[index];
                            page_sizes_known[index] = true;
                        }
                    }
                    self.page_sizes = page_sizes;
                    self.page_sizes_known = page_sizes_known;
                    if page_count > 0 {
                        self.page_sizes_known[0] = true;
                    }
                    self.page_index = self.page_index.min(page_count.saturating_sub(1));
                    self.outline.clear();
                    self.metadata.clear();
                    self.attachments.clear();
                    self.signatures.clear();
                    self.details_requested_mask = 0;
                    self.details_loaded_mask = 0;
                    self.save_active_page();
                    // The status line already shows the page count.
                    self.status = "Rendering…".to_owned();
                    self.last_error = None;
                    ctx.request_repaint();
                }
                PdfEvent::OutlineLoaded {
                    generation,
                    outline,
                } if generation == self.generation => {
                    self.outline = outline;
                    self.details_loaded_mask |= DETAILS_OUTLINE;
                    ctx.request_repaint();
                }
                PdfEvent::MetadataLoaded {
                    generation,
                    metadata,
                } if generation == self.generation => {
                    self.metadata = metadata;
                    self.details_loaded_mask |= DETAILS_METADATA;
                    ctx.request_repaint();
                }
                PdfEvent::AttachmentsLoaded {
                    generation,
                    attachments,
                } if generation == self.generation => {
                    self.attachments = attachments;
                    self.details_loaded_mask |= DETAILS_ATTACHMENTS;
                    ctx.request_repaint();
                }
                PdfEvent::SignaturesLoaded {
                    generation,
                    signatures,
                } if generation == self.generation => {
                    self.signatures = signatures;
                    self.details_loaded_mask |= DETAILS_SIGNATURES;
                    ctx.request_repaint();
                }
                PdfEvent::PasswordRequired { generation, wrong }
                    if generation == self.generation =>
                {
                    self.document_ready = false;
                    self.page_count = 0;
                    self.pending.clear();
                    self.background_pending.clear();
                    self.tile_pending.clear();
                    // A remembered password that no longer works is dropped.
                    if let Some(index) = self.active_tab {
                        let path = self.tabs[index].path.clone();
                        self.forget_password(&path);
                        self.tabs[index].password = None;
                    }
                    self.password_prompt = Some(PasswordPrompt { wrong });
                    self.password_input.clear();
                    self.status = "Password needed".to_owned();
                    ctx.request_repaint();
                }
                PdfEvent::DocumentOpenFailed {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.document_ready = false;
                    self.page_count = 0;
                    if let Some(index) = self.active_tab {
                        if let Some(tab) = self.tabs.get_mut(index) {
                            tab.page_count = 0;
                        }
                    }
                    self.pending.clear();
                    self.background_pending.clear();
                    self.tile_pending.clear();
                    self.last_error = Some(message.clone());
                    self.status = "Could not open document".to_owned();
                }
                PdfEvent::PageRendered {
                    request,
                    image,
                    page_size,
                    links,
                } if request.generation == self.generation => {
                    if let Some(bench) = self.ui_bench.as_mut() {
                        bench.page_rendered();
                    }
                    // Clear de-duplication before any stale-variant checks so a render
                    // that discovers Auto-Rotate geometry cannot leave a request stuck.
                    if let Some(tile) = request.tile {
                        let key = TileTextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            tile,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                            crop: request.crop,
                        };
                        self.tile_pending.remove(&key);
                    } else {
                        let key = TextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            target_width: request.target_width,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                            crop: request.crop,
                        };
                        self.pending.remove(&key);
                        self.background_pending.remove(&key);
                    }
                    if let Some(size) = self.page_sizes.get_mut(request.page_index) {
                        *size = page_size;
                    }
                    if let Some(known) = self.page_sizes_known.get_mut(request.page_index) {
                        *known = true;
                    }
                    self.sync_active_tab_page_geometry(request.page_index);

                    let active_color_options: ColorOptionsKey = self.color_options().into();
                    if request.color_mode != self.settings.color_mode
                        || request.color_options != active_color_options
                        || request.rotation_quarters
                            != self.effective_rotation_for_page(request.page_index)
                        || request.mirror_pages != self.settings.mirror_pages
                    {
                        // Drop stale output from a superseded color/rotation variant.
                        ctx.request_repaint();
                        continue;
                    }
                    // The worker validated the bitmap and converted it already.
                    let texture = ctx.load_texture(
                        format!(
                            "page-{}-{}-{}",
                            request.page_index, request.target_width, self.generation
                        ),
                        image,
                        TextureOptions::LINEAR,
                    );

                    if let Some(tile) = request.tile {
                        let key = TileTextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            tile,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                            crop: request.crop,
                        };
                        self.tile_pending.remove(&key);
                        if !self.tile_texture_cache.contains_key(&key) {
                            self.insert_tile_texture(key, texture);
                        }
                    } else {
                        let key = TextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            target_width: request.target_width,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                            crop: request.crop,
                        };
                        self.pending.remove(&key);
                        self.background_pending.remove(&key);
                        if key.target_width == THUMBNAIL_TARGET_WIDTH {
                            if !self.thumbnail_cache.contains_key(&key) {
                                self.insert_thumbnail(key, texture);
                            }
                        } else if !self.texture_cache.contains_key(&key) {
                            self.insert_texture(key, texture);
                        }
                        // The open status says "Rendering…" until a page arrives.
                        if self.status == "Rendering…" {
                            self.status.clear();
                        }
                        if let Some(path) = self.document_path.clone() {
                            self.page_links
                                .entry(path)
                                .or_default()
                                .insert(request.page_index, links);
                        }
                    }
                    ctx.request_repaint();
                }
                PdfEvent::ContentAnalyzed {
                    generation,
                    page_index,
                    bounds,
                } if generation == self.generation => {
                    self.record_content_analysis(page_index, bounds);
                    ctx.request_repaint();
                }
                PdfEvent::StructureExtracted {
                    generation,
                    page_index,
                    items,
                    references,
                } if generation == self.generation => {
                    self.record_structure(page_index, items, references);
                    ctx.request_repaint();
                }
                PdfEvent::AnchorText {
                    generation,
                    note,
                    text,
                } if generation == self.generation => {
                    self.record_anchor_text(note, text);
                    ctx.request_repaint();
                }
                PdfEvent::PageRenderFailed { request, message }
                    if request.generation == self.generation =>
                {
                    if let Some(tile) = request.tile {
                        let key = TileTextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            tile,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                            crop: request.crop,
                        };
                        self.tile_pending.remove(&key);
                    } else {
                        let key = TextureKey {
                            document_path: self.document_path.clone().unwrap_or_default(),
                            page_index: request.page_index,
                            target_width: request.target_width,
                            color_mode: request.color_mode,
                            color_options: request.color_options,
                            rotation_quarters: request.rotation_quarters,
                            mirror_pages: request.mirror_pages,
                            crop: request.crop,
                        };
                        self.pending.remove(&key);
                        self.background_pending.remove(&key);
                    }
                    self.last_error = Some(message);
                }
                PdfEvent::SearchCompleted {
                    generation,
                    search_id,
                    hits,
                } if generation == self.generation && search_id == self.search_id => {
                    self.search_hits = hits;
                    self.search_pending = false;
                    self.active_search_hit = if self.search_hits.is_empty() {
                        None
                    } else {
                        Some(0)
                    };
                    self.status = format!("{} matches", self.search_hits.len());
                    if let Some(first_hit) = self.search_hits.first() {
                        self.go_to_page(first_hit.page_index);
                    }
                    ctx.request_repaint();
                }
                PdfEvent::TextExtracted {
                    generation,
                    page_index,
                    text,
                } if generation == self.generation && self.pending_copy => {
                    self.pending_copy = false;
                    self.text_selection = None;
                    self.text_selection_dragging = false;
                    if text.is_empty() {
                        self.status = "No extractable text on this page".to_owned();
                    } else {
                        ctx.copy_text(text);
                        self.status =
                            format!("Copied text from page {}", self.page_label(page_index));
                    }
                }
                PdfEvent::TextUnitFound {
                    generation,
                    page_index,
                    bounds,
                } if generation == self.generation => {
                    if let (Some(bounds), Some(slot)) = (bounds, self.pending_unit_slot.take()) {
                        let bounds = self.transform_pdf_bounds(self.views.view(slot), bounds);
                        self.text_selection = Some(TextSelection {
                            page_index,
                            slot,
                            bounds,
                        });
                        self.text_selection_dragging = false;
                    }
                }
                PdfEvent::DocumentTextExported {
                    generation,
                    path,
                    page_count,
                } if generation == self.generation => {
                    self.pending_text_export = false;
                    self.status = format!(
                        "Exported text from {page_count} pages to {}",
                        path.display()
                    );
                    self.last_error = None;
                }
                PdfEvent::DocumentTextExportFailed {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.pending_text_export = false;
                    self.last_error = Some(message);
                    self.status = "Could not export document text".to_owned();
                }
                PdfEvent::AttachmentSaved {
                    generation,
                    name,
                    path,
                } if generation == self.generation => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_sub(1);
                    self.status = format!("Saved attachment '{}' to {}", name, path.display());
                    self.last_error = None;
                    if self.pending_open_attachment.as_ref() == Some(&path) {
                        self.pending_open_attachment = None;
                        self.open_path(path);
                    }
                }
                PdfEvent::AttachmentSaveFailed {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_sub(1);
                    self.last_error = Some(message);
                    self.status = "Could not save attachment".to_owned();
                }
                PdfEvent::AttachmentsSaved {
                    generation,
                    saved_count,
                    failures,
                    directory,
                } if generation == self.generation => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_sub(1);
                    self.status = format!(
                        "Saved {saved_count} attachment(s) to {}",
                        directory.display()
                    );
                    if failures.is_empty() {
                        self.last_error = None;
                    } else {
                        self.last_error = Some(failures.join("\n"));
                    }
                }
                PdfEvent::RequestFailed(message) => {
                    self.last_error = Some(message);
                }
                PdfEvent::WorkerFailed(message) => {
                    self.last_error = Some(message);
                    self.status = "PDF rendering worker failed".to_owned();
                }
                _ => {}
            }
        }
        if processed == MAX_EVENTS_PER_FRAME {
            ctx.request_repaint();
        }
    }
}
