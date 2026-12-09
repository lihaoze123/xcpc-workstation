use scraper::{ElementRef, Html, Node};
use url::Url;

use crate::model::ContentFormat;
use crate::security::resolve_and_validate_external_url;

pub const SUMMARY_MAX_CHARS: usize = 180;

/// Sanitize raw feed/plugin content into safe normalized Markdown according to spec §6.
pub fn sanitize_content(raw: &str, format: ContentFormat, base_url: Option<&Url>) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    match format {
        ContentFormat::Text => sanitize_plain_text(trimmed),
        ContentFormat::Markdown => sanitize_markdown(trimmed, base_url),
        ContentFormat::Html => html_to_markdown(trimmed, base_url),
    }
}

/// Generate a plain-text summary (<= 180 chars) from an explicit summary or fallback to `content_md`.
pub fn build_summary(
    explicit_summary: Option<&str>,
    content_md: &str,
    base_url: Option<&Url>,
) -> String {
    if let Some(raw) = explicit_summary.map(str::trim).filter(|s| !s.is_empty()) {
        // Explicit summary in RSS/Atom may contain HTML tags
        let cleaned = if raw.contains('<') && raw.contains('>') {
            let md = html_to_markdown(raw, base_url);
            markdown_to_plain_text(&md)
        } else {
            markdown_to_plain_text(raw)
        };
        if !cleaned.is_empty() {
            return truncate_chars(&cleaned, SUMMARY_MAX_CHARS);
        }
    }

    let plain = markdown_to_plain_text(content_md);
    truncate_chars(&plain, SUMMARY_MAX_CHARS)
}

fn sanitize_plain_text(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut out = String::with_capacity(normalized.len() + lines.len() * 2);
    for (i, line) in lines.iter().enumerate() {
        let escaped = escape_markdown_text(line);
        let trimmed = escaped.trim_end();
        out.push_str(trimmed);
        let next_non_empty = lines.get(i + 1).is_some_and(|next| !next.trim().is_empty());
        if !trimmed.is_empty() && next_non_empty {
            out.push_str("  ");
        }
        out.push('\n');
    }
    collapse_blank_lines(&out)
}

fn sanitize_markdown(md: &str, base_url: Option<&Url>) -> String {
    let normalized = md.replace("\r\n", "\n").replace('\r', "\n");

    // 1. Strip dangerous inline HTML blocks (<script>, <style>, <iframe>, <object>, <embed>, <svg>, <form>, etc.)
    let stripped_blocks = strip_dangerous_html_blocks(&normalized);

    // 2. Strip remaining raw HTML tags (keeping fenced code blocks intact)
    let mut out_lines = Vec::new();
    let mut in_fence = false;
    let mut fence_marker = "";

    for line in stripped_blocks.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = if trimmed.starts_with("```") {
                "```"
            } else {
                "~~~"
            };
            if !in_fence {
                in_fence = true;
                fence_marker = marker;
            } else if trimmed.starts_with(fence_marker) {
                in_fence = false;
                fence_marker = "";
            }
            out_lines.push(line.to_string());
            continue;
        }

        if in_fence {
            out_lines.push(line.to_string());
            continue;
        }

        let line_no_html = strip_inline_html_tags(line);
        let line_safe_links = sanitize_markdown_links_and_images(&line_no_html, base_url);
        let line_no_empty_code = strip_empty_inline_code(&line_safe_links);
        out_lines.push(line_no_empty_code);
    }

    collapse_blank_lines(&out_lines.join("\n"))
}

