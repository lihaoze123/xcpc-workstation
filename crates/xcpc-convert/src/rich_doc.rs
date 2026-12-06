//! Markdown ⇄ the rich editor's document (ProseMirror / NSH `RichNodeJSON`), for the
//! desktop's `RichMarkdownEditor`.
//!
//! Reading is `pulldown-cmark`'s events in the statements' dialect (GFM with math, as
//! [`crate::markdown`] reads them, without super/subscript, which the editor's schema
//! lacks), turned into nodes; the only text we look into ourselves is what the dialect
//! leaves as text: `==highlight==`, a `#tag` (notes), and an image's trailing
//! `{width=…}`. A display formula on lines of its own becomes a `blockMath` block even
//! when no blank line parts it from the paragraph, as the statements write it.
//!
//! Writing is canonical Markdown: `-` bullets, `**`/`*`, fenced code with a fence longer
//! than any backtick run in it, `$…$` / `$$…$$`, pipe tables. Text is escaped where the
//! dialect would read it as markup, so a document read back is the document written.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde_json::{Map, Value, json};

/// How to read Markdown into the editor's document.
#[derive(Debug, Clone, Copy, Default)]
pub struct RichDocOptions {
    /// Inline `#tag`s become `inlineTag` badges (notes).
    pub inline_tags: bool,
}

/// The editor's dialect is the statements' own (`crate::markdown::options`), so it reads a
/// file as the PDF does. Super- and subscripts (`^x^`, `~x~`) have no node in the editor: they
/// stay their source text, delimiters and all, and are written back as they were.
fn options() -> Options {
    crate::markdown::options()
}

// ============================================================================
// Reading
// ============================================================================

/// Reads Markdown into a `doc` node. An empty text is a document of one empty paragraph.
pub fn markdown_to_rich_doc(markdown: &str, opts: RichDocOptions) -> Value {
    let text = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let mut reader = Reader::new(opts);
    let mut events = Parser::new_ext(&text, options())
        .into_offset_iter()
        .peekable();
    while let Some((event, range)) = events.next() {
        // An image's `{width=…}` is the text right after it.
        if matches!(event, Event::End(TagEnd::Image))
            && let Some((Event::Text(next), _)) = events.peek()
            && let Some((width, used)) = image_width_attr(next)
        {
            let rest = next[used..].to_owned();
            events.next();
            reader.end_image(Some(width));
            if !rest.is_empty() {
                reader.text(&rest);
            }
            continue;
        }
        // Text spelled otherwise in the source is literal, no `==` or `#tag` is read in
        // it: an entity (`&amp;`), or an escaped character, which starts the text right
        // after its backslash.
        if let Event::Text(t) = &event {
            if text.get(range.clone()).is_some_and(|src| src != t.as_ref()) {
                reader.literal(t);
                continue;
            }
            if range.start > 0
                && text.as_bytes()[range.start - 1] == b'\\'
                && let Some(first) = t.chars().next()
            {
                let (head, rest) = t.split_at(first.len_utf8());
                reader.literal(head);
                if !rest.is_empty() {
                    reader.text(rest);
                }
                continue;
            }
        }
        reader.event(event);
    }
    let mut content = reader.finish();
    if content.is_empty() {
        content.push(json!({ "type": "paragraph" }));
    }
    json!({ "type": "doc", "content": content })
}

/// A node being built: its type, attributes and children.
struct Frame {
    ty: &'static str,
    attrs: Map<String, Value>,
    content: Vec<Value>,
    /// Holds inline content (a paragraph, heading or table cell's paragraph).
    inline: bool,
    /// A paragraph the reader opened itself (a tight list item's text).
    implicit: bool,
    /// A list item's task marker.
    task: Option<bool>,
}

impl Frame {
    fn new(ty: &'static str) -> Self {
        Frame {
            ty,
            attrs: Map::new(),
            content: Vec::new(),
            inline: false,
            implicit: false,
            task: None,
        }
    }

    fn inline(ty: &'static str) -> Self {
        Frame {
            inline: true,
            ..Frame::new(ty)
        }
    }
}

/// A leaf whose text is gathered until it ends.
enum Capture {
    Code {
        language: String,
        text: String,
    },
    Image {
        src: String,
        title: String,
        alt: String,
    },
}

struct Reader {
    opts: RichDocOptions,
    stack: Vec<Frame>,
    marks: Vec<Value>,
    capture: Option<Capture>,
    /// Column alignments of the tables open, innermost last, and the cell index.
    tables: Vec<(Vec<Alignment>, usize)>,
}

impl Reader {
    fn new(opts: RichDocOptions) -> Self {
        Reader {
            opts,
            stack: vec![Frame::new("doc")],
            marks: Vec::new(),
            capture: None,
            tables: Vec::new(),
        }
    }

