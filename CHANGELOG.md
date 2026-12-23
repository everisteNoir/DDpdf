# Changelog

## 1.3.3 — A Print dialog, a take-a-peek to look around in, better references

- **Web reader: password-protected PDFs.** A file that needs a password shows a box (masked field, Open / Cancel; a wrong password says so and asks again). The password is typed into the page and handed to the engine in the same page; it is not sent anywhere, not stored, and not remembered after the file is closed. "Save a copy" still saves the file as it was (with its password).
- A link that LaTeX left at the foot of the page before what it names (a statement or section that begins a page) now leads to the head of that page.
- References are found more often and point at the whole statement: a tall symbol no longer glues two lines of text together, a label with a list such as "e1, . . . , en" on its line is no longer taken for a contents entry, a statement goes on past a formula with a condition beside it, italic is recognised in TeX's Type 1 fonts, and the number of a wide equation may stand below it.
- **A Print dialog** (Ctrl+P) instead of handing the file to whatever program the system has for PDFs: printer, paper, pages (all, the current one, or a list such as "1-5, 8"; odd or even only; last page first), copies, two-sided, colour or black and white, 1 to 9 pages per sheet, size (fit, actual or a percentage) and orientation, with progress and Cancel. The preview shows each side of paper as it will come out. It prints in the file's own colours, whatever colour mode you read in. On Windows the pages are rendered at 300 DPI, so "Microsoft Print to PDF" gives pictures of the pages, not text; Linux and macOS send the PDF to `lp`.
- Take-a-peek is now a window you can move the pointer into: drag the picture (or use the wheel) to look around the page when less was recognised than belongs there, drag its corner to see more, double-click or press Reset view to go back to how it first looked. A view you changed is kept until you quit the app, and every link to the same place shows it that way.
- **A click on a link goes where the peek showed.** The peek of a link of the PDF (a reference to an exercise, theorem, equation or figure) already showed the statement it lands on, but a click went to the top of the page. It now scrolls to that statement (a little above it) and, in the Structure view, marks it. The same goes for clicking a reference the reader found in the text.
- **Web reader: the same peek as the app.** Hovering an internal link shows the statement, entry of the references, numbered equation or figure it lands on, whole, and what goes on from it on the next page, as in the app (it was a fixed strip of the page). A click goes to that statement and marks it for a moment. The page is read with the app's own `math::structure` code, now built into the web page too; `spot_at` and `more_after` are shared by the app and the web page.
- **Fix: a statement is no longer cut short at a formula of named maps.** In a line such as "α = ιL, β = πN, σ = ιN", the two-letter names looked like words, so the line was read as text and the statement was taken to end there: the words after it ("if and only if ...") and the formulas that follow were missing from the preview a reference shows. A word with a Greek letter is no longer counted as a word when telling a formula from a line of text.

## 1.3.2 — A window like the web reader, password-protected PDFs, Hayro 0.10