fn strip_dangerous_html_blocks(input: &str) -> String {
    let mut s = input.to_string();
    for tag in [
        "script", "style", "noscript", "iframe", "object", "embed", "svg", "form", "textarea",
    ] {
        loop {
            let lower = s.to_ascii_lowercase();
            let open_pat = format!("<{tag}");
            let Some(start) = lower.find(&open_pat) else {
                break;
            };
            // Ensure tag boundary
            let after_name = lower.as_bytes().get(start + open_pat.len()).copied();
            if !matches!(after_name, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
                break;
            }

            // Preserve <script type="math/tex">...</script>
            if tag == "script"
                && let Some(tag_close) = lower[start..].find('>')
            {
                let header = &lower[start..start + tag_close];
                if header.contains("math/tex")
                    && let Some(end_rel) = lower[start + tag_close + 1..].find("</script>")
                {
                    let math_body =
                        s[start + tag_close + 1..start + tag_close + 1 + end_rel].trim();
                    let is_display = header.contains("mode=display");
                    let replacement = if is_display {
                        format!("\n\n$$\n{math_body}\n$$\n\n")
                    } else {
                        format!("${math_body}$")
                    };
                    let total_end = start + tag_close + 1 + end_rel + "</script>".len();
                    s.replace_range(start..total_end, &replacement);
                    continue;
                }
            }

            let close_pat = format!("</{tag}>");
            if let Some(end_rel) = lower[start..].find(&close_pat) {
                s.replace_range(start..start + end_rel + close_pat.len(), "");
            } else if let Some(gt_rel) = lower[start..].find('>') {
                s.replace_range(start..start + gt_rel + 1, "");
            } else {
                s.truncate(start);
                break;
            }
        }
    }
    s
}