    fn finish(mut self) -> Vec<Value> {
        while self.stack.len() > 1 {
            self.close();
        }
        self.stack.pop().map(|f| f.content).unwrap_or_default()
    }

    fn top(&mut self) -> &mut Frame {
        self.stack.last_mut().expect("the doc frame stays")
    }

    fn open(&mut self, frame: Frame) {
        self.close_implicit();
        self.stack.push(frame);
    }

    fn close_implicit(&mut self) {
        if self.stack.last().is_some_and(|f| f.implicit) {
            self.close();
        }
    }

    /// Ends the top frame and puts what it made into its parent.
    fn close(&mut self) {
        let Some(frame) = self.stack.pop() else {
            return;
        };
        let nodes = self.finish_frame(frame);
        self.top().content.extend(nodes);
    }

    fn finish_frame(&self, mut frame: Frame) -> Vec<Value> {
        if frame.inline {
            let inline = finish_inline(frame.content, self.opts);
            if frame.ty == "paragraph"
                && !matches!(
                    self.stack.last().map(|f| f.ty),
                    Some("tableHeader" | "tableCell")
                )
            {
                return split_display_math(inline);
            }
            frame.content = display_to_inline(inline);
        }
        match frame.ty {
            "listItem" => {
                if frame.content.first().and_then(|n| n["type"].as_str()) != Some("paragraph") {
                    frame.content.insert(0, json!({ "type": "paragraph" }));
                }
                let mut item = node("listItem", frame.attrs, frame.content);
                if let Some(checked) = frame.task {
                    item[TASK] = Value::Bool(checked);
                }
                return vec![item];
            }
            "bulletList" | "orderedList" => return vec![finish_list(frame)],
            "tableHeader" | "tableCell" if frame.content.is_empty() => {
                frame.content.push(json!({ "type": "paragraph" }));
            }
            _ => {}
        }
        vec![node(frame.ty, frame.attrs, frame.content)]
    }

    /// Inline content goes into the paragraph it belongs to, opening one in a tight item.
    fn push_inline(&mut self, value: Value) {
        if !self.stack.last().is_some_and(|f| f.inline) {
            let mut frame = Frame::inline("paragraph");
            frame.implicit = true;
            self.stack.push(frame);
        }
        self.top().content.push(value);
    }

    fn text(&mut self, text: &str) {
        match &mut self.capture {
            Some(Capture::Code { text: code, .. }) => code.push_str(text),
            Some(Capture::Image { alt, .. }) => alt.push_str(text),
            None => {
                let value = text_node(text, &self.marks);
                self.push_inline(value);
            }
        }
    }

    fn literal(&mut self, text: &str) {
        if self.capture.is_some() {
            self.text(text);
            return;
        }
        let mut value = text_node(text, &self.marks);
        value[LIT] = Value::Bool(true);
        self.push_inline(value);
    }

