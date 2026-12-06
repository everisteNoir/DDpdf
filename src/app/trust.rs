//! The Trusted / Untrusted state of the open document and the dialog that
//! changes it. The storage is in `trust_store`; this is what the app does
//! with it.
//!
//! Untrusted blocks only the actions that carry a document's own content out
//! of the reader: opening an external link and saving an embedded file.
//! Reading, searching, copying, notes, internal links, printing and the
//! reader's own exports are never blocked. Trusting needs the reader to type a
//! phrase, so it is never a stray click; it is a preference, not a promise
//! that the file is safe.

use super::trust_store::{self, TrustState};
use crate::app::*;

/// What the reader types to trust a document.
pub(in crate::app) const TRUST_PHRASE: &str = "Trust me bro";

/// Whether what was typed is the phrase (any letter case, spaces at the ends ignored).
fn confirms(typed: &str) -> bool {
    typed.trim().eq_ignore_ascii_case(TRUST_PHRASE)
}

/// The state the app shows for a document before it is known to be anything else.
pub(in crate::app) struct TrustDialog {
    /// What the reader tried that was blocked, if the dialog came from that.
    pub blocked: Option<String>,
    pub typed: String,
}

impl DdPdfApp {
    /// Reads the trust of the active document. Called when it is opened; an
    /// unreadable file is Untrusted.
    pub(in crate::app) fn refresh_trust(&mut self) {
        self.document_identity = self
            .document_path
            .as_deref()
            .and_then(trust_store::identity);
        self.document_trust = self
            .document_identity
            .as_ref()
            .map(trust_store::state)
            .unwrap_or_default();
    }

    /// Whether the active document is trusted *now*. The file is read again
    /// (a few hundred bytes plus the ends of the document), so trust given or
    /// taken back in another window, or a document edited since it was opened,
    /// counts.
    pub(in crate::app) fn is_trusted(&mut self) -> bool {
        self.refresh_trust();
        self.document_trust == TrustState::Trusted
    }

    /// For an action that Untrusted blocks: `true` if it may go on, otherwise
    /// shows the reader what was blocked and offers the Trust dialog.
    pub(in crate::app) fn allow_or_block(&mut self, what: &str) -> bool {
        if self.is_trusted() {
            return true;
        }
        self.status = format!("Blocked: {what} (this document is not trusted)");
        self.open_trust_dialog(Some(what.to_owned()));
        false
    }

    pub(in crate::app) fn open_trust_dialog(&mut self, blocked: Option<String>) {
        if self.document_path.is_some() {
            self.trust_prompt = Some(TrustDialog {
                blocked,
                typed: String::new(),
            });
        }
    }

    pub(in crate::app) fn revoke_trust(&mut self) {
        if let Some(identity) = self.document_identity.as_ref() {
            trust_store::revoke(identity);
        }
        self.refresh_trust();
        self.status = "This document is no longer trusted".to_owned();
    }

    pub(in crate::app) fn trust_dialog(&mut self, ctx: &egui::Context) {
        let p = self.palette();
        let name = self.document_name.clone();
        let Some(dialog) = self.trust_prompt.as_mut() else {
            return;
        };
        let mut open = true;
        let mut cancel = false;
        let mut confirmed = false;
        egui::Window::new("Trust this document?")
            .id(egui::Id::new("ddpdf_trust_document"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                if let Some(blocked) = &dialog.blocked {
                    ui.label(
                        egui::RichText::new(format!("Blocked: {blocked}."))
                            .strong()
                            .color(p.danger),
                    );
                    ui.label("DDpdf blocks this in a document you have not trusted.");
                    ui.add_space(4.0);
                }
                ui.label(egui::RichText::new(&name).strong());
                ui.add_space(4.0);
                ui.label(
                    "Warning: a PDF can have links whose real address is not the one \
                     it shows, and embedded files that can harm your computer if you \
                     open them. Trust only a document whose source you know. Trust is \
                     your own choice, not a promise that the file is safe, and DDpdf \
                     never runs a document's scripts or opens its files by itself.",
                );
                ui.add_space(6.0);
                ui.label(format!("To trust it anyway, type: {TRUST_PHRASE}"));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut dialog.typed)
                        .desired_width(220.0)
                        .hint_text(TRUST_PHRASE),
                );
                response.request_focus();
                let enter =
                    response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let ready = confirms(&dialog.typed);
                    if ui
                        .add_enabled(ready, egui::Button::new("Trust this document"))
                        .clicked()
                        || (enter && ready)
                    {
                        confirmed = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if confirmed {
            // The identity is read again so it is the file as it is now.
            let trusted = self
                .document_path
                .clone()
                .and_then(|path| trust_store::identity(&path).map(|identity| (identity, path)))
                .is_some_and(|(identity, path)| trust_store::trust(&identity, &path));
            self.refresh_trust();
            self.status = if trusted {
                "This document is now trusted".to_owned()
            } else {
                "Could not save the trust of this document".to_owned()
            };
            self.trust_prompt = None;
        } else if cancel || !open {
            self.trust_prompt = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_phrase_confirms() {
        assert!(confirms("Trust me bro"));
        assert!(confirms("  trust me bro "));
        assert!(confirms("TRUST ME BRO"));
        for wrong in [
            "",
            "trust",
            "trust me",
            "Trust me bro!",
            "Trust  me bro",
            "yes",
        ] {
            assert!(!confirms(wrong), "{wrong:?}");
        }
    }
}