/// Returns `(tick_count, end_byte_exclusive)` when `s[start..]` opens a closed CommonMark inline
/// code span on the same line, or `None` when the backticks are unmatched.
fn find_inline_code_span_end(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut open_end = start;
    while open_end < bytes.len() && bytes[open_end] == b'`' {
        open_end += 1;
    }
    let tick_len = open_end - start;
    if tick_len == 0 {
        return None;
    }
    let mut i = open_end;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run_start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            if i - run_start == tick_len {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Formats `code_text` as a CommonMark inline code span whose backtick fence is strictly longer
/// than any backtick run inside `code_text`.
fn format_inline_code(code_text: &str) -> String {
    let normalized = code_text.replace(['\r', '\n'], " ");
    if normalized.trim().is_empty() {
        return String::new();
    }
    let mut max_run = 0usize;
    let mut cur_run = 0usize;
    for b in normalized.bytes() {
        if b == b'`' {
            cur_run += 1;
            if cur_run > max_run {
                max_run = cur_run;
            }
        } else {
            cur_run = 0;
        }
    }
    let ticks = "`".repeat(max_run + 1);
    let needs_pad = normalized.starts_with('`')
        || normalized.ends_with('`')
        || (normalized.starts_with(' ')
            && normalized.ends_with(' ')
            && !normalized.bytes().all(|b| b == b' '));
    let mut out = String::with_capacity(normalized.len() + ticks.len() * 2 + 2);
    out.push_str(&ticks);
    if needs_pad {
        out.push(' ');
        out.push_str(&normalized);
        out.push(' ');
    } else {
        out.push_str(&normalized);
    }
    out.push_str(&ticks);
    out
}

/// Chinese punctuation marks that should collapse to a single mark when dropping an empty
/// inline-code span leaves two identical marks adjacent (e.g. `编译器、``、预编译头` → `编译器、预编译头`).
/// Intentionally excludes `…` and `—` so ellipses (`……`) and em-dashes (`——`) are never altered.
fn is_collapsible_cjk_punct(ch: char) -> bool {
    matches!(ch, '、' | '，' | '；' | '：' | '。')
}

/// Drops empty or whitespace-only CommonMark inline code spans (e.g. `` ` ` ``, `` ``   `` ``)
/// as well as unmatched bare double-backtick artifacts (` `` `) left by stripped empty `<code>`,
/// collapsing any adjacent duplicate Chinese punctuation exposed by the removal (B33/B39).
fn strip_empty_inline_code(line: &str) -> String {
    if !line.contains('`') {
        return line.to_string();
    }
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut open_end = i;
            while open_end < bytes.len() && bytes[open_end] == b'`' {
                open_end += 1;
            }
            let tick_len = open_end - i;
            if let Some(span_end) = find_inline_code_span_end(line, i) {
                let inner = &line[open_end..span_end - tick_len];
                if !inner.trim().is_empty() {
                    out.push_str(&line[i..span_end]);
                    i = span_end;
                } else {
                    i = span_end;
                    if let (Some(prev), Some(next)) = (out.chars().last(), line[i..].chars().next())
                        && prev == next
                        && is_collapsible_cjk_punct(prev)
                    {
                        i += next.len_utf8();
                    }
                }
                continue;
            }
            // Bare unmatched ` `` ` is an empty inline-code artifact (not a valid CommonMark span).
            if tick_len == 2 {
                i = open_end;
                if let (Some(prev), Some(next)) = (out.chars().last(), line[i..].chars().next())
                    && prev == next
                    && is_collapsible_cjk_punct(prev)
                {
                    i += next.len_utf8();
                }
                continue;
            }
            out.push_str(&line[i..open_end]);
            i = open_end;
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_inline_html_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch == '`' {
            if let Some(span_end) = find_inline_code_span_end(line, idx) {
                out.push_str(&line[idx..span_end]);
                while let Some(&(next_idx, _)) = chars.peek() {
                    if next_idx < span_end {
                        chars.next();
                    } else {
                        break;
                    }
                }
                continue;
            }
            out.push(ch);
            continue;
        }
        if ch == '<' {
            let rest = &line[idx + 1..];
            // Only strip if it looks like an HTML tag (<tag ...> or </tag>)
            let first_ok = rest
                .chars()
                .next()
                .map(|c| c.is_ascii_alphabetic() || c == '/' || c == '!')
                .unwrap_or(false);
            if first_ok && let Some(close_rel) = rest.find('>') {
                let tag_inner = &rest[..close_rel];
                // Preserve autolinks <https://...> / <http://...>
                let lower_inner = tag_inner.to_ascii_lowercase();
                if lower_inner.starts_with("http://") || lower_inner.starts_with("https://") {
                    out.push('<');
                    continue;
                }
                // Advance past '>'
                let target_end = idx + 1 + close_rel;
                while let Some(&(next_idx, _)) = chars.peek() {
                    if next_idx <= target_end {
                        chars.next();
                    } else {
                        break;
                    }
                }
                continue;
            }
        }
        out.push(ch);
    }
    out
}

fn sanitize_markdown_links_and_images(line: &str, base_url: Option<&Url>) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'`'
            && let Some(span_end) = find_inline_code_span_end(line, i)
        {
            out.push_str(&line[i..span_end]);
            i = span_end;
            continue;
        }
        let is_img = bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[');
        let is_link = bytes[i] == b'[';

        if is_img || is_link {
            let bracket_start = if is_img { i + 1 } else { i };
            if let Some(close_bracket_rel) = line[bracket_start + 1..].find(']') {
                let close_bracket = bracket_start + 1 + close_bracket_rel;
                if bytes.get(close_bracket + 1) == Some(&b'(')
                    && let Some(close_paren_rel) = find_matching_paren(&line[close_bracket + 2..])
                {
                    let close_paren = close_bracket + 2 + close_paren_rel;
                    let label = &line[bracket_start + 1..close_bracket];
                    let raw_dest = line[close_bracket + 2..close_paren]
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(['<', '>']);

                    if is_img {
                        if let Some(valid_url) =
                            resolve_and_validate_external_url(raw_dest, base_url)
                        {
                            out.push_str(&format_image_markdown(label, &valid_url));
                        }
                    } else if let Some(valid_url) =
                        resolve_and_validate_external_url(raw_dest, base_url)
                    {
                        out.push('[');
                        out.push_str(label);
                        out.push_str("](");
                        out.push_str(&valid_url);
                        out.push(')');
                    } else {
                        // Disallowed scheme (javascript:, data:, etc.) -> keep plain text only
                        out.push_str(label);
                    }

                    i = close_paren + 1;
                    continue;
                }
            }
        }

        // Advance one UTF-8 char
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    return Some(idx);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// Convert HTML fragment to sanitized Markdown using `scraper` DOM whitelist.
pub fn html_to_markdown(html: &str, base_url: Option<&Url>) -> String {
    let fragment = Html::parse_fragment(html);
    let mut ctx = RenderCtx {
        base_url,
        out: String::with_capacity(html.len() / 2 + 64),
        list_stack: Vec::new(),
        in_pre: false,
        in_item: false,
        dropped_empty_code: false,
    };

    ctx.walk_children(fragment.root_element());

    collapse_blank_lines(&ctx.out)
}

#[derive(Debug, Clone, Copy)]
enum ListKind {
    Unordered,
    Ordered(usize),
}

struct RenderCtx<'a> {
    base_url: Option<&'a Url>,
    out: String,
    list_stack: Vec<ListKind>,
    in_pre: bool,
    /// Rendering a list item's content: a list there is nested (tight, no blank line before).
    in_item: bool,
    /// Set when an empty/whitespace-only inline `<code>` element was dropped, so a duplicate
    /// Chinese punctuation mark immediately following it collapses into one (B39).
    dropped_empty_code: bool,
}

impl<'a> RenderCtx<'a> {
    fn ensure_blank_line(&mut self) {
        let trimmed_end = self.out.trim_end_matches([' ', '\t']);
        let trailing_newlines = trimmed_end
            .bytes()
            .rev()
            .take_while(|&b| b == b'\n')
            .count();
        if trimmed_end.is_empty() {
            self.out.clear();
            return;
        }
        if trailing_newlines == 0 {
            self.out.push_str("\n\n");
        } else if trailing_newlines == 1 {
            self.out.push('\n');
        }
    }

    /// A formula as Markdown math: `$…$` inline, a `$$` block when `display`.
    fn push_math(&mut self, tex: &str, display: bool) {
        let tex = tex.trim();
        if tex.is_empty() {
            return;
        }
        if display {
            self.ensure_blank_line();
            self.out.push_str("$$\n");
            self.out.push_str(tex);
            self.out.push_str("\n$$");
            self.ensure_blank_line();
        } else {
            self.out.push('$');
            self.out.push_str(&collapse_inline_whitespace(tex));
            self.out.push('$');
        }
    }

    fn ensure_newline(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn walk_children(&mut self, el: ElementRef<'_>) {
        for child in el.children() {
            match child.value() {
                Node::Text(text) => {
                    if self.in_pre {
                        self.out.push_str(&text.text);
                    } else {
                        let collapsed = collapse_inline_whitespace(&text.text);
                        if !collapsed.is_empty() {
                            let mut slice = collapsed.as_str();
                            if self.dropped_empty_code {
                                self.dropped_empty_code = false;
                                if let (Some(prev), Some(next)) =
                                    (self.out.chars().last(), slice.chars().next())
                                    && prev == next
                                    && is_collapsible_cjk_punct(prev)
                                {
                                    slice = &slice[next.len_utf8()..];
                                }
                            }
                            // Avoid leading space right after newline
                            if (self.out.is_empty()
                                || self.out.ends_with('\n')
                                || self.out.ends_with(' '))
                                && slice.starts_with(' ')
                            {
                                self.out.push_str(slice.trim_start_matches(' '));
                            } else {
                                self.out.push_str(slice);
                            }
                        }
                    }
                }
                Node::Element(_) => {
                    if let Some(child_el) = ElementRef::wrap(child) {
                        self.walk_element(child_el);
                    }
                }
                _ => {}
            }
        }
    }

    fn walk_element(&mut self, el: ElementRef<'_>) {
        let tag = el.value().name().to_ascii_lowercase();

        // Dropped elements (§6)
        match tag.as_str() {
            "script" => {
                if let Some(ty) = el.value().attr("type")
                    && ty.to_ascii_lowercase().starts_with("math/tex")
                {
                    let math = el.text().collect::<String>();
                    self.push_math(&math, ty.to_ascii_lowercase().contains("mode=display"));
                }
                return;
            }
            "style" | "noscript" | "iframe" | "object" | "embed" | "svg" | "form" | "input"
            | "button" | "textarea" | "select" | "option" | "canvas" | "audio" | "video"
            | "head" | "meta" | "link" | "title" => return,
            _ => {}
        }

        // Formulas typeset in the page (KaTeX, MathML, Zhihu): their TeX source, not the glyphs.
        if let Some((tex, display)) = formula_source(el) {
            self.push_math(&tex, display);
            return;
        }
        if has_class(el, "katex-html") {
            return;
        }

        match tag.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = tag.as_bytes()[1].saturating_sub(b'0') as usize;
                let inner = self.render_inline_children(el);
                let inner = inner.trim();
                if !inner.is_empty() {
                    self.ensure_blank_line();
                    for _ in 0..level.clamp(1, 6) {
                        self.out.push('#');
                    }
                    self.out.push(' ');
                    self.out.push_str(inner);
                    self.ensure_blank_line();
                }
            }
            "p" => {
                self.ensure_blank_line();
                self.walk_children(el);
                self.ensure_blank_line();
            }
            "div" | "section" | "article" | "main" | "header" | "footer" | "figure"
            | "figcaption" => {
                self.ensure_blank_line();
                self.walk_children(el);
                self.ensure_blank_line();
            }
            "br" => {
                self.out.push_str("  \n");
            }
            "hr" => {
                self.ensure_blank_line();
                self.out.push_str("---");
                self.ensure_blank_line();
            }
            "strong" | "b" => {
                let inner = self.render_inline_children(el);
                let inner = inner.trim();
                if !inner.is_empty() {
                    self.out.push_str("**");
                    self.out.push_str(inner);
                    self.out.push_str("**");
                }
            }
            "em" | "i" => {
                let inner = self.render_inline_children(el);
                let inner = inner.trim();
                if !inner.is_empty() {
                    self.out.push('*');
                    self.out.push_str(inner);
                    self.out.push('*');
                }
            }
            "code" => {
                if self.in_pre {
                    self.walk_children(el);
                } else {
                    let code_text = el.text().collect::<String>();
                    let formatted = format_inline_code(&code_text);
                    if formatted.is_empty() {
                        self.dropped_empty_code = true;
                    } else {
                        self.dropped_empty_code = false;
                        self.out.push_str(&formatted);
                    }
                }
            }
            "pre" => {
                let lang = detect_code_language(el);
                let mut code_text = String::new();
                let prev_pre = self.in_pre;
                self.in_pre = true;
                collect_pre_text(el, &mut code_text);
                self.in_pre = prev_pre;
                let code_trimmed = code_text.trim_matches('\n');
                if !code_trimmed.is_empty() {
                    self.ensure_blank_line();
                    let fence = if code_trimmed.contains("```") {
                        "~~~~"
                    } else {
                        "```"
                    };
                    self.out.push_str(fence);
                    if let Some(l) = lang {
                        self.out.push_str(&l);
                    }
                    self.out.push('\n');
                    self.out.push_str(code_trimmed);
                    self.out.push('\n');
                    self.out.push_str(fence);
                    self.ensure_blank_line();
                }
            }
            "blockquote" => {
                let mut sub = RenderCtx {
                    base_url: self.base_url,
                    out: String::new(),
                    list_stack: Vec::new(),
                    in_pre: false,
                    in_item: false,
                    dropped_empty_code: false,
                };
                sub.walk_children(el);
                let body = collapse_blank_lines(&sub.out);
                if !body.is_empty() {
                    self.ensure_blank_line();
                    for line in body.lines() {
                        if line.trim().is_empty() {
                            self.out.push_str(">\n");
                        } else {
                            self.out.push_str("> ");
                            self.out.push_str(line);
                            self.out.push('\n');
                        }
                    }
                    self.ensure_blank_line();
                }
            }
            "ul" | "ol" => {
                let nested = !self.list_stack.is_empty() || self.in_item;
                if nested {
                    self.ensure_newline();
                } else {
                    self.ensure_blank_line();
                }
                self.list_stack.push(if tag == "ul" {
                    ListKind::Unordered
                } else {
                    ListKind::Ordered(1)
                });
                self.walk_children(el);
                self.list_stack.pop();
                if !nested {
                    self.ensure_blank_line();
                }
            }
            "li" => {
                let marker = match self.list_stack.last_mut() {
                    Some(ListKind::Ordered(idx)) => {
                        let m = format!("{idx}. ");
                        *idx += 1;
                        m
                    }
                    _ => "- ".to_string(),
                };
                // The item's content on its own, then indented under its marker so nested
                // lists and later paragraphs stay inside the item (9A N-8).
                let mut sub = RenderCtx {
                    base_url: self.base_url,
                    out: String::new(),
                    list_stack: Vec::new(),
                    in_pre: false,
                    in_item: true,
                    dropped_empty_code: false,
                };
                sub.walk_children(el);
                let body = collapse_blank_lines(&sub.out);
                self.ensure_newline();
                let pad = " ".repeat(marker.len());
                self.out.push_str(&marker);
                for (i, line) in body.lines().enumerate() {
                    if i > 0 {
                        self.out.push('\n');
                        if !line.is_empty() {
                            self.out.push_str(&pad);
                        }
                    }
                    self.out.push_str(line);
                }
                self.ensure_newline();
            }
            "a" => {
                let inner = self.render_inline_children(el);
                let label = inner.trim();
                let resolved = el
                    .value()
                    .attr("href")
                    .and_then(|href| resolve_and_validate_external_url(href, self.base_url));
                match resolved {
                    Some(url) => {
                        let text = if label.is_empty() { &url } else { label };
                        self.out.push('[');
                        self.out.push_str(text);
                        self.out.push_str("](");
                        self.out.push_str(&url);
                        self.out.push(')');
                    }
                    None => {
                        if !label.is_empty() {
                            self.out.push_str(label);
                        }
                    }
                }
            }
            "img" => {
                // Zero network requests: the reader shows a placeholder card (`feed_render`)
                let src = el
                    .value()
                    .attr("src")
                    .or_else(|| el.value().attr("data-src"));
                let alt = el.value().attr("alt").unwrap_or("");
                if let Some(resolved) =
                    src.and_then(|s| resolve_and_validate_external_url(s, self.base_url))
                {
                    self.out.push_str(&format_image_markdown(alt, &resolved));
                }
            }
            "table" => {
                self.render_table(el);
            }
            _ => {
                // Inline or unknown container: recurse into children
                self.walk_children(el);
            }
        }
    }

    fn render_inline_children(&self, el: ElementRef<'_>) -> String {
        let mut sub = RenderCtx {
            base_url: self.base_url,
            out: String::new(),
            list_stack: Vec::new(),
            in_pre: self.in_pre,
            in_item: false,
            dropped_empty_code: false,
        };
        sub.walk_children(el);
        sub.out
    }

    fn render_table(&mut self, table: ElementRef<'_>) {
        let mut rows: Vec<Vec<String>> = Vec::new();
        collect_table_rows(table, self.base_url, &mut rows);
        if rows.is_empty() {
            return;
        }
        let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
        if col_count == 0 {
            return;
        }

        self.ensure_blank_line();
        for (idx, mut row) in rows.into_iter().enumerate() {
            row.resize(col_count, String::new());
            self.out.push('|');
            for cell in &row {
                self.out.push(' ');
                self.out
                    .push_str(&cell.replace('|', "\\|").replace('\n', " "));
                self.out.push_str(" |");
            }
            self.out.push('\n');
            if idx == 0 {
                self.out.push('|');
                for _ in 0..col_count {
                    self.out.push_str(" --- |");
                }
                self.out.push('\n');
            }
        }
        self.ensure_blank_line();
    }
}