    fn end_image(&mut self, width: Option<String>) {
        if let Some(Capture::Image { src, title, alt }) = self.capture.take() {
            let attrs = json!({
                "src": src,
                "alt": non_empty(alt),
                "title": non_empty(title),
                "width": width,
            });
            self.push_inline(json!({ "type": "image", "attrs": attrs }));
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => self.text(&text),
            Event::Code(code) => {
                if let Some(Capture::Image { alt, .. }) = &mut self.capture {
                    alt.push_str(&code);
                } else {
                    let mut marks = self.marks.clone();
                    marks.push(json!({ "type": "code" }));
                    self.push_inline(text_node(&code, &marks));
                }
            }
            Event::InlineMath(tex) => self
                .push_inline(json!({ "type": "inlineMath", "attrs": { "latex": tex.as_ref() } })),
            Event::DisplayMath(tex) => {
                self.push_inline(json!({ "type": DISPLAY, "attrs": { "latex": tex.trim() } }))
            }
            Event::Html(html) => self.text(html.strip_suffix('\n').unwrap_or(&html)),
            Event::InlineHtml(html) => self.text(&html),
            Event::SoftBreak => {
                if self.capture.is_some() {
                    self.text(" ");
                } else {
                    let mut soft = text_node(" ", &self.marks);
                    soft[SOFT] = Value::Bool(true);
                    self.push_inline(soft);
                }
            }
            Event::HardBreak => self.push_inline(json!({ "type": "hardBreak" })),
            Event::Rule => {
                self.close_implicit();
                self.top().content.push(json!({ "type": "horizontalRule" }));
            }
            Event::TaskListMarker(checked) => {
                if let Some(item) = self.stack.iter_mut().rev().find(|f| f.ty == "listItem") {
                    item.task = Some(checked);
                }
            }
            Event::FootnoteReference(label) => self.text(&format!("[^{label}]")),
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => self.open(Frame::inline("paragraph")),
            Tag::Heading { level, .. } => {
                let mut frame = Frame::inline("heading");
                frame.attrs.insert("level".into(), json!(level as u8));
                self.open(frame);
            }
            Tag::BlockQuote(_) => self.open(Frame::new("blockquote")),
            Tag::CodeBlock(kind) => {
                self.close_implicit();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.trim().to_owned(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.capture = Some(Capture::Code {
                    language,
                    text: String::new(),
                });
            }
            Tag::List(start) => {
                let mut frame = Frame::new(if start.is_some() {
                    "orderedList"
                } else {
                    "bulletList"
                });
                if let Some(start) = start {
                    frame.attrs.insert("start".into(), json!(start));
                }
                self.open(frame);
            }
            Tag::Item => self.open(Frame::new("listItem")),
            Tag::Table(aligns) => {
                self.open(Frame::new("table"));
                self.tables.push((aligns, 0));
            }
            Tag::TableHead => {
                self.open(Frame::new("tableRow"));
                self.top().attrs.insert(HEAD.into(), Value::Bool(true));
                self.reset_column();
            }
            Tag::TableRow => {
                self.open(Frame::new("tableRow"));
                self.reset_column();
            }
            Tag::TableCell => {
                let head = self.top().attrs.contains_key(HEAD);
                let align = self.tables.last_mut().map(|(aligns, col)| {
                    let a = aligns.get(*col).copied().unwrap_or(Alignment::None);
                    *col += 1;
                    a
                });
                let mut frame = Frame::new(if head { "tableHeader" } else { "tableCell" });
                frame.attrs.insert(
                    "align".into(),
                    match align.unwrap_or(Alignment::None) {
                        Alignment::Left => json!("left"),
                        Alignment::Center => json!("center"),
                        Alignment::Right => json!("right"),
                        Alignment::None => Value::Null,
                    },
                );
                self.open(frame);
                self.stack.push(Frame::inline("paragraph"));
            }
            Tag::Emphasis => self.marks.push(json!({ "type": "italic" })),
            Tag::Strong => self.marks.push(json!({ "type": "bold" })),
            Tag::Strikethrough => self.marks.push(json!({ "type": "strike" })),
            Tag::Superscript => self.literal("^"),
            Tag::Subscript => self.literal("~"),
            Tag::Link {
                dest_url, title, ..
            } => self.marks.push(json!({
                "type": "link",
                "attrs": { "href": dest_url.as_ref(), "title": non_empty(title.to_string()) },
            })),
            Tag::Image {
                dest_url, title, ..
            } => {
                self.capture = Some(Capture::Image {
                    src: dest_url.to_string(),
                    title: title.to_string(),
                    alt: String::new(),
                });
            }
            // Raw HTML blocks read as their text, in a paragraph of their own.
            Tag::HtmlBlock => self.open(Frame::inline("paragraph")),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::BlockQuote(_) | TagEnd::HtmlBlock => {
                self.close_implicit();
                self.close();
            }
            TagEnd::CodeBlock => {
                if let Some(Capture::Code { language, mut text }) = self.capture.take() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    let content = if text.is_empty() {
                        Vec::new()
                    } else {
                        vec![json!({ "type": "text", "text": text })]
                    };
                    let mut attrs = Map::new();
                    attrs.insert("language".into(), json!(language));
                    self.top().content.push(node("codeBlock", attrs, content));
                }
            }
            TagEnd::List(_) | TagEnd::Item | TagEnd::TableRow | TagEnd::TableHead => {
                self.close_implicit();
                self.close();
            }
            TagEnd::Table => {
                self.close();
                self.tables.pop();
            }
            TagEnd::TableCell => {
                self.close(); // the cell's paragraph
                self.close();
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                self.marks.pop();
            }
            TagEnd::Image => self.end_image(None),
            TagEnd::Superscript => self.literal("^"),
            TagEnd::Subscript => self.literal("~"),
            _ => {}
        }
    }

    fn reset_column(&mut self) {
        if let Some((_, col)) = self.tables.last_mut() {
            *col = 0;
        }
    }
}

/// A display formula inside a paragraph, before it is placed.
const DISPLAY: &str = "__displayMath";
/// Marks a soft line break's space, where a display formula may stand on its own line.
const SOFT: &str = "__soft";
/// Marks a table's header row while it is built.
const HEAD: &str = "__head";
/// Marks text that was escaped in the source, read as it is.
const LIT: &str = "__lit";

fn node(ty: &str, attrs: Map<String, Value>, content: Vec<Value>) -> Value {
    let mut obj = Map::new();
    obj.insert("type".into(), json!(ty));
    let attrs: Map<String, Value> = attrs
        .into_iter()
        .filter(|(k, _)| !k.starts_with("__"))
        .collect();
    if !attrs.is_empty() {
        obj.insert("attrs".into(), Value::Object(attrs));
    }
    if !content.is_empty() {
        obj.insert("content".into(), Value::Array(content));
    }
    Value::Object(obj)
}