- **Password-protected PDFs open.** A file that needs a password now shows a box (masked field, Open / Cancel, Enter submits; a wrong password says so and asks again). The password is remembered in memory for that file until you quit the app, so Reload, search, and closing and reopening the tab do not ask again; nothing is saved to disk, and a file that changes (size or date) is asked for again. Cancel leaves a message instead of a document. Files with other encryption problems keep their own message.
- **Hayro 0.10.0** (was 0.9.0), with its vello_cpu 0.4 renderer, in the app and in the web reader (the web `.wasm` grows by about 6% gzipped). Only one API change reached our code: transparency groups now carry two more flags (isolated, knockout), which the text readers ignore.
- **Wider, adjustable left panels.** Drag the right edge of the Settings panel or of the sidebar's text panels (contents, search, favorites...) to change their width; it is remembered. Settings content that is still too wide scrolls sideways instead of being cut off (the Shortcuts table was).
- The toolbar controls are quieter, as on the web bar: no frame round the tools, a borderless Search field, and zoom as − + and one "100% ▾" menu.
- **The window follows the web reader.** The toolbar is one rounded bar: File (a sheet) and View (an eye) are icon menus at the left, Find sits in the middle, and on a wide window the page box, zoom, colour-mode and Settings buttons are on the right and the floating dock is not drawn (below 940 px it floats at the bottom as before). The Go To and Favorites menus are gone (the page box, shortcuts, the sidebar's star view and Ctrl+K do the same); Back and Forward in the page history are two arrow buttons beside the page box. Document tabs (Modern) are larger pills with Apple-style continuous corners. The pointer modes (select, hand, magnifier) sit at the foot of the sidebar rail, and the sidebar's text panels (contents, favorites, search results...) have a title and plain rows that light up under the pointer.
- **Interface in the style of the web reader.** The colour-mode control is now an icon in the toolbar (it was a text button in the dock, out of sight when the dock sits in the sidebar): a sun with rays while the page is shown dark (Smart dark, Full invert), and the same sun with its centre filled in while it is shown light (Original, Warm paper); it opens the same panel. The web reader uses the same two icons. In the Modern style the toolbar controls sit on one rounded card, as on the web page; Classic Respect keeps its flat bar and has the icons in its own drawing.
- **Fix: the application icon chosen in Settings now shows.** It only changed the window icon, which a window with its own title row never shows, so nothing seemed to happen; the logo in the title row and on the start page now follows the chosen icon (a built-in one or an imported file).
- **Fix: the narrow-window toolbar can be reached.** The window could not be made narrower than 760 px while the narrow layout starts below 720 px; the smallest window is now 420 × 480.
- **Narrow window: a tidier toolbar.** Below 720 px wide the menus fold into one "Menu" button, Find and Commands become icons, and Find, once open, takes the whole row. A new option in Settings > Reading, "On a narrow window, hide the toolbar while reading down" (off by default), slides the toolbar away while you scroll down and brings it back when you scroll up.
- **Web reader: link hints, a peek at links, favorites, text by page range, tidier bookmarks.** F puts two-letter hints on the links on screen. Hovering an internal link shows a small preview of where it goes. The Contents drawer keeps favorites (per file, in this browser; Rename and remove) and saves the text of a page range as a .txt. Bookmark titles that the file stored damaged are shown tidied: a run of replacement characters between letters becomes a dash ("Cayley–Hamilton") and a stray leading "to" before a section number is dropped.
- **Web reader: the app's own code for text and PDF objects.** The page now builds the app's `text.rs` (glyph layout), `objects.rs` (outline, page labels, embedded files, links) and the one check for external addresses (`document.rs`), with the shared data types in `src/pdf/doc_types.rs`; the web copy of the link code is gone. So the web reader gets: a Contents drawer (outline, by keyboard with Tab and Enter; says so when there is none), page labels (the page box shows i, ii, 12L and takes them), selectable and copyable text (double click a word, triple click a line, drag), search over the app's text layout (real spaces and line breaks), file-attachment icons on pages and an Attached files list (Save, and Open for an embedded PDF), all taken out of the PDF only when clicked.
- **File attachments on the page.** A file-attachment icon on a page can be clicked: a PDF opens as a new tab, any other file is saved where you choose (an Untrusted document asks for trust first, as for the panel). The Attachments panel has "Open in a tab" for embedded PDFs.
- **Presentation controls.** In a presentation, B or W blanks the screen to black or white (a click or an arrow brings the page back), L shows a red dot that follows the pointer, and the page number is shown in the corner.
- **Link hints.** F shows a two-letter hint over every link on screen; typing it follows the link (Esc cancels).
- **Select a word or a line.** A double click on the text of a page selects the word under the pointer, a triple click the line; copy (Ctrl+C) then copies just that. Dragging a rectangle works as before.
- **Extract text for a range of pages.** "Extract text from document" asks for the first and last page (all pages by default) before it asks where to save.
- **Rename a favorite.** Right-click a favorite in the Favorites panel and choose Rename to give the page a name of your own.

## 1.3.1 — Trusted documents, one window, a better web reader

- **Web reader: fits the text, slim on a phone, link to GitHub.** "Fit text" (the default zoom) shows the text block across the screen and hides the margins of the page, which are only cut off by the frame (the page is drawn whole, nothing extra is rendered); "Fit page" keeps the old fit. A page that has something in the cut margins (a wide figure or table, a cover) shows it: that page alone gets a wider frame, drawn smaller if it does not fit the screen, so nothing is lost. On a phone the bar is one slim row (search opens in its place) that slides away when you read down. A GitHub link to get the desktop app is in the bar and on the start page; the "Licences" link left the bar (it stays on the start page). The hidden file input no longer shows in the bar. The DDpdf logo is on the start page and is the tab icon. In Original colours the ground behind the pages is grey, not near-white (the page itself stays as it is). "Fit text" now makes the text block as wide as a page used to be, so the text is larger, and a scan (no text to go by) has its margins found from the first pages drawn.
- **Web reader: open a PDF from a link.** A link button next to Open (and on the start page) takes an https address and opens the PDF, if the site lets other pages read it (CORS); otherwise it says so and the file can be downloaded and opened. No cookies or referrer are sent, files over 300 MB are refused, and `?url=https://…` only fills the box (the reader presses Open), except for the owner's own site, whose links open at once.
- **Fix:** the magnifier stays while the mouse button is held and the pointer moves. It used to vanish after a few pixels, because the window toolkit stops counting a press that has moved as "down on" the page; the lens now remembers its own press until the button is released, and follows the pointer from page to page (it is not drawn off the page, where it would have panicked).
- **One window: opening a PDF adds a tab, and the session comes back in one window.** Opening a PDF (from Explorer or the command line) while DDpdf is running now adds it as a tab of the window that is open, and brings that window forward, instead of starting another DDpdf. Starting DDpdf no longer starts one extra window for each window saved by earlier runs (opening a PDF used to leave a window of its own behind each time): the tabs of all the saved windows come back as tabs of one window. "New window" still opens a window of its own.
- **Security: limits for odd files.** Page labels with a huge start number, letter run or prefix no longer build giant strings (which could end the whole program), name and number trees whose /Kids point back at themselves no longer hang the reader, an embedded file is not decoded in full just to be listed, a page raster of more than 150 million pixels is refused, and a panic on one page no longer ends the PDF worker for every tab (the request is skipped with a message). The PDF and analysis threads have a larger stack. CI now also runs `cargo audit`, and the corpus smoke test walks page labels and embedded files and includes a hostile-trees file.
- **Security: Trusted / Untrusted documents.** Every PDF starts Untrusted, shown in the status line. In an Untrusted document, opening a link outside the reader (http, https, mailto) and saving an embedded file are blocked, with a message and the Trust dialog; reading, search, copying, notes, internal links, printing and exports are not touched. To trust a document you press "Trust me bro" in a dialog that carries a warning (from the status line, File menu, Document properties, the command palette, or the message of a blocked action); "Stop trusting" takes it back. Trust is kept in a small file per document, outside the PDF, tied to the document's fingerprint and modification time, so a document that has changed is Untrusted again and a renamed or moved one keeps its trust. It is a preference, not a promise that the file is safe.
- **Security:** the address of an external link is checked more strictly (http, https and mailto in any letter case; no control, space or direction-changing characters; at most 2048 bytes; no user name before the host, as in `https://trusted.example@other.example`), attachment names are cut to 120 characters, and the web reader checks a link again before using it, ignores a `?url=` that is not on its own site, and sets a Content-Security-Policy.

## 1.3.0 — Web reader and better detection

- **Web reader (separate from the app).** A page that opens a PDF in the browser, with the colour modes of the app, zoom, text search with the matches highlighted and next/previous, the links the PDF already has (internal references and web addresses, with a Back button), and Save PDF. Nothing is uploaded; the engine (Hayro, as WebAssembly) runs in the browser. It lives in `web/`, builds and publishes itself to GitHub Pages through `.github/workflows/pages.yml`, and does not change the desktop app.
- **Fix:** a mention of a statement at the start of a wrapped line ("... follows from Theorem 2.17 and" / "Proposition 1.2. ..." on the next line) is no longer taken for the statement itself, so the reference to it links to the real one instead of being left ambiguous.
- **Fix:** bookmarks that lost their Vietnamese letters in the PDF itself ("Ðinh lý", "Li nói u": the generator wrote them in an encoding without those letters) get them back from the table of contents or the headings the text prints at the same place. The viewer's font was never the cause: the letters are not in the file's bookmarks.
- **Fix:** the Structure panel no longer overflows. The tabs and the filters wrap instead of running past the edge (a row too wide widened every row under it, which cut the page numbers of the list), and in the relations of an item the title gives way to the page and the tag, not the other way round.
- **Fix:** a statement is peeked whole when its text is cut by a formula or a list: a second part "(ii) ..." after a display, a formula set on the line of the label with the end of the sentence below it ("Lemma 2.3 (Ribet)." ... "for irreducible"), and a statement on a page with no second column whose label line happens to end before the middle of the page. An equation number in brackets low on the page is no longer taken for a page number.
- **Contents from the document's own table of contents.** A PDF without bookmarks now shows in the Outline the table of contents it prints for itself ("1.2 Simple iteration . . . 17", "Preface vi"), with each entry going to the page that shows the number it names (printed page numbers, page labels or Roman numerals). Only when the text has no such table are the sections found by scanning the pages used, as before.
- **Fix:** equation numbers at the left margin are found when the equation stands on the same line as its number ("(1.11) H1(Qp, V) = ..."), when the equation is set close beside the number, and when the number stands beside the middle of a display of several lines. Papers that number every equation "(1)", "(2)" ... at the left margin are read too; a plain number that starts over in a document (the items of a list) is not taken for an equation's.
- **Fix:** "[4, Theorem 2.3]" and "([5], Lemma 1.2)" are theorems of the work cited, no longer links to a theorem of the same number in the text.
- **Chapters 4 and 5 of a book are found, and a statement number is read within its chapter.** "Chapter 4" alone on a line is a heading; sections numbered "1.", "2." under it answer to "Section 4.1", "Section 4.2". A line that merely begins "Proposition 2.15" far from the statements 2.14 and 2.16 is a mention, not a second statement, so "Proposition 2.15" has one place.
- **Citations named by letters** ("[Ri2]", "[Ray 1]", "[BCDT]") are read like numbered ones: the list of references is read first and a bracket that names one of its entries is a link. "Theorem 2.1.4 of [Wi1]" is a theorem of the work cited, not of the text.
- **Take a peek shows the whole display** of an equation: the rows of a matrix, the two sides of a fraction and the limits of a sum, not only the line with the number ("(1.2)").
- **Figures and tables.** "Figure 3", "Fig. 3", "Fig. 3b", "Table II", "Tab. 2" are links to the caption of that figure or table; resting on one shows the picture or the rows with the caption. The picture is the part of the page between the caption and the text on its side (above for a figure, below for a table, or the other side when the rows or labels touch the caption there, and the way most of the document's captions go when the page does not say). "Figure 2 shows ..." at the start of a line is a mention, "Figure 2. Plot of ..." is a caption.
- **Equations whose number starts over** ("(3)" in every section of a book) are found in the section of the mention, or failing that its chapter, when the equation is not more than ten pages away; before, such mentions were left unlinked as ambiguous.
- **Fix:** a link of the PDF to the list of references is yellow even when its text is not a bracketed number ("Smith (2010)"): it is judged by the place it lands on.
- **Smart Dark and Adaptive Inversion are one mode.** Coloured lines and terms turn lightness the other way and keep their hue; colour photographs now keep their true colours, in Smart Dark, Warm Paper and Custom (the page's images are found from its content, so the grays of a photograph are not mixed up with the text beside it; scanned pages, gray images and masks are recoloured as before). Settings saved with Adaptive Inversion load as Smart Dark.
- **Fix:** sections numbered "1.", "2.", "3." under a "Chapter 4"-style heading no longer hide the chapters of the contents from the text; a section heading set at the centre of the page, in a block of several lines or with a closing bracket ("3. Some results on subgroups of GL2(k)"), is found.
- **Take a peek shows the whole statement.** A theorem, lemma or definition that a display splits into blocks ("... Then", the formula, "where ...") is shown to its end: the display after it, the words that go on from it and the items of its list, up to the proof or the next statement; before only the part with the label was shown.
- **Fix:** a table or figure no longer takes in the second line of the caption of the one above it (Table 3 showed the end of Table 2's caption).
- **Fix:** a link of the PDF itself to a figure or table (hyperref's red "Table 3") shows the whole figure or table with its caption when rested on, not a band of the page at the height it names.
- **Faster reading of a document's structure:** labels are looked for in a line only where a word could begin one, and accents are folded only for letters that have any; about a quarter less time for a 900-page book.
- **Equations and Symbols in the Structure view.** Three tabs: Statements (as before), Equations (the numbered equations, with the start of each; a plain number at the margin that comes back on every page is a list's and is left out) and Symbols (the single letters a document uses, most used first, with what the text says each is: "Let G be a finite group", "where n is the order of G", "denote by S the set of ..."; a symbol the text never explains is listed with its uses only, and only when used often). Click a row to go there.
- **Structure lists filter by chapter and by how sure the recognition is.** The chapter is the top heading level found in the text; "Any match / Fairly sure / Sure" replaces the Weak box, and what you confirmed counts as sure. The chapter filter applies to all three tabs.
- **Control over the reading of a document.** The Structure view shows where it stands (Not read, Reading, Paused, Cancelled, Partly read, Ready, Needs review) with Pause, Cancel, Resume and Restart; Cancel forgets the pages asked for, Restart reads everything again and keeps your corrections. Two new settings: read only when asked (nothing is read until you press Analyse) and the background workload (Low reads one page at a time with pauses, High asks for pages as fast as they are taken).
- **Pages are analysed on other threads.** The text of a page is still read by the PDF thread, but deciding what it holds goes to up to two analysis threads (`DDPDF_ANALYSIS_THREADS` sets the number), so the PDF thread is free to render at once; the stored result is byte for byte the same as before (checked on a 706-page book).
- **More mentions are found.** Plural keywords ("Lemmas 1.4 and 1.5", "Theorems 2.1, 2.2 and 2.3", "Equations (1) and (2)", "Sections 2 and 3") make a link for each number. "The previous lemma", "the next theorem", "the lemma above" are links to the nearest lemma (theorem) in that direction, within two pages and never the one the words are written in; their box is dashed, as for any link chosen by position, and the relations say how each was found. Only after "the" are these words read, so "Fermat's last theorem" is left alone.
- **Links by hand.** Right-click a link in the relations of an item to remove it (it is no longer drawn on the page, and is listed under "Removed by you" to bring back); right-click another item in the Structure list to make the selected item mention it. Both are kept for the document.
- **Chapter and document maps.** The map window has three views: the item, its chapter (the mentions between it and the other chapters, with their number) and the document (every chapter on a circle, an arrow for each pair that mention each other, thicker for more), each also as a list.
- **A statement or a table that runs over the page is shown whole.** A theorem or definition that reaches the foot of the page with its sentence unfinished is shown, when rested on or chosen, with the first paragraph of the next page under it ("goes on on p. 8"); a table with its caption repeated ("Table 3 (continued)") shows both parts, and "Table 3" is no longer ambiguous for having two captions.
- `.claude/settings.json` is no longer tracked by git.

## 1.2.0 — References, notes and contents

### Bibliography and contents

- **Citations are links.** A bracketed number in the text (`[12]`, `[3, 5, 7]`, `[4–6]`; each number of a list is its own link) gets a box around it when it names an entry of the list of references, and works like the other references: rest on it to see the entry as printed, click to go there, right-click to pin. Entries are recognised as lines that begin `[12]`, or `12.` (also when the number stands apart from the text, as in some journals) with the lines that go on from them. A numbered list counts as a list of references when it is under a heading such as *References* or its entries carry years, so lists of exercises are not taken for one. Brackets of two numbers (`[1, 2]`) are links too, unless what stands before them says they are an interval (a sign such as `=` or `∈`, "interval", "over", or a variable and "in": "t in [1, 2]"); `[0, 1]` and indices such as `x[1]` are left alone. When a book has a list of references for each chapter, a number links to the next list after the mention (dashed box). References of the kinds above (*Theorem 2.3* and so on) are boxed instead of underlined from now on.
- **Contents for documents without an outline.** The Outline view of a PDF that has no bookmarks shows the sections found in the text instead (the same ones as in Structure), with the page of each; click to go there. All pages are read for it, as for the Structure view, and a counter shows how far. When a section such as 2.3 is found but no heading for chapter 2, a "Chapter 2" entry is added at that section so the sections are grouped under it.
- **Fix:** the page number in the bar at the bottom of the window sat higher than the "/ 10" beside it; it is now centred.
- **Chapters count up.** In the contents from the text, chapters must follow each other (1, 2, 3 …): exercise numbers ("17. Prove that …") and the entries of a contents page ("13.4 …" before chapter 1) are no longer listed as chapters or sections. A heading such as "1. Introduction" set in the size of the text (only bold) is now found when it is a short line of its own.
- **Take a peek.** Resting on a link that the PDF itself has (a citation, a contents entry) shows a picture of where it goes, as it does for the links found in the text; a mention the PDF already links gets no box of its own.
- **Fix:** the boxes around mentions were shifted from the text; they now follow the position of each character. A heading whose number and title are set apart ("2" … "Preliminaries") is found.
- **Outline for PDFs that have bookmarks.** A bookmark whose heading is numbered in the text shows the number ("Giới thiệu" → "1.1. Giới thiệu"). A stretch of 60 or more pages with no bookmark at all (book with bookmarks only for the solutions at the back) is filled with the sections found in the text. The Outline view now reads every page for this.
- **More headings found.** Numbered titles in the size of the text ("1.2 Simple iteration", "3. A generalization of …"), numbered running heads for books that show nothing else, and sections whose number stands apart from the title. Guesses at sections must follow the order of the chapter, so numbered exercises are not listed.
- **More references found.** A number in brackets with no word before it ("(12.45)", "by (1) and (2)") links to the equation of that number; an equation numbered at the end of its own line ("… , (1.9)") is found; "Chapter 4" links to a chapter heading numbered "4" (also one that is only in the running head).
- **Take a peek on the PDF's own links** now shows the entry, statement or equation that starts at the place the link lands, instead of a wide part of the page.
- **Structure view no longer lists sections** (they are in the Outline view).
- **Chapters start on the page that opens them.** A chapter number in large type above its title ("2", then "Solution of systems …" below it) is one heading, so the contents and "Chapter 2" links go to the opening page rather than to the first page with the running head.
- **Equation numbers after dots** ("k = 0, 1, 2, . . . , (1.17)") and numbers of display equations that run close to the right edge are found as labels. The take-a-peek of a PDF's own link to a bibliography entry no longer shows the whole page when the entry numbers stand in a column of their own.
- **Sidebar:** Outline and Structure are now side by side.
- **Two-column pages.** The number of a display equation is looked for at the right edge of its own column (the middle of the page for the left one), so (17) beside a left column is a label like any other. Equations tall with limits or fractions, and labels on the last line of a column, are found too; a line of prose ending in a number ("… relations (6)") is still not a label.
- **Every link has a box.** The links a PDF has of its own (citations, contents entries, URLs) were drawn by nobody, so a PDF that names no colour or draws no border showed no sign of them. They now get a hollow box like the links found in the text: yellow for a link to the list of references, red for any other (Settings → Mathematics → colours, and an option to use the colour the PDF gives its own links, as hyperref does). The boxes found in the text use the same colours.
- **Brackets in a formula are not citations.** `A =∆ [1]` (an element of an algebra), `x ∈ [3]` and `[1]2` are no longer taken for a citation: a sign before the bracket, or a power or index after it, makes it part of the formula.
- **Page numbers as printed.** A PDF that names no page labels showed 1, 2, 3 for its pages, not the numbers on them (a book's preface in Roman, chapter 1 starting at page 1, a journal article starting at page 154). The number each page prints at its head or foot ("12", "– 12 –", "xiv", "Page 3 of 14", "3 of 7", a number at the end of a running head) is now read, and the numbers that keep step across pages give a label to every page, also to those that print none (the first page of a chapter); a break in the numbering (Roman, then Arabic) is followed. The page box, the status bar, thumbnails, search results, favorites, "Go to page" and the references use them; typing a printed number goes to that page. A page with no number of its own (a cover) is shown as "(1)". PDFs that name their pages are left as they are. The pages are read for this in the background when you are idle, about 3 ms each, and the result is kept with the structure index.
- **The box takes in the word.** A link the PDF puts on the number only ("IV" of "Sect. IV", "2" of "Theorem 2", as hyperref does) is boxed with the word before it, when the text says that word and number are one mention.
- **Equation numbers at the left margin.** A numbered display equation with its number to the left ("(2.27)" level with a diagram or formula set well to its right) is found, for numbers with a dot only: a plain "(3)" at the left margin is a list item far more often. Items such as "(1) For a ring ..." are not taken for equations.
- **Outline:** room is kept at the right edge so the scroll bar no longer covers the printed page numbers.
- **Outline shows the printed page** of each entry, at the right edge (the number printed on the page, or the PDF's own label).
- **Sections numbered in Roman** ("Sect. IV", "Section VII", "Sect. IV-B") and the abbreviation *Sect.* are links. "IV-B" goes to the subsection B inside section IV, or to section IV when the text has no heading for B.
- The stored index has a new format, so a document is read once more.

### Magnifier

- **Magnifier.** A third tool beside *Select text* and *Hand* (or press `M`): hold the mouse button on a page and a lens around the pointer enlarges what is under it; let go and it goes away. The lens shows a fresh render of that part of the page, so small print and formulas are sharp, not stretched pixels. Ctrl + mouse wheel (or a pinch) changes the enlargement while the lens is held. Settings → *Magnifier*: lens size, enlargement (3× by default) and round or rectangular.

### Idle reading

- **Pages far from the one you read are no longer read in the background by default.** With *Show references as links* on, only the twelve pages each side of the reading position are read (the Structure view still reads the whole document). New setting *Mathematics → Read the whole document when idle* (off by default): once nothing has been scrolled, typed or moved for about a second and a half, the rest is read, and it stops as soon as you act. Links to places far from where you are need those pages read first.

### Reading aids

- **References are links.** A mention that names one object (*Theorem 2.3*, *Section 4*, *Equation (2.7)*) is underlined on the page. Rest the pointer on it and a picture of what it names appears (the statement as it is printed, in the page's colours); click to go there (Alt+← comes back); right-click to *Pin on screen*. A link chosen by position rather than by the text (see below) is underlined with dashes. Ambiguous and unresolved mentions are not underlined; the Relations panel still lists them.
- **Pin a statement** (right-click a link, or an item in Structure → *Pin on screen*): it stays in a small window while you read the proof on another page; click the picture to go to it, close it with ×. Up to four per document, kept until the document is closed.
- **Numbers that restart** (*Example 3* in every chapter) are resolved when only one of them lies in the same section, or failing that the same chapter, as the mention. The link is marked *inferred* with the reason; when two or more share the section it stays ambiguous.
- **Contents pages no longer fill the Structure list**: a page with five or more headings, or three with page numbers at their ends, is a contents list and yields no sections. Numbered exercise lines read as headings in some books are gone too.
- Setting *Mathematics → Show references as links* (on by default). The pages are read in the background for it, nearest to the reading position first, about 3 ms a page, and kept in a small file per document; turn it off to read pages only while the Structure view is open. The stored index has a new format, so a document is read once more.

### References

- **Relations** in the Structure view: click an item and a panel under the list shows what it is related to — the section it is in, the statement a proof belongs to (or the proofs of a statement), what it mentions and what mentions it. Click an entry to go to it, or to the place where it is mentioned. *Map* opens a small map of the item and its neighbours; click a box to go there.
- Only what the text says is linked. A mention is a keyword and a number: *Theorem 2.3*, *Lemma 1.4 and 1.5*, *Section 4*, *Chapter 2*, *Equation (2.7)* (also Vietnamese: *Định lý 2.3*, *mục 4*, *phương trình (5)*). It is resolved only when exactly one object carries that number; when several do (numbering that restarts in every chapter) it is marked **ambiguous**, and when none does, **not found** (the page may not be read yet or the object not recognised). A proof is tied to its statement when it says so (*Proof of Theorem 2.3*, "stated") and otherwise when it directly follows a theorem, lemma, proposition or corollary ("inferred", drawn dashed on the map; hover for the reason). Nothing is linked by guessing from the meaning of a sentence.
- Not recognised: plural keywords (*Lemmas 1 and 2*), a heading-like line that begins with *Section n* (taken for a heading or a contents entry), equations numbered anywhere but at the right edge, links you add or remove by hand.
- The pages are read once more (the stored index has a new format), about 0.7 ms a page more; relations are built from what is read and cost nothing while reading.
- Developer: `ddpdf --bench file.pdf --math-extract` also reports mentions (resolved, ambiguous, unresolved), equation labels and proof links, and lists a sample of the mentions that did not resolve.

### Notes

- **Notes** (a new speech-bubble view in the sidebar): attach a note to a page, a rectangle, a passage or formula, or a recognised theorem or section. Right-click a page for *Add note here*; select a rectangle first and right-click it for *Add note to selection* (the text in it is read and kept with the note); right-click an item in Structure for *Add note*. A small tag marks each note on its page (hover to read, click to open it); the note chosen in the list is outlined. Notes have free text, tags (Important, Question, Check, Exam or your own), a pin, and are listed pinned first, then in reading order; the list can be searched (formulas in any spelling: `x^2` finds `x²`), filtered by tag, or limited to the current page.
- Notes are stored outside the PDF, one small file per document in the `notes` folder of the configuration folder, named after the document's content (size and both ends), so a moved or renamed copy keeps its notes. A file that cannot be read is set aside, never overwritten. Edits are stored a moment after typing stops.
- Each text note keeps the text it was made on and checks, when the document opens, that the text is still inside its rectangle. If it is not (the PDF was replaced by another edition), the note is marked **detached** in the list and on the page; it is never moved by itself. *Re-anchor* moves it to the rectangle you select and reads the text again.

### Formula search

- **Find in formulas**: the Find bar has a new scope button beside Aa and ab. It cycles *All* (as before), **Σ** (formulas only) and *Text* (outside formulas). Formula search matches symbols, not spellings: `ϵ`, `ε` and `\varepsilon` are one symbol, `x²`, `x^2` and the PDF's `x2` are one text, italic and bold letters match plain ones, minus signs and primes are folded, and spaces do not matter. TeX names work in the query (`\in`, `\leq`, `\mathbb{R}`, `\partial` ...). It matches spellings only, never equivalent formulas, and the results list shows the text as the document has it. A match counts as a formula when it contains a mathematical symbol or lies on a line made of symbols (a display equation); a letter in a sentence is text. Search results show italic and double-struck letters as plain ones.

- Developer: `ddpdf --bench file.pdf --search TEXT --scope all|text|formulas` prints the first hits.

### Split columns and page labels

- **Structure** (a new Σ view in the sidebar): lists the sections and the labelled statements of the document — Definition, Axiom, Theorem, Lemma, Proposition, Corollary, Proof, Example, Remark, Exercise — in reading order, in English and Vietnamese (Định lý, Bổ đề, Chứng minh ...), with the page label and the first words of each. Click one to go to it; it is outlined on the page. Right-click to change its type, confirm it or hide it; weak matches are marked "candidate" and can be left out ("Weak"). Pages are read in the background only while the view is open, nearest to the reading position first (about 1.5 ms a page), and the result is kept in a small file per document in the configuration folder; your corrections are kept in a separate file so a better detector never loses them. Ordinary reading pays nothing for it.
- Developer: `src/math/` turns a page's glyphs into lines and blocks in reading order (columns, headings, equation numbers) and `src/math/structure` recognises sections and statements from them; `ddpdf --bench file.pdf --math-extract [--out DIR]` reports the cost, the items found and writes pages with the boxes drawn on them.

- **Split columns** (Settings → Reading, View → Split columns, or the `V` key) replaces Two-column pages. Each two-column page becomes virtual pages that behave like normal pages: a title, abstract or wide figure across both columns is one full-width page, and the columns below it are a left page and a right page. The page counter shows the page label plus `L` or `R` (`5L`, `5R`; a full-width part shows just `5`). Continuous mode scrolls as if the document had one column; Single, Facing and Book work on the virtual pages too (Facing and Book pair consecutive ones). Search, links, text selection, Go To (type `5L`, `iii`, `Cover`) and the reading position follow the parts. Pages without two columns stay whole. A running header and footer are not part of the parts. The old `V` cycling (whole, left, right) is gone; settings saved with it still load.
- **Page labels**: the page counter, the status bar, Go To and Properties use the PDF's own page labels (`i`, `ii`, `iii` for front matter, `Cover`, prefixed appendix numbers) instead of the physical page number when the document has them.
- **Colour modes merged**: Math Dark is now Smart Dark (graph lines and coloured terms are lifted on the dark surface) and Math Paper is Warm Paper; Adaptive Inversion stays. The Appearance list has six modes; settings saved with the old names still load.
- Test PDFs `two-column.pdf` and `page-labels.pdf` in `examples/make_corpus.rs`; a `pdf-test/` folder (ignored by git) holds sample PDFs for local testing.

### Linux and macOS releases

- Version tags now also publish a Linux x86-64 tarball and a macOS universal `DDpdf.app` (Apple Silicon and Intel, ad-hoc signed) beside the Windows files, with checksum files; see `.github/workflows/release-unix.yml` and `scripts/package-unix.sh`.

## 1.1.0 — Reading mathematics

- **Smart Margin** (Settings → Reading, View → Margins): trims the blank margins of every page for display only, inside the existing Single, Continuous, Facing and Book views. Modes: Off, Auto, Tight and Manual. Header and page numbers can be kept, Facing/Book views keep the gutter, and a document-wide box keeps pages from jumping in size. A preview shows what will be cropped; the PDF is never modified.
- Search highlights, links and text selection stay aligned on cropped pages at every rotation and mirror setting; the reading position is kept when margins change.
- **Math Dark**, **Math Paper** and **Adaptive Inversion** colour profiles: dark saturated graph lines are lifted so they stay readable on dark backgrounds, bright fills are dimmed, and Adaptive Inversion flips lightness while keeping hue. Custom colours still use the Custom mode.
- A document can keep its own colour profile, Smart Margin and zoom ("Keep appearance and margins for this document").
- **Two-column pages**: Settings → Reading → Two-column pages shows the left or right column filling the width (columns are detected even under a full-width title). The `V` key (and the command palette) cycles whole page, left column, right column. A title or abstract spanning both columns is left out of a single column's view. With a column in focus, Page Down and the arrow keys read column by column: left column, right column, then the left column of the next page (and back the other way). Pages with a wide figure or equation across both columns keep showing the whole page, so nothing is cut. `ddpdf --bench file.pdf --margins` checks the margin analysis against the rendered pages.
- Rendering quality: small pages are rendered finer, zooming shows a draft first (switchable), and prefetch follows the scrolling direction.
- Smart Margin Auto no longer inflates memory: pages are rendered once the pages around the reading position are analysed (at most a short wait), so bitmaps are not drawn for crops that are about to change. On a 33-page chapter the peak memory while scrolling dropped from about 370 to 200 MiB, against 160 MiB with Smart Margin off.
- Smart Margin remembers its analysis of each document between sessions (a small file per document in the configuration folder, keyed by path, size and modification time): a book you come back to is cropped at once, with no analysis wait and no background work for the pages already analysed.
- Start-up is about twice as fast (first page at ~240 ms instead of ~510 ms): the window icon, the icon variants and the logo are embedded at 256 pixels, so 1024-pixel images are no longer decoded and rescaled at every start. Margin analysis is also 2.6 times faster.
- Recolouring pictures and graphs is faster: Math Dark on a photograph-sized page takes about 20 ms instead of 115 ms, the other modes about half as long; pages of text take as long as before.
- The Find bar's close button (×) now clears the search highlights, like Esc.
- Settings → Reading → Scrolling sets the mouse wheel and touchpad speed (0.5× to 4×; the usual speed is 1×).
- A page whose margins are refined only slightly by later analysis keeps the crop it was already drawn with, so it is not rendered again (a little less memory while a document is first analysed).
- LaTeX test sources for calculus, linear algebra, geometry, graphs, two-column and book layouts in `examples/math-corpus` (`scripts/build-math-corpus.ps1`).
- Not included: OCR, formula recognition, LaTeX copy, a separate "Math View" mode.

## 1.0.0 — Pure-Rust PDF engine

- DDpdf now renders with **Hayro**, a pure-Rust PDF engine. PDFium and `pdfium.dll` are gone: the application is one executable, the installer and portable ZIP no longer carry a PDF library, and Linux and macOS builds no longer depend on a bundled binary.
- Raised the minimum Rust version to 1.92, which Hayro requires.
- Rendering, search and recoloring are faster: multi-threaded rasterization, cached page text, cached page rasters for tiles of expensive (image-heavy) pages, table-driven Smart Dark / Warm Paper / Custom colour modes, cached link data.
- Pages with form widgets now use the high-resolution tile path like any other page.
- Link areas on pages whose media box does not start at the origin are now placed correctly.
- Outline entries are shown on one line, and empty outline titles and blank document-information fields are no longer listed. Links to other documents (`GoToR`) are no longer treated as links within the document.
- Fonts that a PDF names but does not embed (non-embedded CJK text in particular) are now taken from the fonts installed on the system.
- New diagnostics: `ddpdf --bench`, `DDPDF_UI_BENCH`, `DDPDF_CONFIG_DIR`, a generated PDF test corpus (`examples/make_corpus.rs`) and a corpus smoke test in CI.
- Known differences from PDFium: some non-embedded Latin fonts (for example Verdana) are drawn with a built-in substitute instead of the installed font, a catalog without `/Pages` is not repaired, and neither engine asks for a password.

## 0.3.4 — Interface and performance improvements

- Refreshed the application interface.
- Improved application performance.
- Updated release and installer version metadata.

## 0.3.2 — M1.6 rotated-tile matrix correction

- Correct the pre-rotation translation vectors used by direct PDFium tile rendering at 90° and 270°. `PdfMatrix` rotates the translation vector as part of composition; the previous offsets moved the page outside the full raster quadrant and caused the all-quarter-turn bounds regression test to fail.
- Keep 0° and 180° transforms unchanged. Tile clipping, mirroring, form-widget preview fallback, cache identity and visible-tile scheduling are unchanged.
- Keep the existing `pdfium-render 0.8.37` / PDFium API 7543 dependency combination.
- Strengthen the rotated-tile regression coverage for all four quarter turns and non-zero tile offsets.

**Verification:** source-level correction and ZIP integrity only in this packaging environment; Rust/Cargo is unavailable here. On Windows run `cargo fmt --all`, `cargo check`, `cargo test`, and `cargo build --release`; then visually inspect rotated PDFs at 400–800% zoom, including mirrored pages.

## 0.3.1 — M1.6 tile-rendering safety and compact toolbar follow-up

- Keep the dragon emblem off the toolbar beside File; preserve the recovered width for document names. The dragon remains on the empty-document welcome screen and as the native window/taskbar icon.
- Preserve the high-zoom tile path for ordinary pages, but detect interactive form widgets before rendering a clipped tile. PDFium's custom matrix+clip path cannot render form data; pages containing widgets therefore retain the full-page preview rather than being covered by tiles that could hide form controls.
- Cache unsupported form-widget pages per document generation in the worker, so the annotation scan happens only once per page and remaining queued tile requests are skipped without allocating bitmaps.
- Let the UI suppress further tile requests for those pages and clear their pending tile keys when the worker reports the fallback. No error toast is shown; the readable preview remains visible.
- Fix missing explicit imports in the new worker regression-test module for `PdfPoints` and `mpsc`.
- Keep the pinned `pdfium-render = 0.8.37` / PDFium API 7543 combination; partial tiles still render into tile-sized buffers using the compatible matrix+clip API, with no full-resolution page bitmap allocation.

**Verification:** source and ZIP checks only in this packaging environment; Rust/Cargo is unavailable. On Windows run formatting, check, tests and release build, then test normal pages and AcroForm/XFA pages at 400–800% to confirm widget-bearing pages use the preview fallback without losing their form appearance.

## 0.3.0 — M1.6 visible tile rendering and compact toolbar

- At high zoom (`target_width > 1,600 px`), render a 960 px full-page preview and overlay only 512×512 PDFium tiles intersecting the viewport. The renderer allocates a tile-sized bitmap and uses the complete-page raster size plus a page-to-device matrix and bitmap clipping to crop the requested tile; it does not allocate a full 8,000 px page bitmap for a 512 px region. The matrix/clipping path is compatible with the pinned `pdfium-render 0.8.37` / PDFium API 7543 and avoids the newer `set_origin()` API introduced in 0.9.3.
- Tile requests are bounded (maximum 16 in flight) and only generated for visible cells. Tiles nearest the centre of the visible page region are requested first; cells beyond the first bounded batch are picked up on subsequent repaints as the queue drains. Off-screen regions keep the low-resolution preview until they enter the viewport.
- The tile cache is independently bounded to 48 entries and shares the estimated 96 MiB RGBA budget with the existing eight-entry full-page preview cache. Under memory pressure, detail tiles are evicted before page previews. Document path, page, tile geometry, color mode/options, rotation and mirror form the cache identity.
- Existing page search/highlight, text selection and hyperlink interaction layers remain above the composited preview/tile image. The original full-page renderer remains in use below the 1,600 px threshold and still supplies page link geometry.
- Remove the dragon image from the toolbar beside File so it no longer consumes document/tab-name width. Keep the dragon on the no-document welcome view and as the native window/taskbar icon.
- Add tile geometry, viewport intersection, off-screen suppression and centre-priority unit tests. No new runtime dependency or extra PDFium worker is introduced.

**Verification:** static source review and ZIP integrity only in this packaging environment; Rust/Cargo is unavailable here. Run the Windows commands and follow `docs/m1-milestones.md`, especially tile crop alignment at 400–800%, page rotations, mirror, colors, search highlights and memory pressure.

## 0.2.9 — M1.5 multi-resolution zoom cache and DarkDragon branding

- Reuse the closest cached page raster when the target zoom resolution changes. The currently cached texture is scaled immediately, so zoom interaction does not wait for another PDFium render; after 140 ms without a further target-resolution change, DDpdf queues one sharper render for the settled zoom. Returning to a previously cached resolution uses the exact texture without rerendering.
- Cache matching is strict across document path, page, color mode/options, rotation and mirror state; a raster from another document or visual variant is never used as a preview. Cache lookups refresh LRU recency and the existing 8-texture / 96 MiB estimate remains in force.
- Keep speculative next-row prefetch out of the short zoom-settle window so it cannot compete with the final visible-page render.
- Add a transparent black dragon-head logo, use it in the toolbar and empty-document screen, and set a matching native window/taskbar icon. PNG decoding is enabled explicitly and only for the embedded PNG assets; no new rendering backend or PDF runtime is introduced.
- Add tests for choosing the nearest cached resolution and preventing cross-document/page cache reuse. The Windows runtime checklist includes immediate preview, final-resolution render, returning to a cached zoom, cache invalidation and logo visibility.
- Use the public design principles documented by SumatraPDF and Okular as references only: asynchronous page rendering, resolution-keyed cache reuse, requested-size page images, and viewport-aware cache eviction. No upstream source code or artwork is copied.

**Verification:** source and archive structure are statically reviewed in this environment; Rust/Cargo is unavailable here. Run the full Windows checks in `docs/m1-milestones.md` before treating v0.2.9 as build-verified.

## 0.2.8 — PDF worker idle-lifetime fix

- Fixed a critical worker-lifecycle regression: an 8 ms idle timeout was incorrectly treated as channel disconnection, causing the PDFium worker thread to exit while the application was still running.
- Added explicit `Request`, `Idle`, and `Disconnected` polling states. The worker now stays alive during normal idle periods and exits only after both work channels are disconnected or it receives the explicit shutdown control message.
- Added regression tests proving that work submitted after an idle interval is still received and that disconnection is reported only when both work queues are closed.
- Replaced the deprecated atomic `fetch_update` call in the Windows touchpad hook with a compare-exchange loop, retaining compatibility with the declared Rust 1.80.1 minimum version.

**Verification:** source-level review and ZIP integrity only in this packaging environment. Run `cargo fmt --all`, `cargo check`, `cargo test` and `cargo build --release` on Windows. In particular, verify that opening, rendering, idle waiting, switching documents, and reopening a document all work without `PDF worker is unavailable` errors.

## 0.2.7 — M1.4 fast tab reactivation and progressive background work

- Keep the known page count and per-page geometry in each in-memory tab. When switching back to a recently viewed PDF, DDpdf can immediately paint any path-keyed cached page textures and restore the saved page/scroll position while the single PDFium worker reopens that document. Cache misses are not submitted until the matching document-open event arrives, preventing requests from being consumed by the previous active PDF.
- Record the active tab's current page, raw ScrollArea offset and normalized Continuous row fraction on every reader frame. Save the outgoing tab state before switching or closing, and persist it to settings; the fraction preserves the page-relative location after window/zoom changes.
- Split outline, metadata, document attachments and signature inspection into separate bounded background jobs. Queue at most one ancillary job per UI frame, and request each category only when its corresponding UI is opened. Thumbnail renders also use the background queue, so they cannot delay the full-resolution page in the reader viewport.
- Retain the one-active-PDFium-document architecture to avoid the RAM cost of holding multiple PDFium documents open. The path-keyed 8-texture / estimated 96 MiB LRU still allows recently rendered pages to be reused across tabs.
- Reduce page raster oversampling from 1.25× to 1.15× and cap the target width at 2,400 pixels. This reduces raster/bitmap/upload work while retaining modest supersampling on high-DPI displays; all reading features remain enabled. The `DocumentOpened` event also carries only the first-page size; the UI creates its fallback geometry array locally, avoiding a duplicate per-page array transfer.
- Keep bounded priority/background queues, lazy page geometry, Glow renderer, release LTO and existing color/search/link/attachment/export workflows. No dependency was added.
- Add a document-ready gate: cached textures can be painted during tab reactivation, but uncached render requests wait until the worker confirms the correct document is active. This prevents stale-generation requests from being stranded during fast tab switches.

**Verification:** source-level checks and ZIP integrity only in the packaging environment; Cargo/Rust is not installed here. Run the Windows build and M1.4 runtime checklist before treating this version as build-verified.

## 0.2.6 — M1.3 tab restoration and prioritized rendering

- Persist the active document position into its tab model every reader frame, then save the per-document page index and scroll position when switching tabs, closing a tab, or exiting. This prevents a stale in-memory offset from replacing the last reading position when the visible page has not changed.
- Store a normalized position within the current continuous row in addition to the absolute scroll offset. Restore from the page/row anchor and fraction so the reading position survives changes in window size, zoom, and page-row geometry. Existing settings files remain compatible through serde defaults.
- Preserve a small, path-keyed page texture LRU across tab switches. Returning to a recently viewed PDF can reuse its rendered pages without keeping a second PDFium document open. Closing or reloading a document drops its cached textures and link map.
- Remove the blocking scan of up to 2,048 page dimensions from the document-details request. True page geometry is learned when each page is actually rendered; unknown pages use the first-page estimate until visited. Auto-rotate is corrected after the page's real dimensions arrive and the page is re-rendered when needed.
- Split the PDF worker into bounded priority and background queues. Visible-page renders, searches and user-triggered work take precedence over one-row-ahead prefetch and document-details collection. Stale generation requests are skipped after tab changes; Open/Close still use the control channel.
- Keep the one-active-PDFium-document model, Glow renderer, 8-texture / 96 MiB estimated RGBA cache budget, and speed-balanced release profile. No new runtime dependency was added.
- Avoid cloning all page-geometry arrays every time one page finishes rendering; only the changed page's geometry is copied into its tab state.
- Add regression tests for backwards-compatible page-state settings, normalized scroll-position persistence and worker queue priority.

**Verification:** source package is statically reviewed and ZIP integrity checked in the packaging environment. Cargo/Rust is not installed here; run the Windows verification checklist before treating this version as build-verified.


## 0.2.5 — M1.2 pointer-anchored zoom and memory-bounded rendering cache

- Change zoom anchoring from the top-left/top edge of the current row to the pointer position. The transform preserves the document point beneath the cursor in both axes, accounts for centered pages when they fit the viewport, and retains the fixed top inset and optional page-pan translation in Single/Facing/Book and Continuous layouts.
- Capture the pointer position at the zoom input event (including Windows Precision Touchpad Ctrl-wheel captured by the native hook), then apply the scroll offset after the new page geometry is calculated. If no pointer is over the reader viewport, use the viewport centre as a predictable fallback.
- Ctrl/gesture zoom now also exits Fit Height mode, so the zoom factor is not silently ignored by a fit mode.
- Bound the GPU page-texture cache by both an eight-texture limit and an estimated 96 MiB RGBA budget. Refresh cache recency when a page is requested, so visible pages stay warm while old/high-resolution textures are evicted first. A single current texture is retained even if it alone exceeds the estimate.
- Keep the speed-balanced release profile (`opt-level = 2`, thin LTO, one codegen unit and stripped symbols); make the no-debug-info release setting explicit. Do not trade PDF rendering responsiveness for a speculative size-only optimization.
- Add regression tests for mouse-pointer anchoring in Continuous and spread layouts, centered-page margins, fixed page-pan offsets, and invalid geometry. Cargo/build verification must still be performed on Windows.

## 0.2.4 — M1.1 Windows pinch input and document-wide Hand Tool

- Fix the Windows Precision Touchpad path at the input boundary. Windows encodes pinch as `WM_MOUSEWHEEL` with `MK_CONTROL` set, but Winit 0.29.15 derives modifiers from its keyboard layout cache and does not forward that message flag. DDpdf now uses a thread-specific `WH_CALLWNDPROC` observer to retain the original signed wheel delta and route it to zoom instead of page scrolling. The observer does not consume or modify Windows messages; it only records Ctrl-marked wheel deltas.
- Keep unsafe native interop isolated in `src/windows_touchpad.rs`; unsafe code remains denied project-wide and is allowed only for this small Win32 boundary module.
- Detect native `egui::Event::Zoom`, modified mouse-wheel zoom events and zoom-factor changes. Lock ScrollArea wheel handling until the raw/smoothed scroll stream is quiet for 15 consecutive frames (about 250 ms at 60 Hz), rather than releasing after only a few frames. Clear both public scroll accumulators on every locked frame.
- Hold and re-apply the last ScrollArea offset throughout the zoom lock, and reset the ScrollArea identity once at the start of the gesture to clear stale kinetic velocity. This prevents a residual wheel/trackpad tail or old fling from moving the PDF while zooming.
- Anchor zoom at the top edge of the current page row instead of the viewport centre. In Continuous mode, preserve the same virtual row and relative position within that row; in Single/Facing/Book mode, preserve the page position below the fixed top inset. This avoids changing to a different page row as page geometry changes.
- Disable ScrollArea's built-in drag-to-scroll path. The Hand Tool converts a viewport-wide left drag into ScrollArea offset changes, so panning traverses virtualized rows across pages and gaps instead of translating one painted page. `Space` + drag uses the same path; ordinary click interactions remain available to PDF links.
- Add regression tests for top-row preservation, spread top-edge anchoring and hand-drag direction. This snapshot is source-reviewed but not Cargo/build-verified in the packaging environment; use the Windows checklist before treating it as verified.

## 0.2.3 — M1.1 pinch/scroll isolation

- Handle pointer zoom before the keyboard-focus early return, so a focused Search/Go To field does not disable pinch zoom over the PDF. Consume egui's smoothed scroll delta on frames where `zoom_delta` represents a pinch or Ctrl+wheel zoom gesture, preventing the same gesture from also moving the document.
- Remove the unused `SearchHit::occurrence` counter; each match remains an independent hit in the result vector, so search highlighting and next/previous navigation are unchanged.
- Mark the remaining page-indicator stroke width as `f32`, removing the final float-literal fallback warning reported by the user.
- Bump the crate version to 0.2.3. Verify with the Windows build commands and test pinch-in/pinch-out in Continuous, Single and Facing layouts.

## 0.2.2 — M1.1 Reader Interaction & Navigation Polish

- Added an explicit Search clear (`×`) action that clears the query, match list, active match and all search highlight overlays; a stale asynchronous search response is invalidated. Erasing the query also clears results. `Esc` clears and closes Search.
- Added independent dismissal for rectangular area selection: its small `×`, `Esc`, clicking outside the selected rectangle, navigating away from its page, and completion of PDFium text extraction clear the overlay.
- Added a selectable Hand Tool on the toolbar and in View, with the `H` shortcut, open/grabbing cursor feedback, left-button drag panning and temporary `Space` + drag panning. A quick Space tap remains page navigation; right-button drag remains supported.
- Reduced horizontal and vertical page gaps to make continuous reading more compact.
- Replaced page numbers painted under individual sheets with a lower-right viewport-fixed page counter that remains screen-aligned during zoom and scrolling.
- Bumped the crate version to 0.2.2. This snapshot still requires the user's Windows `cargo fmt`, `cargo check`, `cargo test`, release build and runtime verification.

## 0.2.1 — M1 Windows build-compatibility patch

- Convert the Save As suggested filename from `OsString` to a lossy UTF-8 `String` accepted by `rfd 0.15`.
- Let Rust infer the Command Palette action array length, avoiding a stale element count.
- Preserve accelerated document scrolling with `egui 0.29.1` by scaling `InputState::smooth_scroll_delta` before the scroll area consumes it; `Alt` retains the stronger acceleration.
- Handle `PdfDestination::page_index()` as a fallible result for both outline bookmarks and internal links.
- Mark the remaining `Stroke::new` widths as `f32` to remove future-incompatibility warnings.
- These changes address the diagnostics reported against this snapshot; run `cargo fmt --all`, `cargo check`, `cargo test`, and `cargo build --release` on Windows to verify the resulting build.

## 0.2.1-dev — M1 Essential Reader continuation

- Expanded document opening to multiple paths, drag-and-drop, tabs, recent files and session restore.
- Added Single, Facing, Book, Continuous, Manga and Facing step-one-page modes.
- Added page history, Go To, Fit Height, right-drag pan and accelerated scroll input.
- Added search options, per-occurrence highlights, outline, thumbnails, favorites and hyperlinks.
- Added area-based copy, document properties, Save As copy, Print dispatch, Reload and New Window.
- Added reader-oriented keyboard shortcuts and Command Palette actions.
- Added a Files sidebar that lists document-level embedded PDF attachments and exports one or all attachments on the PDFium worker, avoiding filename collisions.
- Added a Signatures sidebar that displays PDFium signature metadata (reason, signing date and payload size) while clearly stating that cryptographic validity has not been checked.
- Added full-document UTF-8 text export to `.txt` through the PDF worker, available from the File menu and Command Palette.
- Added M1 feature matrix and updated roadmap/progress documentation.
- M1 remains in progress; forms, annotations, signature verification, layers, built-in print preview and some advanced SumatraPDF behaviors are not implemented.

## 0.1.1 — Project foundation

- Created the Rust desktop PDF reader foundation.
- Added PDFium worker, basic rendering/navigation, initial bitmap color modes and settings persistence.
- Rebranded the executable and settings namespace to DDpdf / DarkDragon PDF.
## 0.2.0 — M1 reader expansion (work in progress)

- Added Sumatra-style command palette modes for tabs, history, favorites, outline and page navigation.
- Added Book View step-one-page behavior and retained nested PDF outline hierarchy.
- Added per-page Auto-Rotate Wide Pages and aligned hyperlink/search/selection transforms.
- Expanded Document Properties with current page and displayed page dimensions.
- Updated M1 feature matrix and progress notes to describe implemented and partial behavior conservatively.
- M1 is not yet declared complete: forms, annotations, PDF layers, page-level attachments, signature verification, native print UI and full text caret selection remain open.