fn collect_table_rows(el: ElementRef<'_>, base_url: Option<&Url>, rows: &mut Vec<Vec<String>>) {
    for child in el.children() {
        if let Some(child_el) = ElementRef::wrap(child) {
            let name = child_el.value().name().to_ascii_lowercase();
            match name.as_str() {
                "tr" => {
                    let mut cells = Vec::new();
                    for cell_node in child_el.children() {
                        if let Some(cell_el) = ElementRef::wrap(cell_node) {
                            let cname = cell_el.value().name().to_ascii_lowercase();
                            if cname == "th" || cname == "td" {
                                let mut sub = RenderCtx {
                                    base_url,
                                    out: String::new(),
                                    list_stack: Vec::new(),
                                    in_pre: false,
                                    in_item: false,
                                    dropped_empty_code: false,
                                };
                                sub.walk_children(cell_el);
                                cells.push(sub.out.trim().to_string());
                            }
                        }
                    }
                    if !cells.is_empty() {
                        rows.push(cells);
                    }
                }
                "thead" | "tbody" | "tfoot" => {
                    collect_table_rows(child_el, base_url, rows);
                }
                _ => {}
            }
        }
    }
}

fn collect_pre_text(el: ElementRef<'_>, out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(t) => out.push_str(&t.text),
            Node::Element(_) => {
                if let Some(child_el) = ElementRef::wrap(child) {
                    let name = child_el.value().name().to_ascii_lowercase();
                    if matches!(name.as_str(), "script" | "style") {
                        continue;
                    }
                    if name == "br" {
                        out.push('\n');
                        continue;
                    }
                    collect_pre_text(child_el, out);
                }
            }
            _ => {}
        }
    }
}