fn text_node(text: &str, marks: &[Value]) -> Value {
    if marks.is_empty() {
        json!({ "type": "text", "text": text })
    } else {
        json!({ "type": "text", "text": text, "marks": marks })
    }
}

fn non_empty(s: String) -> Value {
    if s.is_empty() {
        Value::Null
    } else {
        Value::String(s)
    }
}

/// A list: a task list when every item has a task marker. An item of a mixed list keeps
/// its marker as text, so nothing is lost.
fn finish_list(frame: Frame) -> Value {
    let items = frame.content;
    let all_tasks = !items.is_empty() && items.iter().all(|i| i.get(TASK).is_some());
    let items: Vec<Value> = items
        .into_iter()
        .map(|mut item| {
            let task = item.as_object_mut().and_then(|o| o.remove(TASK));
            match (task, all_tasks) {
                (Some(checked), true) => {
                    item["type"] = json!("taskItem");
                    item["attrs"] = json!({ "checked": checked });
                }
                (Some(checked), false) => {
                    let marker = if checked.as_bool() == Some(true) {
                        "[x] "
                    } else {
                        "[ ] "
                    };
                    if let Some(first) = item["content"].get_mut(0) {
                        let content = first["content"].as_array().cloned().unwrap_or_default();
                        let mut with = vec![json!({ "type": "text", "text": marker })];
                        with.extend(content);
                        first["content"] = Value::Array(merge_text(with));
                    }
                }
                _ => {}
            }
            item
        })
        .collect();
    let ty = if all_tasks { "taskList" } else { frame.ty };
    let attrs = if all_tasks { Map::new() } else { frame.attrs };
    node(ty, attrs, items)
}

/// Where a list item's task marker waits for its list to end.
const TASK: &str = "__task";

/// Merged runs, `==highlight==`, `#tag`s: the inline content as the editor holds it.
fn finish_inline(content: Vec<Value>, opts: RichDocOptions) -> Vec<Value> {
    let merged = merge_text(content);
    let mut out = Vec::new();
    for value in merged {
        if is_plain_text(&value) && value.get(LIT).is_none() {
            for piece in split_highlight(value) {
                if opts.inline_tags && !has_mark(&piece, "highlight") {
                    out.extend(split_tags(piece));
                } else {
                    out.push(piece);
                }
            }
        } else {
            out.push(value);
        }
    }
    let out = out
        .into_iter()
        .map(|mut v| {
            if let Some(o) = v.as_object_mut() {
                o.remove(LIT);
            }
            v
        })
        .collect();
    merge_text(out)
}

fn has_mark(value: &Value, ty: &str) -> bool {
    value["marks"]
        .as_array()
        .is_some_and(|m| m.iter().any(|m| m["type"] == ty))
}

/// Text outside code and links, where the dialect left markup for us to read.
fn is_plain_text(value: &Value) -> bool {
    value["type"] == "text" && !has_mark(value, "code") && !has_mark(value, "link")
}

/// Joins neighbouring text runs with the same marks (keeping a soft break's own run).
fn merge_text(content: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for value in content {
        if value["type"] == "text" {
            if value["text"].as_str().is_none_or(str::is_empty) {
                continue;
            }
            if value.get(SOFT).is_none()
                && let Some(last) = out.last_mut()
                && last["type"] == "text"
                && last.get(SOFT).is_none()
                && last.get(LIT) == value.get(LIT)
                && last.get("marks") == value.get("marks")
            {
                let joined = format!(
                    "{}{}",
                    last["text"].as_str().unwrap_or(""),
                    value["text"].as_str().unwrap_or("")
                );
                last["text"] = json!(joined);
                continue;
            }
        }
        out.push(value);
    }
    out
}

/// `==text==` inside a run becomes the `highlight` mark.
fn split_highlight(value: Value) -> Vec<Value> {
    let text = value["text"].as_str().unwrap_or("").to_owned();
    if !text.contains("==") {
        return vec![value];
    }
    let marks: Vec<Value> = value["marks"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(open) = rest.find("==") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("==") else { break };
        let inner = &after[..close];
        if inner.is_empty()
            || inner.starts_with(char::is_whitespace)
            || inner.ends_with(char::is_whitespace)
        {
            out.push(text_node(&rest[..open + 2], &marks));
            rest = after;
            continue;
        }
        out.push(text_node(&rest[..open], &marks));
        let mut hl = marks.clone();
        hl.push(json!({ "type": "highlight" }));
        out.push(text_node(inner, &hl));
        rest = &after[close + 2..];
    }
    out.push(text_node(rest, &marks));
    if let Some(soft) = value.get(SOFT) {
        for v in &mut out {
            v[SOFT] = soft.clone();
        }
    }
    out
}

/// Whether `c` can be part of a tag (`xcpc-storage`'s `extract_note_tags`).
fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '/' | '-')
}

/// Whether a tag can start after `c` (not inside a word, an anchor or an entity).
fn tag_may_follow(c: Option<char>) -> bool {
    c.is_none_or(|c| !(is_tag_char(c) || matches!(c, '#' | '&')))
}

/// `#tag`s inside a run become `inlineTag` badges.
fn split_tags(value: Value) -> Vec<Value> {
    let text = value["text"].as_str().unwrap_or("").to_owned();
    if !text.contains('#') || value.get(SOFT).is_some() {
        return vec![value];
    }
    let marks: Vec<Value> = value["marks"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    let mut plain_from = 0;
    let mut prev: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '#' && tag_may_follow(prev) {
            let start = i + 1;
            let mut end = start;
            while let Some(&(j, d)) = chars.peek() {
                if !is_tag_char(d) {
                    break;
                }
                end = j + d.len_utf8();
                chars.next();
            }
            let tag = text[start..end].trim_end_matches(['/', '-']);
            if !tag.is_empty() && !tag.chars().all(|c| c.is_ascii_digit()) {
                out.push(text_node(&text[plain_from..i], &marks));
                out.push(json!({ "type": "inlineTag", "attrs": { "tag": tag } }));
                plain_from = start + tag.len();
            }
            prev = text[..end].chars().last();
            continue;
        }
        prev = Some(c);
    }
    out.push(text_node(&text[plain_from..], &marks));
    out.into_iter()
        .filter(|v| v["type"] != "text" || v["text"].as_str().is_some_and(|t| !t.is_empty()))
        .collect()
}

/// Splits a paragraph at display formulas standing on lines of their own; one inside a
/// line stays inline.
fn split_display_math(content: Vec<Value>) -> Vec<Value> {
    let standalone = |i: usize| {
        let before = i == 0 || content[i - 1].get(SOFT).is_some();
        let after = i + 1 == content.len() || content[i + 1].get(SOFT).is_some();
        before && after
    };
    let mut blocks = Vec::new();
    let mut run: Vec<Value> = Vec::new();
    let flush = |run: &mut Vec<Value>, blocks: &mut Vec<Value>| {
        // A soft break at either end of the run belonged to the formula's lines.
        while run.first().is_some_and(|v| v.get(SOFT).is_some()) {
            run.remove(0);
        }
        while run.last().is_some_and(|v| v.get(SOFT).is_some()) {
            run.pop();
        }
        if !run.is_empty() {
            blocks.push(node(
                "paragraph",
                Map::new(),
                display_to_inline(std::mem::take(run)),
            ));
        }
        run.clear();
    };
    for (i, value) in content.iter().enumerate() {
        if value["type"] == DISPLAY && standalone(i) {
            flush(&mut run, &mut blocks);
            blocks.push(
                json!({ "type": "blockMath", "attrs": { "latex": value["attrs"]["latex"] } }),
            );
        } else {
            run.push(value.clone());
        }
    }
    flush(&mut run, &mut blocks);
    if blocks.is_empty() {
        blocks.push(json!({ "type": "paragraph" }));
    }
    blocks
}

/// Inline content where a display formula cannot stand apart (a heading, a cell).
fn display_to_inline(content: Vec<Value>) -> Vec<Value> {
    let content = content
        .into_iter()
        .map(|mut v| {
            if v["type"] == DISPLAY {
                v["type"] = json!("inlineMath");
            }
            v
        })
        .collect();
    clean_soft(content)
}

/// Soft breaks' spaces become plain text again.
fn clean_soft(content: Vec<Value>) -> Vec<Value> {
    let content = content
        .into_iter()
        .map(|mut v| {
            if let Some(o) = v.as_object_mut() {
                o.remove(SOFT);
            }
            v
        })
        .collect();
    merge_text(content)
}

/// An image's trailing `{width=…}`: the value and the bytes it takes.
fn image_width_attr(text: &str) -> Option<(String, usize)> {
    let inside = text.strip_prefix('{')?;
    let close = inside.find('}')?;
    let (key, value) = inside[..close].split_once('=')?;
    let value = value.trim();
    if !key.trim().eq_ignore_ascii_case("width") || value.is_empty() || value.contains('\n') {
        return None;
    }
    Some((value.to_owned(), close + 2))
}

// ============================================================================
// Writing
// ============================================================================

/// Writes a `doc` node as canonical Markdown; a document of one empty paragraph is empty.
pub fn rich_doc_to_markdown(doc: &Value) -> String {
    let mut blocks = children(doc);
    // The editor keeps an empty paragraph after a closing block (code, math, a table) so the
    // caret can leave it: it is no text of the document's.
    while let [rest @ .., last] = blocks
        && is_empty_paragraph(last)
    {
        blocks = rest;
    }
    if blocks.is_empty() {
        return String::new();
    }
    write_blocks(blocks)
}