fn detect_code_language(pre: ElementRef<'_>) -> Option<String> {
    if let Some(lang) = extract_lang_from_classes(pre) {
        return Some(lang);
    }
    for child in pre.children() {
        if let Some(el) = ElementRef::wrap(child)
            && el.value().name().eq_ignore_ascii_case("code")
            && let Some(lang) = extract_lang_from_classes(el)
        {
            return Some(lang);
        }
    }
    None
}

fn extract_lang_from_classes(el: ElementRef<'_>) -> Option<String> {
    let class_attr = el.value().attr("class")?;
    for cls in class_attr.split_whitespace() {
        let lower = cls.to_ascii_lowercase();
        if let Some(lang) = lower
            .strip_prefix("language-")
            .or_else(|| lower.strip_prefix("lang-"))
        {
            let clean: String = lang
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '-' | '_'))
                .collect();
            if !clean.is_empty() {
                return Some(clean);
            }
        }
    }
    None
}

/// An image as Markdown (`![alt](<url>)`). The reader never fetches it: it shows a placeholder
/// card that opens the URL (`feed_render`).
pub fn format_image_markdown(alt: &str, resolved_url: &str) -> String {
    let clean_alt = alt
        .trim()
        .replace(['\r', '\n'], " ")
        .replace(['[', ']'], "");
    let label = truncate_chars(&clean_alt, 60);
    let url = resolved_url.replace(['<', '>', '\n'], "");
    format!("![{label}](<{url}>)")
}

const TEX_ANNOTATION: &str = "application/x-tex";

fn has_class(el: ElementRef<'_>, class: &str) -> bool {
    el.value()
        .attr("class")
        .is_some_and(|c| c.split_whitespace().any(|c| c == class))
}

/// The TeX source of a formula element and whether it is a display formula:
/// - KaTeX (`span.katex` / `span.katex-display`) and MathML (`<math>`) carry it in
///   `<annotation encoding="application/x-tex">`;
/// - Zhihu writes it into `data-tex` (`span.ztext-math`) or into an equation image
///   (`<img eeimg src=".../equation?tex=…" alt="TeX">`), and marks display formulas with a
///   trailing `\\`.
fn formula_source(el: ElementRef<'_>) -> Option<(String, bool)> {
    let name = el.value().name().to_ascii_lowercase();
    let is_katex_display = has_class(el, "katex-display");
    if is_katex_display || has_class(el, "katex") || name == "math" {
        let tex = tex_annotation(el)?;
        let display = is_katex_display
            || el
                .value()
                .attr("display")
                .is_some_and(|d| d.eq_ignore_ascii_case("block"));
        return Some((tex, display));
    }
    if let Some(tex) = el.value().attr("data-tex") {
        return Some(zhihu_formula(tex));
    }
    if name == "img" {
        let src = el.value().attr("src").unwrap_or("");
        let is_equation = el.value().attr("eeimg").is_some() || src.contains("/equation?tex=");
        if !is_equation {
            return None;
        }
        let tex = el
            .value()
            .attr("alt")
            .map(str::to_owned)
            .filter(|a| !a.trim().is_empty())
            .or_else(|| {
                let url = Url::parse(src).ok()?;
                url.query_pairs()
                    .find(|(k, _)| k == "tex")
                    .map(|(_, v)| v.into_owned())
            })?;
        return Some(zhihu_formula(&tex));
    }
    None
}