fn children(value: &Value) -> &[Value] {
    value["content"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn is_empty_paragraph(value: &Value) -> bool {
    value["type"] == "paragraph"
        && children(value)
            .iter()
            .all(|c| c["type"] == "text" && c["text"].as_str().is_none_or(str::is_empty))
}

fn write_blocks(blocks: &[Value]) -> String {
    blocks
        .iter()
        .map(write_block)
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn attr_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value["attrs"][key].as_str().unwrap_or("")
}

fn write_block(value: &Value) -> String {
    match value["type"].as_str().unwrap_or("") {
        "paragraph" => escape_block_start(&write_inline(children(value))),
        "heading" => {
            let level = value["attrs"]["level"].as_u64().unwrap_or(1).clamp(1, 6) as usize;
            let inner = write_inline(children(value));
            let hashes = "#".repeat(level);
            if inner.is_empty() {
                hashes
            } else {
                format!("{hashes} {inner}")
            }
        }
        "horizontalRule" => "---".into(),
        "codeBlock" => {
            let code: String = children(value)
                .iter()
                .filter_map(|c| c["text"].as_str())
                .collect();
            let fence = "`".repeat((longest_run(&code, '`') + 1).max(3));
            let language = attr_str(value, "language");
            if code.is_empty() {
                format!("{fence}{language}\n{fence}")
            } else {
                format!("{fence}{language}\n{code}\n{fence}")
            }
        }
        "blockMath" => {
            let latex = attr_str(value, "latex").trim();
            if latex.is_empty() {
                "$$\n$$".into()
            } else {
                format!("$$\n{latex}\n$$")
            }
        }
        "blockquote" => {
            let inner = write_blocks(children(value));
            if inner.is_empty() {
                return ">".into();
            }
            inner
                .lines()
                .map(|l| {
                    if l.is_empty() {
                        ">".to_owned()
                    } else {
                        format!("> {l}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        "bulletList" => write_list(children(value), |_, _| "- ".into()),
        "orderedList" => {
            let start = value["attrs"]["start"].as_u64().unwrap_or(1);
            write_list(children(value), |i, _| format!("{}. ", start + i as u64))
        }
        "taskList" => write_list(children(value), |_, item| {
            if item["attrs"]["checked"].as_bool() == Some(true) {
                "- [x] ".into()
            } else {
                "- [ ] ".into()
            }
        }),
        "table" => write_table(value),
        // A node of an extension the writer does not know: its blocks, or its text.
        _ if !children(value).is_empty() => write_blocks(children(value)),
        _ => value["text"].as_str().unwrap_or("").to_owned(),
    }
}

fn longest_run(text: &str, c: char) -> usize {
    let (mut best, mut run) = (0, 0);
    for ch in text.chars() {
        if ch == c {
            run += 1;
            best = best.max(run);
        } else {
            run = 0;
        }
    }
    best
}

fn is_list(value: &Value) -> bool {
    matches!(
        value["type"].as_str(),
        Some("bulletList" | "orderedList" | "taskList")
    )
}

fn write_list(items: &[Value], marker: impl Fn(usize, &Value) -> String) -> String {
    // Loose when an item holds more than its paragraph and nested lists.
    let loose = items
        .iter()
        .any(|item| children(item).iter().skip(1).any(|c| !is_list(c)));
    let rendered: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let marker = marker(i, item);
            let indent = " ".repeat(marker.len());
            let kids = children(item);
            if kids.is_empty() {
                return marker.trim_end().to_owned();
            }
            let mut out = String::new();
            for (k, child) in kids.iter().enumerate() {
                let text = write_block(child);
                let indented = |lines: std::str::Lines| {
                    lines
                        .map(|l| {
                            if l.is_empty() {
                                String::new()
                            } else {
                                format!("{indent}{l}")
                            }
                        })
                        .collect::<Vec<_>>()
                };
                if k == 0 {
                    let mut lines = text.lines();
                    let first = lines.next().unwrap_or("");
                    out.push_str(&if first.is_empty() {
                        marker.trim_end().to_owned()
                    } else {
                        format!("{marker}{first}")
                    });
                    for l in indented(lines) {
                        out.push('\n');
                        out.push_str(&l);
                    }
                } else {
                    // An ordered list starting past 1 cannot interrupt the item's paragraph:
                    // a blank line keeps it a list.
                    let interrupts = is_list(child)
                        && !(child["type"] == "orderedList"
                            && child["attrs"]["start"].as_u64().is_some_and(|n| n != 1));
                    out.push_str(if interrupts { "\n" } else { "\n\n" });
                    out.push_str(&indented(text.lines()).join("\n"));
                }
            }
            out
        })
        .collect();
    rendered.join(if loose { "\n\n" } else { "\n" })
}

fn write_table(table: &Value) -> String {
    let rows = children(table);
    let Some(header) = rows.first() else {
        return String::new();
    };
    let cols = children(header).len();
    if cols == 0 {
        return String::new();
    }
    let row = |r: &Value| {
        let cells = children(r);
        let texts: Vec<String> = (0..cols)
            .map(|i| {
                cells
                    .get(i)
                    .map(|c| {
                        children(c)
                            .iter()
                            .map(|b| write_block(b).replace('\n', " "))
                            .collect::<Vec<_>>()
                            .join(" ")
                            .trim()
                            .to_owned()
                    })
                    .unwrap_or_default()
            })
            // GFM reads `\|` as a pipe in every span of a cell, math and code included.
            .map(|t| t.replace('|', "\\|"))
            .collect();
        format!("| {} |", texts.join(" | "))
    };
    let delims: Vec<&str> = children(header)
        .iter()
        .map(|c| match c["attrs"]["align"].as_str() {
            Some("left") => ":---",
            Some("center") => ":---:",
            Some("right") => "---:",
            _ => "---",
        })
        .collect();
    let mut out = vec![row(header), format!("| {} |", delims.join(" | "))];
    out.extend(rows[1..].iter().map(row));
    out.join("\n")
}

/// Mark delimiters, outermost first.
fn mark_rank(ty: &str) -> u8 {
    match ty {
        "link" => 1,
        "strike" => 2,
        "highlight" => 3,
        "bold" => 4,
        "italic" => 5,
        "code" => 6,
        _ => 50,
    }
}

fn sorted_marks(value: &Value) -> Vec<Value> {
    let mut marks: Vec<Value> = value["marks"].as_array().cloned().unwrap_or_default();
    marks.sort_by_key(|m| mark_rank(m["type"].as_str().unwrap_or("")));
    marks
}

fn same_mark(a: &Value, b: &Value) -> bool {
    a["type"] == b["type"]
        && a.get("attrs").filter(|v| !v.is_null()) == b.get("attrs").filter(|v| !v.is_null())
}

fn mark_open(mark: &Value) -> &'static str {
    match mark["type"].as_str() {
        Some("bold") => "**",
        Some("italic") => "*",
        Some("strike") => "~~",
        Some("highlight") => "==",
        Some("link") => "[",
        _ => "",
    }
}

fn mark_close(mark: &Value) -> String {
    match mark["type"].as_str() {
        Some("link") => {
            let href = mark["attrs"]["href"].as_str().unwrap_or("");
            format!(
                "]({}{})",
                destination(href),
                title_part(&mark["attrs"]["title"])
            )
        }
        _ => mark_open(mark).to_owned(),
    }
}

fn destination(url: &str) -> String {
    if url.contains([' ', '(', ')']) {
        format!("<{url}>")
    } else {
        url.to_owned()
    }
}

fn title_part(title: &Value) -> String {
    match title.as_str() {
        Some(t) if !t.is_empty() => {
            format!(" \"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
        }
        _ => String::new(),
    }
}

fn inline_code(code: &str) -> String {
    let delim = "`".repeat(longest_run(code, '`') + 1);
    let pad = code.starts_with('`')
        || code.ends_with('`')
        || (code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty());
    if pad {
        format!("{delim} {code} {delim}")
    } else {
        format!("{delim}{code}{delim}")
    }
}

/// Escapes what the dialect would read as markup inside a run of text.
fn escape_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i + 1).copied();
        let escape = match c {
            '\\' | '`' | '*' | '[' | ']' => true,
            // `~~` reads as a strike; one `~` is text, or a subscript's delimiter (`~x~`), which
            // stays as it was.
            '~' => next == Some('~') || prev == Some('~'),
            // Inside a word `_` is text; at a word's edge it can open emphasis.
            '_' => {
                !(prev.is_some_and(char::is_alphanumeric)
                    && next.is_some_and(char::is_alphanumeric))
            }
            // `$` pairs read as math, `$$` as display math.
            '$' => true,
            // `<` is left as it is: raw HTML reads as text and is written back as it was.
            // `==` reads as a highlight; one `=` is text.
            '=' => next == Some('=') || prev == Some('='),
            // `&name;` reads as an entity.
            '&' => {
                let rest: String = chars[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == '#')
                    .collect();
                !rest.is_empty() && chars.get(i + 1 + rest.chars().count()) == Some(&';')
            }
            _ => false,
        };
        if escape {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Escapes a paragraph's first characters where they would start another block.
fn escape_block_start(text: &str) -> String {
    let trimmed = text.trim_start_matches(' ');
    let lead = &text[..text.len() - trimmed.len()];
    let needs = trimmed.starts_with('#')
        || trimmed.starts_with('>')
        || ["- ", "+ ", "-\t", "+\t"]
            .iter()
            .any(|p| trimmed.starts_with(p))
        || trimmed == "-"
        || trimmed == "+"
        || is_thematic_break(trimmed)
        || ordered_marker_len(trimmed).is_some();
    if !needs {
        return text.to_owned();
    }
    if let Some(n) = ordered_marker_len(trimmed) {
        // `1.` → `1\.`: the escape goes before the delimiter.
        return format!("{lead}{}\\{}", &trimmed[..n - 1], &trimmed[n - 1..]);
    }
    format!("{lead}\\{trimmed}")
}

fn is_thematic_break(line: &str) -> bool {
    let c = match line.chars().next() {
        Some(c @ ('-' | '_' | '=')) => c,
        _ => return false,
    };
    line.chars().all(|d| d == c || d == ' ') && line.chars().filter(|&d| d == c).count() >= 3
}

/// The length of a leading `12.` / `12)` list marker followed by a space or the end.
fn ordered_marker_len(text: &str) -> Option<usize> {
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let rest = &text[digits..];
    let delim = rest.chars().next().filter(|c| matches!(c, '.' | ')'))?;
    let after = &rest[delim.len_utf8()..];
    (after.is_empty() || after.starts_with([' ', '\t'])).then_some(digits + 1)
}

/// Writes inline content: marks opened and closed around runs, whitespace moved outside
/// delimiters, leaves (math, tags, breaks, images) after closing what is open.
fn write_inline(nodes: &[Value]) -> String {
    let mut out = String::new();
    let mut active: Vec<Value> = Vec::new();
    let close_to = |out: &mut String, active: &mut Vec<Value>, len: usize| {
        while active.len() > len {
            if let Some(m) = active.pop() {
                out.push_str(&mark_close(&m));
            }
        }
    };
    for (idx, value) in nodes.iter().enumerate() {
        if value["type"] == "text" {
            let text = value["text"].as_str().unwrap_or("");
            if text.is_empty() {
                continue;
            }
            let marks = sorted_marks(value);
            let code = marks.iter().any(|m| m["type"] == "code");
            let outer: Vec<Value> = marks.into_iter().filter(|m| m["type"] != "code").collect();
            let shared = active
                .iter()
                .zip(&outer)
                .take_while(|(a, b)| same_mark(a, b))
                .count();
            close_to(&mut out, &mut active, shared);
            if code {
                for m in &outer[shared..] {
                    out.push_str(mark_open(m));
                    active.push(m.clone());
                }
                out.push_str(&inline_code(text));
                continue;
            }
            let next_outer: Vec<Value> = nodes
                .get(idx + 1)
                .filter(|n| {
                    n["type"] == "text" && n["text"].as_str().is_some_and(|t| !t.is_empty())
                })
                .map(|n| {
                    sorted_marks(n)
                        .into_iter()
                        .filter(|m| m["type"] != "code")
                        .collect()
                })
                .unwrap_or_default();
            let next_shared = outer
                .iter()
                .zip(&next_outer)
                .take_while(|(a, b)| same_mark(a, b))
                .count();
            let opening = outer.len() > shared;
            let closing = outer.len() > next_shared;
            let lead_len = if opening {
                text.len() - text.trim_start_matches([' ', '\t']).len()
            } else {
                0
            };
            let trail_len = if closing {
                text.len() - text.trim_end_matches([' ', '\t']).len()
            } else {
                0
            };
            if opening && lead_len + trail_len >= text.len() {
                // Whitespace alone: outside the marks it would open.
                out.push_str(text);
                continue;
            }
            out.push_str(&text[..lead_len]);
            for m in &outer[shared..] {
                out.push_str(mark_open(m));
                active.push(m.clone());
            }
            out.push_str(&escape_text(&text[lead_len..text.len() - trail_len]));
            if trail_len > 0 {
                close_to(&mut out, &mut active, next_shared);
                out.push_str(&text[text.len() - trail_len..]);
            }
            continue;
        }
        close_to(&mut out, &mut active, 0);
        match value["type"].as_str() {
            Some("inlineMath") => {
                out.push('$');
                out.push_str(attr_str(value, "latex"));
                out.push('$');
            }
            Some("inlineTag") => {
                let tag = attr_str(value, "tag").trim();
                if !tag.is_empty() {
                    out.push('#');
                    out.push_str(tag);
                }
            }
            Some("hardBreak") => out.push_str("\\\n"),
            Some("image") => {
                let alt = attr_str(value, "alt");
                let src = attr_str(value, "src");
                out.push_str(&format!(
                    "![{}]({}{})",
                    escape_text(alt),
                    destination(src),
                    title_part(&value["attrs"]["title"])
                ));
                let width = attr_str(value, "width").trim();
                if !width.is_empty() {
                    out.push_str(&format!("{{width={width}}}"));
                }
            }
            _ => {}
        }
    }
    close_to(&mut out, &mut active, 0);
    out
}

#[cfg(test)]
mod tests;