fn tex_annotation(el: ElementRef<'_>) -> Option<String> {
    el.descendants().filter_map(ElementRef::wrap).find_map(|d| {
        let is_tex = d.value().name().eq_ignore_ascii_case("annotation")
            && d.value()
                .attr("encoding")
                .is_some_and(|e| e.eq_ignore_ascii_case(TEX_ANNOTATION));
        is_tex.then(|| d.text().collect::<String>())
    })
}

/// Zhihu's display formulas end with `\\`.
fn zhihu_formula(tex: &str) -> (String, bool) {
    let trimmed = tex.trim();
    match trimmed.strip_suffix("\\\\") {
        Some(body) => (body.trim().to_string(), true),
        None => (trimmed.to_string(), false),
    }
}

fn collapse_inline_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn escape_markdown_text(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for ch in line.chars() {
        if matches!(
            ch,
            '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '#' | '|'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn collapse_blank_lines(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut empty_run = 0usize;
    for line in input.lines() {
        let has_hard_break = line.ends_with("  ");
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            empty_run += 1;
            if empty_run <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            empty_run = 0;
            out.push_str(trimmed);
            if has_hard_break {
                out.push_str("  ");
            }
            out.push('\n');
        }
    }
    out.trim().to_string()
}

/// Strip Markdown formatting and fenced code blocks into clean single-line plain text for summaries.
pub fn markdown_to_plain_text(md: &str) -> String {
    let mut out = String::with_capacity(md.len().min(512));
    let mut in_fence = false;

    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || trimmed.is_empty() || trimmed == "---" {
            continue;
        }

        // Strip leading heading / quote / list markers
        let mut s = trimmed.trim_start_matches(['#', '>', ' ']);
        if let Some(rest) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
            s = rest;
        }

        let cleaned = strip_inline_markdown_syntax(s);
        if !cleaned.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&cleaned);
        }
        if out.chars().count() > SUMMARY_MAX_CHARS + 40 {
            break;
        }
    }

    collapse_inline_whitespace(out.trim())
}

fn strip_inline_markdown_syntax(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let is_img = bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[');
        let open = if is_img { i + 1 } else { i };
        if bytes[open] == b'['
            && let Some(close_b) = s[open + 1..].find(']')
        {
            let b_end = open + 1 + close_b;
            if bytes.get(b_end + 1) == Some(&b'(')
                && let Some(close_p) = find_matching_paren(&s[b_end + 2..])
            {
                // Images leave nothing in a summary; links leave their text.
                if !is_img {
                    out.push_str(&s[open + 1..b_end]);
                }
                i = b_end + 2 + close_p + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        if ch == '\\'
            && let Some(next) = s[i + 1..].chars().next()
            && next.is_ascii_punctuation()
        {
            out.push(next);
            i += 1 + next.len_utf8();
            continue;
        }
        // `_` inside a word is text (`max_flow`, `a_i`), at a word's edge it is emphasis.
        let intra_word_underscore = ch == '_'
            && s[..i]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
            && s[i + 1..].chars().next().is_some_and(char::is_alphanumeric);
        if intra_word_underscore || !matches!(ch, '*' | '_' | '`') {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", collected.trim_end())
    } else {
        collected
    }
}
