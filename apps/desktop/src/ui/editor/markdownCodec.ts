import type { RichMarkJSON, RichNodeJSON } from "nsh/base";

export type TableAlign = "left" | "center" | "right" | null;

// ============================================================================
// Public API
// ============================================================================

export interface MarkdownParseOptions {
  /** Parse inline `#tag` tokens into `inlineTag` badge nodes (used in Notes). */
  parseInlineTags?: boolean;
}

/**
 * Parse Markdown (GFM + LaTeX math + image `{width=...}` attributes) into a
 * ProseMirror / NSH `RichNodeJSON` document.
 */
export function markdownToRichDoc(markdown: string, options?: MarkdownParseOptions): RichNodeJSON {
  const normalized = markdown.replace(/\r\n?/g, "\n");
  if (normalized.trim().length === 0) {
    return emptyDoc();
  }
  const lines = normalized.split("\n");
  const blocks = parseBlocks(lines);
  if (blocks.length === 0) {
    return emptyDoc();
  }
  const doc: RichNodeJSON = { type: "doc", content: blocks };
  return options?.parseInlineTags ? promoteInlineTagsInNode(doc) : doc;
}

const INLINE_TAG_SCAN_RE = /(^|[^\p{L}\p{N}_/\-#&])#([\p{L}\p{N}_/-]+)/gu;

function splitTextWithInlineTags(text: string, marks?: RichMarkJSON[]): RichNodeJSON[] {
  if (!text.includes("#")) {
    return marks && marks.length > 0 ? [{ type: "text", text, marks }] : [{ type: "text", text }];
  }
  const out: RichNodeJSON[] = [];
  let cursor = 0;
  INLINE_TAG_SCAN_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = INLINE_TAG_SCAN_RE.exec(text)) !== null) {
    const prefix = m[1] ?? "";
    const raw = m[2] ?? "";
    const tag = raw.replace(/[/-]+$/, "");
    if (!tag || /^[0-9]+$/.test(tag)) continue;
    const hashIdx = m.index + prefix.length;
    const tagEnd = hashIdx + 1 + tag.length;
    if (hashIdx > cursor) {
      const before = text.slice(cursor, hashIdx);
      out.push(marks && marks.length > 0 ? { type: "text", text: before, marks } : { type: "text", text: before });
    }
    out.push({ type: "inlineTag", attrs: { tag } });
    cursor = tagEnd;
  }
  if (cursor < text.length) {
    const rest = text.slice(cursor);
    out.push(marks && marks.length > 0 ? { type: "text", text: rest, marks } : { type: "text", text: rest });
  }
  return out;
}

function promoteInlineTagsInNode(node: RichNodeJSON): RichNodeJSON {
  if (node.type === "codeBlock" || !node.content || node.content.length === 0) {
    return node;
  }
  const nextContent: RichNodeJSON[] = [];
  for (const child of node.content) {
    if (child.type === "text" && typeof child.text === "string") {
      const hasSkipMark = child.marks?.some((m) => m.type === "code" || m.type === "link");
      if (hasSkipMark) {
        nextContent.push(child);
      } else {
        nextContent.push(...splitTextWithInlineTags(child.text, child.marks));
      }
    } else {
      nextContent.push(promoteInlineTagsInNode(child));
    }
  }
  return { ...node, content: nextContent };
}

/**
 * Serialize a ProseMirror / NSH `RichNodeJSON` document back to canonical
 * Markdown.
 */
export function richDocToMarkdown(doc: RichNodeJSON): string {
  const content = doc?.content;
  if (!content || content.length === 0) {
    return "";
  }
  if (content.length === 1 && isEmptyParagraph(content[0])) {
    return "";
  }
  return serializeBlocks(content);
}

// ============================================================================
// Helpers
// ============================================================================

function emptyDoc(): RichNodeJSON {
  return { type: "doc", content: [{ type: "paragraph" }] };
}

function emptyParagraph(): RichNodeJSON {
  return { type: "paragraph" };
}

function isEmptyParagraph(node: RichNodeJSON | undefined): boolean {
  if (!node || node.type !== "paragraph") return false;
  if (!node.content || node.content.length === 0) return true;
  return node.content.every(
    (child) => child.type === "text" && (!child.text || child.text.length === 0),
  );
}

function countLeadingSpaces(line: string): number {
  let n = 0;
  while (n < line.length) {
    if (line[n] === " ") {
      n += 1;
    } else if (line[n] === "\t") {
      n += 4;
    } else {
      break;
    }
  }
  return n;
}

function stripIndent(line: string, indent: number): string {
  let removed = 0;
  let idx = 0;
  while (idx < line.length && removed < indent) {
    if (line[idx] === " ") {
      removed += 1;
      idx += 1;
    } else if (line[idx] === "\t") {
      removed += 4;
      idx += 1;
    } else {
      break;
    }
  }
  return line.slice(idx);
}

function isAlphaNum(ch: string | undefined): boolean {
  if (!ch) return false;
  const c = ch.charCodeAt(0);
  return (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
}

function isAsciiDigit(ch: string | undefined): boolean {
  if (!ch) return false;
  const c = ch.charCodeAt(0);
  return c >= 48 && c <= 57;
}

function isWhitespace(ch: string | undefined): boolean {
  return ch === " " || ch === "\t" || ch === "\n" || ch === "\r";
}

// ============================================================================
// Block Parser
// ============================================================================

interface FenceOpen {
  char: "`" | "~";
  length: number;
  language: string | null;
}

function matchFenceOpen(line: string): FenceOpen | null {
  const m = line.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
  if (!m) return null;
  const fence = m[1];
  const char = fence[0] as "`" | "~";
  const rest = m[2];
  // CommonMark: backtick fence info string cannot contain backticks
  if (char === "`" && rest.includes("`")) return null;
  const info = rest.trim();
  return {
    char,
    length: fence.length,
    language: info.length > 0 ? info : null,
  };
}

function isFenceClose(line: string, char: "`" | "~", minLength: number): boolean {
  const m = line.match(/^ {0,3}(`{3,}|~{3,})\s*$/);
  if (!m) return false;
  return m[1][0] === char && m[1].length >= minLength;
}

function matchHeading(line: string): { level: number; text: string } | null {
  const m = line.match(/^ {0,3}(#{1,6})(?:[ \t]+(.*)|[ \t]*)$/);
  if (!m) return null;
  const level = m[1].length;
  let text = (m[2] ?? "").trim();
  // Strip optional closing ATX hashes preceded by whitespace
  text = text.replace(/[ \t]+#+[ \t]*$/, "").trim();
  return { level, text };
}

function isHorizontalRule(line: string): boolean {
  const m = line.match(/^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/);
  return m !== null;
}

function isBlockquoteLine(line: string): boolean {
  return /^ {0,3}>/.test(line);
}

function stripBlockquotePrefix(line: string): string {
  const m = line.match(/^ {0,3}> ?(.*)$/);
  return m ? m[1] : line;
}

function isBlockMathStart(line: string): boolean {
  return /^ {0,3}\$\$/.test(line);
}

interface ListMarker {
  kind: "task" | "bullet" | "ordered";
  indent: number;
  contentIndent: number;
  checked?: boolean;
  start?: number;
  rest: string;
}

function matchListMarker(line: string): ListMarker | null {
  // Horizontal rule takes precedence over bullet list (`- - -`, `* * *`)
  if (isHorizontalRule(line)) return null;

  // Task list item: `- [ ] ...` or `- [x] ...`
  const taskMatch = line.match(/^( *)([-*+])[ \t]+\[([ xX])\](?:[ \t]+(.*)|[ \t]*)$/);
  if (taskMatch) {
    const indent = taskMatch[1].length;
    const prefixLen = taskMatch[1].length + 1 + 1; // indent + marker + space
    return {
      kind: "task",
      indent,
      contentIndent: prefixLen,
      checked: taskMatch[3].toLowerCase() === "x",
      rest: taskMatch[4] ?? "",
    };
  }

  // Bullet list item: `- ...`, `* ...`, `+ ...`
  const bulletMatch = line.match(/^( *)([-*+])(?:[ \t]+(.*)|[ \t]*)$/);
  if (bulletMatch) {
    const indent = bulletMatch[1].length;
    const markerAndSpace = line.match(/^( *[-*+][ \t]+)/);
    const contentIndent = markerAndSpace ? markerAndSpace[1].length : indent + 2;
    return {
      kind: "bullet",
      indent,
      contentIndent,
      rest: bulletMatch[3] ?? "",
    };
  }

  // Ordered list item: `1. ...` or `1) ...`
  const orderedMatch = line.match(/^( *)(\d{1,9})([.)])(?:[ \t]+(.*)|[ \t]*)$/);
  if (orderedMatch) {
    const indent = orderedMatch[1].length;
    const numStr = orderedMatch[2];
    const markerAndSpace = line.match(/^( *\d{1,9}[.)][ \t]+)/);
    const contentIndent = markerAndSpace ? markerAndSpace[1].length : indent + numStr.length + 2;
    return {
      kind: "ordered",
      indent,
      contentIndent,
      start: Number.parseInt(numStr, 10),
      rest: orderedMatch[4] ?? "",
    };
  }

  return null;
}

/**
 * Split a GFM table row into raw cell strings, respecting `\|` escapes,
 * inline code spans, and inline `$...$` math spans.
 */
function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith("|")) {
    trimmed = trimmed.slice(1);
  }
  // Remove trailing unescaped `|`
  if (trimmed.endsWith("|")) {
    let backslashes = 0;
    for (let k = trimmed.length - 2; k >= 0 && trimmed[k] === "\\"; k -= 1) {
      backslashes += 1;
    }
    if (backslashes % 2 === 0) {
      trimmed = trimmed.slice(0, -1);
    }
  }

  const cells: string[] = [];
  let current = "";
  let i = 0;
  let inCodeTicks = 0;
  let inMath = false;

  while (i < trimmed.length) {
    const ch = trimmed[i];

    // Escaped character outside code
    if (inCodeTicks === 0 && ch === "\\" && i + 1 < trimmed.length) {
      if (trimmed[i + 1] === "|" && !inMath) {
        current += "|";
        i += 2;
        continue;
      }
      current += ch + trimmed[i + 1];
      i += 2;
      continue;
    }

    // Inline code toggle
    if (!inMath && ch === "`") {
      let ticks = 0;
      while (i + ticks < trimmed.length && trimmed[i + ticks] === "`") {
        ticks += 1;
      }
      if (inCodeTicks === 0) {
        inCodeTicks = ticks;
      } else if (inCodeTicks === ticks) {
        inCodeTicks = 0;
      }
      current += trimmed.slice(i, i + ticks);
      i += ticks;
      continue;
    }

    // Inline math toggle (single `$`)
    if (inCodeTicks === 0 && ch === "$" && trimmed[i + 1] !== "$") {
      if (!inMath) {
        if (!isWhitespace(trimmed[i + 1])) {
          inMath = true;
        }
      } else {
        if (!isWhitespace(trimmed[i - 1])) {
          inMath = false;
        }
      }
      current += ch;
      i += 1;
      continue;
    }

    // Cell delimiter
    if (inCodeTicks === 0 && !inMath && ch === "|") {
      cells.push(current.trim());
      current = "";
      i += 1;
      continue;
    }

    current += ch;
    i += 1;
  }

  cells.push(current.trim());
  return cells;
}

function parseTableDelimiterRow(line: string): TableAlign[] | null {
  if (!line.includes("-") || !line.includes("|")) {
    // Allow single-column table only if it has a pipe; GFM requires at least one pipe or valid delimiter
    if (!/^ {0,3}:?-{1,}:?\s*$/.test(line)) return null;
  }
  const cells = splitTableRow(line);
  if (cells.length === 0) return null;
  const aligns: TableAlign[] = [];
  for (const cell of cells) {
    const c = cell.trim();
    if (!/^:?-{1,}:?$/.test(c)) return null;
    const left = c.startsWith(":");
    const right = c.endsWith(":");
    if (left && right) {
      aligns.push("center");
    } else if (left) {
      aligns.push("left");
    } else if (right) {
      aligns.push("right");
    } else {
      aligns.push(null);
    }
  }
  return aligns;
}

function isTableStart(lines: string[], idx: number): TableAlign[] | null {
  if (idx + 1 >= lines.length) return null;
  const headerLine = lines[idx];
  const delimLine = lines[idx + 1];
  if (!headerLine.includes("|")) return null;
  const aligns = parseTableDelimiterRow(delimLine);
  if (!aligns) return null;
  const headerCells = splitTableRow(headerLine);
  if (headerCells.length !== aligns.length) return null;
  return aligns;
}

function startsBlockConstruct(lines: string[], idx: number): boolean {
  const line = lines[idx];
  if (line.trim().length === 0) return true;
  if (matchFenceOpen(line)) return true;
  if (isBlockMathStart(line)) return true;
  if (matchHeading(line)) return true;
  if (isHorizontalRule(line)) return true;
  if (isBlockquoteLine(line)) return true;
  if (isTableStart(lines, idx)) return true;
  if (matchListMarker(line)) return true;
  return false;
}

function parseBlocks(lines: string[]): RichNodeJSON[] {
  const blocks: RichNodeJSON[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // 1. Blank line
    if (line.trim().length === 0) {
      i += 1;
      continue;
    }

    // 2. Fenced code block
    const fence = matchFenceOpen(line);
    if (fence) {
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !isFenceClose(lines[i], fence.char, fence.length)) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) {
        i += 1; // consume closing fence
      }
      const codeText = codeLines.join("\n");
      const node: RichNodeJSON = {
        type: "codeBlock",
        attrs: { language: fence.language },
      };
      if (codeText.length > 0) {
        node.content = [{ type: "text", text: codeText }];
      }
      blocks.push(node);
      continue;
    }

    // 3. Block math (`$$...$$` single-line or multi-line)
    if (isBlockMathStart(line)) {
      const trimmed = line.trim();
      // Single-line `$$...$$`
      if (trimmed.length >= 4 && trimmed.endsWith("$$")) {
        const latex = trimmed.slice(2, -2).trim();
        blocks.push({ type: "blockMath", attrs: { latex } });
        i += 1;
        continue;
      }
      // Multi-line `$$\n...\n$$`
      const firstRest = trimmed.slice(2);
      const mathLines: string[] = [];
      if (firstRest.trim().length > 0) {
        mathLines.push(firstRest.trim());
      }
      i += 1;
      while (i < lines.length) {
        const cur = lines[i];
        const curTrim = cur.trim();
        if (curTrim === "$$") {
          i += 1;
          break;
        }
        if (curTrim.endsWith("$$")) {
          const before = cur.replace(/\$\$\s*$/, "");
          if (before.trim().length > 0) {
            mathLines.push(before);
          }
          i += 1;
          break;
        }
        mathLines.push(cur);
        i += 1;
      }
      const latex = mathLines.join("\n").trim();
      blocks.push({ type: "blockMath", attrs: { latex } });
      continue;
    }

    // 4. ATX Heading
    const heading = matchHeading(line);
    if (heading) {
      const inline = parseInline(heading.text);
      const node: RichNodeJSON = {
        type: "heading",
        attrs: { level: heading.level },
      };
      if (inline.length > 0) {
        node.content = inline;
      }
      blocks.push(node);
      i += 1;
      continue;
    }

    // 5. Horizontal rule
    if (isHorizontalRule(line)) {
      blocks.push({ type: "horizontalRule" });
      i += 1;
      continue;
    }

    // 6. Blockquote
    if (isBlockquoteLine(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length && isBlockquoteLine(lines[i])) {
        quoteLines.push(stripBlockquotePrefix(lines[i]));
        i += 1;
      }
      const inner = parseBlocks(quoteLines);
      blocks.push({
        type: "blockquote",
        content: inner.length > 0 ? inner : [emptyParagraph()],
      });
      continue;
    }

    // 7. GFM Table
    const tableAligns = isTableStart(lines, i);
    if (tableAligns) {
      const colCount = tableAligns.length;
      const headerCells = splitTableRow(lines[i]);
      const rows: RichNodeJSON[] = [];

      rows.push({
        type: "tableRow",
        content: tableAligns.map((align, colIdx) =>
          makeTableCell("tableHeader", headerCells[colIdx] ?? "", align),
        ),
      });

      i += 2; // skip header + delimiter row
      while (i < lines.length) {
        const rowLine = lines[i];
        if (rowLine.trim().length === 0) break;
        if (!rowLine.includes("|")) break;
        if (
          matchFenceOpen(rowLine) ||
          isBlockMathStart(rowLine) ||
          matchHeading(rowLine) ||
          isHorizontalRule(rowLine) ||
          isBlockquoteLine(rowLine)
        ) {
          break;
        }
        const cells = splitTableRow(rowLine);
        rows.push({
          type: "tableRow",
          content: Array.from({ length: colCount }, (_, colIdx) =>
            makeTableCell("tableCell", cells[colIdx] ?? "", tableAligns[colIdx]),
          ),
        });
        i += 1;
      }

      blocks.push({ type: "table", content: rows });
      continue;
    }

    // 8. Lists (taskList / bulletList / orderedList)
    const firstMarker = matchListMarker(line);
    if (firstMarker) {
      const listKind = firstMarker.kind;
      const baseIndent = firstMarker.indent;
      const listItems: RichNodeJSON[] = [];

      while (i < lines.length) {
        const marker = matchListMarker(lines[i]);
        if (!marker || marker.kind !== listKind || marker.indent !== baseIndent) {
          break;
        }

        const itemLines: string[] = [marker.rest];
        const contentIndent = marker.contentIndent;
        i += 1;

        while (i < lines.length) {
          const nextLine = lines[i];
          if (nextLine.trim().length === 0) {
            // Look ahead past blank lines to see if this item continues with indented content
            let lookahead = i;
            while (lookahead < lines.length && lines[lookahead].trim().length === 0) {
              lookahead += 1;
            }
            if (lookahead >= lines.length) {
              i = lookahead;
              break;
            }
            const afterBlank = lines[lookahead];
            const afterIndent = countLeadingSpaces(afterBlank);
            if (afterIndent >= contentIndent) {
              // Blank line belongs inside this list item
              while (i < lookahead) {
                itemLines.push("");
                i += 1;
              }
              continue;
            }
            // Check if the next non-blank line is another sibling item of the same list
            const nextMarker = matchListMarker(afterBlank);
            if (nextMarker && nextMarker.kind === listKind && nextMarker.indent === baseIndent) {
              i = lookahead;
            }
            break;
          }

          const nextIndent = countLeadingSpaces(nextLine);
          if (nextIndent >= contentIndent) {
            itemLines.push(stripIndent(nextLine, contentIndent));
            i += 1;
            continue;
          }

          // Nested list indented more than baseIndent (e.g. 2-space indent under `1. `)
          const nestedMarker = matchListMarker(nextLine);
          if (nestedMarker && nestedMarker.indent > baseIndent) {
            itemLines.push(stripIndent(nextLine, Math.min(contentIndent, nestedMarker.indent)));
            i += 1;
            continue;
          }

          // Sibling list item or end of list
          break;
        }

        const itemBlocks = parseBlocks(itemLines);
        if (itemBlocks.length === 0) {
          itemBlocks.push(emptyParagraph());
        } else if (itemBlocks[0].type !== "paragraph") {
          // NSH ProseMirror schema requires `listItem` / `taskItem` to start with `paragraph`
          itemBlocks.unshift(emptyParagraph());
        }

        if (listKind === "task") {
          listItems.push({
            type: "taskItem",
            attrs: { checked: Boolean(marker.checked) },
            content: itemBlocks,
          });
        } else {
          listItems.push({
            type: "listItem",
            content: itemBlocks,
          });
        }
      }

      if (listKind === "task") {
        blocks.push({ type: "taskList", content: listItems });
      } else if (listKind === "ordered") {
        blocks.push({
          type: "orderedList",
          attrs: { start: firstMarker.start ?? 1 },
          content: listItems,
        });
      } else {
        blocks.push({ type: "bulletList", content: listItems });
      }
      continue;
    }

    // 9. Paragraph
    const paraLines: string[] = [];
    while (i < lines.length) {
      if (paraLines.length > 0 && startsBlockConstruct(lines, i)) {
        break;
      }
      paraLines.push(lines[i]);
      i += 1;
    }
    blocks.push(parseParagraph(paraLines));
  }

  return blocks;
}

function makeTableCell(
  cellType: "tableHeader" | "tableCell",
  rawText: string,
  align: TableAlign,
): RichNodeJSON {
  const inline = parseInline(rawText);
  const para: RichNodeJSON = inline.length > 0
    ? { type: "paragraph", content: inline }
    : emptyParagraph();
  return {
    type: cellType,
    attrs: { align },
    content: [para],
  };
}

function parseParagraph(paraLines: string[]): RichNodeJSON {
  const inlineNodes: RichNodeJSON[] = [];
  let segmentBuffer = "";

  const flushSegment = () => {
    if (segmentBuffer.length > 0) {
      pushInlineNodes(inlineNodes, parseInline(segmentBuffer));
      segmentBuffer = "";
    }
  };

  for (let idx = 0; idx < paraLines.length; idx += 1) {
    const rawLine = paraLines[idx];
    const isLast = idx === paraLines.length - 1;

    if (!isLast) {
      // Trailing two+ spaces -> hardBreak
      if (/ {2,}$/.test(rawLine)) {
        segmentBuffer += rawLine.replace(/ +$/, "");
        flushSegment();
        inlineNodes.push({ type: "hardBreak" });
        continue;
      }
      // Trailing unescaped backslash -> hardBreak
      if (endsWithUnescapedBackslash(rawLine)) {
        segmentBuffer += rawLine.slice(0, -1);
        flushSegment();
        inlineNodes.push({ type: "hardBreak" });
        continue;
      }
      segmentBuffer += rawLine.trimEnd() + " ";
    } else {
      segmentBuffer += rawLine.trimEnd();
    }
  }

  flushSegment();

  if (inlineNodes.length === 0) {
    return emptyParagraph();
  }
  return { type: "paragraph", content: inlineNodes };
}

function endsWithUnescapedBackslash(line: string): boolean {
  let count = 0;
  for (let k = line.length - 1; k >= 0 && line[k] === "\\"; k -= 1) {
    count += 1;
  }
  return count % 2 === 1;
}

// ============================================================================
// Inline Parser
// ============================================================================

const ESCAPABLE_CHARS = new Set([
  "\\",
  "`",
  "*",
  "_",
  "{",
  "}",
  "[",
  "]",
  "(",
  ")",
  "#",
  "+",
  "-",
  ".",
  "!",
  "$",
  "~",
  "=",
  "|",
  "<",
  ">",
]);

function marksEqual(a: RichMarkJSON[] | undefined, b: RichMarkJSON[] | undefined): boolean {
  const lenA = a?.length ?? 0;
  const lenB = b?.length ?? 0;
  if (lenA !== lenB) return false;
  if (lenA === 0) return true;
  for (let i = 0; i < lenA; i += 1) {
    const ma = a![i];
    const mb = b![i];
    if (ma.type !== mb.type) return false;
    if (JSON.stringify(ma.attrs ?? null) !== JSON.stringify(mb.attrs ?? null)) {
      return false;
    }
  }
  return true;
}

function pushInlineNode(out: RichNodeJSON[], node: RichNodeJSON): void {
  if (node.type === "text") {
    if (!node.text || node.text.length === 0) return;
    const prev = out[out.length - 1];
    if (prev && prev.type === "text" && marksEqual(prev.marks, node.marks)) {
      prev.text = (prev.text ?? "") + node.text;
      return;
    }
  }
  out.push(node);
}

function pushInlineNodes(out: RichNodeJSON[], nodes: RichNodeJSON[]): void {
  for (const node of nodes) {
    pushInlineNode(out, node);
  }
}

function addMarkToNodes(nodes: RichNodeJSON[], mark: RichMarkJSON): RichNodeJSON[] {
  return nodes.map((node) => {
    if (node.type !== "text") return node;
    const existing = node.marks ?? [];
    // NSH `code` mark excludes all other marks (`excludes: "_"`)
    if (existing.some((m) => m.type === "code")) {
      return node;
    }
    if (existing.some((m) => m.type === mark.type)) {
      return node;
    }
    return {
      ...node,
      marks: [...existing, mark],
    };
  });
}

function parseInline(text: string): RichNodeJSON[] {
  const out: RichNodeJSON[] = [];
  let textBuf = "";
  let i = 0;

  const flushText = () => {
    if (textBuf.length > 0) {
      pushInlineNode(out, { type: "text", text: textBuf });
      textBuf = "";
    }
  };

  while (i < text.length) {
    const ch = text[i];

    // 1. Backslash escape
    if (ch === "\\" && i + 1 < text.length && ESCAPABLE_CHARS.has(text[i + 1])) {
      textBuf += text[i + 1];
      i += 2;
      continue;
    }

    // 2. Inline code (`...`)
    if (ch === "`") {
      let tickCount = 0;
      while (i + tickCount < text.length && text[i + tickCount] === "`") {
        tickCount += 1;
      }
      const closeIdx = findClosingBackticks(text, i + tickCount, tickCount);
      if (closeIdx !== -1) {
        flushText();
        let code = text.slice(i + tickCount, closeIdx);
        // CommonMark: strip one leading and one trailing space if both present and not all spaces
        if (
          code.length >= 2 &&
          code.startsWith(" ") &&
          code.endsWith(" ") &&
          code.trim().length > 0
        ) {
          code = code.slice(1, -1);
        }
        if (code.length > 0) {
          pushInlineNode(out, {
            type: "text",
            text: code,
            marks: [{ type: "code" }],
          });
        }
        i = closeIdx + tickCount;
        continue;
      }
      textBuf += text.slice(i, i + tickCount);
      i += tickCount;
      continue;
    }

    // 3. Inline math (`$...$`)
    if (ch === "$" && text[i + 1] !== "$") {
      const mathEnd = findClosingInlineMath(text, i);
      if (mathEnd !== -1) {
        flushText();
        const latex = text.slice(i + 1, mathEnd);
        pushInlineNode(out, {
          type: "inlineMath",
          attrs: { latex },
        });
        i = mathEnd + 1;
        continue;
      }
      textBuf += "$";
      i += 1;
      continue;
    }

    // 4. Image (`![alt](src)` or `![alt](src "title"){width=50%}`)
    if (ch === "!" && text[i + 1] === "[") {
      const img = parseImageAt(text, i);
      if (img) {
        flushText();
        pushInlineNode(out, img.node);
        i = img.nextIndex;
        continue;
      }
    }

    // 5. Link (`[label](href)` or `[label](href "title")`)
    if (ch === "[") {
      const link = parseLinkAt(text, i);
      if (link) {
        flushText();
        pushInlineNodes(out, link.nodes);
        i = link.nextIndex;
        continue;
      }
    }

    // 6. Bold + Italic (`***...***` or `___...___`)
    if (
      (text.startsWith("***", i) || text.startsWith("___", i)) &&
      (ch === "*" || !isAlphaNum(text[i - 1]))
    ) {
      const delim = text.slice(i, i + 3);
      const closeIdx = findClosingDelim(text, i + 3, delim, ch === "_");
      if (closeIdx !== -1) {
        flushText();
        const inner = parseInline(text.slice(i + 3, closeIdx));
        const withItalic = addMarkToNodes(inner, { type: "italic" });
        const withBold = addMarkToNodes(withItalic, { type: "bold" });
        pushInlineNodes(out, withBold);
        i = closeIdx + 3;
        continue;
      }
    }

    // 7. Bold (`**...**` or `__...__`)
    if (
      (text.startsWith("**", i) || text.startsWith("__", i)) &&
      (ch === "*" || !isAlphaNum(text[i - 1]))
    ) {
      const delim = text.slice(i, i + 2);
      const closeIdx = findClosingDelim(text, i + 2, delim, ch === "_");
      if (closeIdx !== -1) {
        flushText();
        const inner = parseInline(text.slice(i + 2, closeIdx));
        pushInlineNodes(out, addMarkToNodes(inner, { type: "bold" }));
        i = closeIdx + 2;
        continue;
      }
    }

    // 8. Strikethrough (`~~...~~`)
    if (text.startsWith("~~", i)) {
      const closeIdx = findClosingDelim(text, i + 2, "~~", false);
      if (closeIdx !== -1) {
        flushText();
        const inner = parseInline(text.slice(i + 2, closeIdx));
        pushInlineNodes(out, addMarkToNodes(inner, { type: "strike" }));
        i = closeIdx + 2;
        continue;
      }
    }

    // 9. Highlight (`==...==`)
    if (text.startsWith("==", i)) {
      const closeIdx = findClosingDelim(text, i + 2, "==", false);
      if (closeIdx !== -1) {
        flushText();
        const inner = parseInline(text.slice(i + 2, closeIdx));
        pushInlineNodes(out, addMarkToNodes(inner, { type: "highlight" }));
        i = closeIdx + 2;
        continue;
      }
    }

    // 10. Italic (`*...*` or `_..._`)
    if ((ch === "*" || ch === "_") && (ch === "*" || !isAlphaNum(text[i - 1]))) {
      const closeIdx = findClosingDelim(text, i + 1, ch, ch === "_");
      if (closeIdx !== -1) {
        flushText();
        const inner = parseInline(text.slice(i + 1, closeIdx));
        pushInlineNodes(out, addMarkToNodes(inner, { type: "italic" }));
        i = closeIdx + 1;
        continue;
      }
    }

    textBuf += ch;
    i += 1;
  }

  flushText();
  return out;
}

function findClosingBackticks(text: string, start: number, tickCount: number): number {
  let i = start;
  while (i < text.length) {
    if (text[i] === "`") {
      let run = 0;
      while (i + run < text.length && text[i + run] === "`") {
        run += 1;
      }
      if (run === tickCount) {
        return i;
      }
      i += run;
    } else {
      i += 1;
    }
  }
  return -1;
}

/**
 * Find the closing `$` for an inline math span starting at `openIdx`.
 * Rules:
 * - Opening `$` cannot be followed by whitespace or `$`.
 * - Escaped `\$` inside math is skipped.
 * - Cannot cross a blank line (`\n\n`).
 * - Closing `$` cannot be preceded by whitespace.
 * - Closing `$` cannot be followed by an ASCII digit (prevents `$100+$200` false matches).
 */
function findClosingInlineMath(text: string, openIdx: number): number {
  const afterOpen = text[openIdx + 1];
  if (!afterOpen || isWhitespace(afterOpen) || afterOpen === "$") {
    return -1;
  }

  let i = openIdx + 1;
  while (i < text.length) {
    const ch = text[i];
    if (ch === "\\" && i + 1 < text.length) {
      i += 2;
      continue;
    }
    if (ch === "\n" && text[i + 1] === "\n") {
      return -1;
    }
    if (ch === "$") {
      // Must not be preceded by whitespace, and must not be followed by a digit
      if (!isWhitespace(text[i - 1]) && !isAsciiDigit(text[i + 1])) {
        return i;
      }
      return -1;
    }
    i += 1;
  }
  return -1;
}

function findClosingDelim(
  text: string,
  start: number,
  delim: string,
  checkWordBoundary: boolean,
): number {
  // Opening delimiter cannot be followed immediately by whitespace
  if (start >= text.length || isWhitespace(text[start])) {
    return -1;
  }

  const len = delim.length;
  let i = start;
  while (i <= text.length - len) {
    const ch = text[i];

    // Skip backslash escapes
    if (ch === "\\" && i + 1 < text.length) {
      i += 2;
      continue;
    }

    // Skip inline code spans
    if (ch === "`") {
      let ticks = 0;
      while (i + ticks < text.length && text[i + ticks] === "`") {
        ticks += 1;
      }
      const close = findClosingBackticks(text, i + ticks, ticks);
      if (close !== -1) {
        i = close + ticks;
        continue;
      }
      i += ticks;
      continue;
    }

    // Skip inline math spans
    if (ch === "$" && text[i + 1] !== "$") {
      const mathEnd = findClosingInlineMath(text, i);
      if (mathEnd !== -1) {
        i = mathEnd + 1;
        continue;
      }
    }

    if (text.startsWith(delim, i)) {
      // Must have non-empty inner content and not preceded by whitespace
      if (i > start && !isWhitespace(text[i - 1])) {
        // For single `*` or `_`, avoid matching inside `**` or `__`
        if (len === 1 && text[i + 1] === delim) {
          i += 2;
          continue;
        }
        if (checkWordBoundary && isAlphaNum(text[i + len])) {
          i += len;
          continue;
        }
        return i;
      }
    }
    i += 1;
  }

  return -1;
}

function parseBracketContent(text: string, openBracketIdx: number): { content: string; closeIdx: number } | null {
  let depth = 0;
  let i = openBracketIdx;
  while (i < text.length) {
    const ch = text[i];
    if (ch === "\\" && i + 1 < text.length) {
      i += 2;
      continue;
    }
    if (ch === "`") {
      let ticks = 0;
      while (i + ticks < text.length && text[i + ticks] === "`") {
        ticks += 1;
      }
      const close = findClosingBackticks(text, i + ticks, ticks);
      if (close !== -1) {
        i = close + ticks;
        continue;
      }
      i += ticks;
      continue;
    }
    if (ch === "[") {
      depth += 1;
    } else if (ch === "]") {
      depth -= 1;
      if (depth === 0) {
        return { content: text.slice(openBracketIdx + 1, i), closeIdx: i };
      }
    }
    i += 1;
  }
  return null;
}

function parseDestinationAndTitle(
  text: string,
  openParenIdx: number,
): { dest: string; title: string | null; closeIdx: number } | null {
  if (text[openParenIdx] !== "(") return null;
  let i = openParenIdx + 1;
  while (i < text.length && isWhitespace(text[i])) i += 1;

  let dest = "";
  if (text[i] === "<") {
    i += 1;
    const start = i;
    while (i < text.length && text[i] !== ">" && text[i] !== "\n") {
      if (text[i] === "\\" && i + 1 < text.length) {
        i += 2;
      } else {
        i += 1;
      }
    }
    if (text[i] !== ">") return null;
    dest = text.slice(start, i);
    i += 1;
  } else {
    let parenDepth = 0;
    const start = i;
    while (i < text.length) {
      const ch = text[i];
      if (ch === "\\" && i + 1 < text.length) {
        i += 2;
        continue;
      }
      if (isWhitespace(ch)) break;
      if (ch === "(") {
        parenDepth += 1;
      } else if (ch === ")") {
        if (parenDepth === 0) break;
        parenDepth -= 1;
      }
      i += 1;
    }
    dest = text.slice(start, i);
  }

  while (i < text.length && isWhitespace(text[i])) i += 1;

  let title: string | null = null;
  if (text[i] === '"' || text[i] === "'") {
    const quote = text[i];
    i += 1;
    let buf = "";
    while (i < text.length && text[i] !== quote) {
      if (text[i] === "\\" && i + 1 < text.length) {
        buf += text[i + 1];
        i += 2;
      } else {
        buf += text[i];
        i += 1;
      }
    }
    if (text[i] !== quote) return null;
    title = buf;
    i += 1;
    while (i < text.length && isWhitespace(text[i])) i += 1;
  }

  if (text[i] !== ")") return null;
  return { dest, title, closeIdx: i };
}

function unescapeSimple(str: string): string {
  return str.replace(/\\([\\`*_{}[\]()#+\-.!$~=|<>])/g, "$1");
}

function parseImageAt(
  text: string,
  bangIdx: number,
): { node: RichNodeJSON; nextIndex: number } | null {
  const bracket = parseBracketContent(text, bangIdx + 1);
  if (!bracket) return null;
  const destPart = parseDestinationAndTitle(text, bracket.closeIdx + 1);
  if (!destPart) return null;

  let nextIndex = destPart.closeIdx + 1;
  let width: string | null = null;

  // Optional attribute suffix: `{width=50%}` / `{width=300px}`
  if (text[nextIndex] === "{") {
    const closeBrace = text.indexOf("}", nextIndex + 1);
    if (closeBrace !== -1) {
      const attrBody = text.slice(nextIndex + 1, closeBrace);
      const widthMatch = attrBody.match(/(?:^|[\s,])width\s*=\s*([^\s,}]+)/);
      if (widthMatch) {
        width = widthMatch[1];
        nextIndex = closeBrace + 1;
      }
    }
  }

  const alt = unescapeSimple(bracket.content);
  const node: RichNodeJSON = {
    type: "image",
    attrs: {
      src: destPart.dest,
      alt: alt.length > 0 ? alt : null,
      title: destPart.title,
      width,
    },
  };
  return { node, nextIndex };
}

function parseLinkAt(
  text: string,
  openBracketIdx: number,
): { nodes: RichNodeJSON[]; nextIndex: number } | null {
  const bracket = parseBracketContent(text, openBracketIdx);
  if (!bracket) return null;
  const destPart = parseDestinationAndTitle(text, bracket.closeIdx + 1);
  if (!destPart) return null;

  const inner = parseInline(bracket.content);
  const linkMark: RichMarkJSON = destPart.title
    ? { type: "link", attrs: { href: destPart.dest, title: destPart.title } }
    : { type: "link", attrs: { href: destPart.dest } };

  const nodes = inner.length > 0
    ? addMarkToNodes(inner, linkMark)
    : [{ type: "text", text: destPart.dest, marks: [linkMark] }];

  return { nodes, nextIndex: destPart.closeIdx + 1 };
}

// ============================================================================
// Block Serializer
// ============================================================================

function serializeBlocks(blocks: RichNodeJSON[]): string {
  const parts: string[] = [];
  for (const block of blocks) {
    parts.push(serializeBlock(block));
  }
  return parts.join("\n\n");
}

function serializeBlock(node: RichNodeJSON): string {
  switch (node.type) {
    case "paragraph":
      return serializeInlineNodes(node.content ?? []);

    case "heading": {
      const rawLevel = Number(node.attrs?.level ?? 1);
      const level = Math.max(1, Math.min(6, Math.round(rawLevel)));
      const inner = serializeInlineNodes(node.content ?? []);
      return inner.length > 0 ? `${"#".repeat(level)} ${inner}` : "#".repeat(level);
    }

    case "horizontalRule":
      return "---";

    case "codeBlock": {
      const language = typeof node.attrs?.language === "string" ? node.attrs.language : "";
      const code = (node.content ?? []).map((c) => c.text ?? "").join("");
      const fenceLen = Math.max(3, longestBacktickRun(code) + 1);
      const fence = "`".repeat(fenceLen);
      if (code.length === 0) {
        return `${fence}${language}\n${fence}`;
      }
      return `${fence}${language}\n${code}\n${fence}`;
    }

    case "blockMath": {
      const latex = String(node.attrs?.latex ?? "").trim();
      if (latex.length === 0) {
        return "$$\n$$";
      }
      return `$$\n${latex}\n$$`;
    }

    case "blockquote": {
      const inner = serializeBlocks(node.content ?? []);
      if (inner.length === 0) return ">";
      return inner
        .split("\n")
        .map((line) => (line.length > 0 ? `> ${line}` : ">"))
        .join("\n");
    }

    case "bulletList":
      return serializeList(node.content ?? [], () => "- ");

    case "orderedList": {
      const start = typeof node.attrs?.start === "number" && Number.isFinite(node.attrs.start)
        ? Math.max(0, Math.floor(node.attrs.start))
        : 1;
      return serializeList(node.content ?? [], (idx) => `${start + idx}. `);
    }

    case "taskList":
      return serializeList(node.content ?? [], (_idx, item) =>
        item.attrs?.checked ? "- [x] " : "- [ ] ",
      );

    case "table":
      return serializeTable(node);

    default:
      // Graceful fallback for any unknown container/block node
      if (node.content && node.content.length > 0) {
        return serializeBlocks(node.content);
      }
      return node.text ?? "";
  }
}

function longestBacktickRun(text: string): number {
  let maxRun = 0;
  let current = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] === "`") {
      current += 1;
      if (current > maxRun) maxRun = current;
    } else {
      current = 0;
    }
  }
  return maxRun;
}

function isListNodeType(type: string): boolean {
  return type === "bulletList" || type === "orderedList" || type === "taskList";
}

function serializeList(
  items: RichNodeJSON[],
  markerFor: (index: number, item: RichNodeJSON) => string,
): string {
  const isLoose = items.some((item) => {
    const children = item.content ?? [];
    if (children.length <= 1) return false;
    // Tight if every non-first child is a nested list
    return children.slice(1).some((child) => !isListNodeType(child.type));
  });

  const renderedItems = items.map((item, idx) => {
    const marker = markerFor(idx, item);
    const indent = " ".repeat(marker.length);
    const children = item.content ?? [];
    if (children.length === 0) {
      return marker.trimEnd();
    }

    const parts: string[] = [];
    for (let cIdx = 0; cIdx < children.length; cIdx += 1) {
      const child = children[cIdx];
      const rendered = serializeBlock(child);
      if (cIdx === 0) {
        const lines = rendered.split("\n");
        const firstLine = lines[0].length > 0 ? `${marker}${lines[0]}` : marker.trimEnd();
        const restLines = lines.slice(1).map((l) => (l.length > 0 ? `${indent}${l}` : ""));
        parts.push([firstLine, ...restLines].join("\n"));
      } else {
        const sep = isListNodeType(child.type) ? "\n" : "\n\n";
        const indented = rendered
          .split("\n")
          .map((l) => (l.length > 0 ? `${indent}${l}` : ""))
          .join("\n");
        parts.push(sep + indented);
      }
    }
    return parts.join("");
  });

  return renderedItems.join(isLoose ? "\n\n" : "\n");
}

function serializeTable(tableNode: RichNodeJSON): string {
  const rows = tableNode.content ?? [];
  if (rows.length === 0) return "";

  const headerRow = rows[0];
  const headerCells = headerRow.content ?? [];
  const colCount = headerCells.length;
  if (colCount === 0) return "";

  const aligns: TableAlign[] = headerCells.map((cell) => {
    const a = cell.attrs?.align;
    if (a === "left" || a === "center" || a === "right") return a;
    return null;
  });

  const formatRow = (rowNode: RichNodeJSON): string => {
    const cells = rowNode.content ?? [];
    const serialized = Array.from({ length: colCount }, (_, idx) => {
      const cell = cells[idx];
      if (!cell) return "";
      const cellText = serializeTableCellContent(cell);
      return escapeTablePipes(cellText);
    });
    return `| ${serialized.join(" | ")} |`;
  };

  const delimCells = aligns.map((align) => {
    if (align === "left") return ":---";
    if (align === "center") return ":---:";
    if (align === "right") return "---:";
    return "---";
  });

  const out: string[] = [];
  out.push(formatRow(headerRow));
  out.push(`| ${delimCells.join(" | ")} |`);
  for (let r = 1; r < rows.length; r += 1) {
    out.push(formatRow(rows[r]));
  }
  return out.join("\n");
}

function serializeTableCellContent(cell: RichNodeJSON): string {
  const children = cell.content ?? [];
  if (children.length === 0) return "";
  return children
    .map((child) => serializeBlock(child).replace(/\n/g, " "))
    .join(" ")
    .trim();
}

/**
 * Escape raw `|` characters in a table cell outside inline code and inline math.
 */
function escapeTablePipes(text: string): string {
  let out = "";
  let i = 0;
  let inCodeTicks = 0;
  let inMath = false;

  while (i < text.length) {
    const ch = text[i];

    if (inCodeTicks === 0 && ch === "\\" && i + 1 < text.length) {
      out += ch + text[i + 1];
      i += 2;
      continue;
    }

    if (!inMath && ch === "`") {
      let ticks = 0;
      while (i + ticks < text.length && text[i + ticks] === "`") {
        ticks += 1;
      }
      if (inCodeTicks === 0) {
        inCodeTicks = ticks;
      } else if (inCodeTicks === ticks) {
        inCodeTicks = 0;
      }
      out += text.slice(i, i + ticks);
      i += ticks;
      continue;
    }

    if (inCodeTicks === 0 && ch === "$" && text[i + 1] !== "$") {
      if (!inMath) {
        if (!isWhitespace(text[i + 1])) inMath = true;
      } else {
        if (!isWhitespace(text[i - 1])) inMath = false;
      }
      out += ch;
      i += 1;
      continue;
    }

    if (inCodeTicks === 0 && !inMath && ch === "|") {
      out += "\\|";
      i += 1;
      continue;
    }

    out += ch;
    i += 1;
  }

  return out;
}

// ============================================================================
// Inline Serializer
// ============================================================================

const MARK_ORDER: Record<string, number> = {
  link: 1,
  strike: 2,
  highlight: 3,
  bold: 4,
  italic: 5,
  code: 6,
};

function sortMarks(marks: RichMarkJSON[] | undefined): RichMarkJSON[] {
  if (!marks || marks.length === 0) return [];
  return [...marks].sort(
    (a, b) => (MARK_ORDER[a.type] ?? 50) - (MARK_ORDER[b.type] ?? 50),
  );
}

function sameMark(a: RichMarkJSON, b: RichMarkJSON): boolean {
  if (a.type !== b.type) return false;
  return JSON.stringify(a.attrs ?? null) === JSON.stringify(b.attrs ?? null);
}

function markOpenToken(mark: RichMarkJSON): string {
  switch (mark.type) {
    case "bold":
      return "**";
    case "italic":
      return "*";
    case "strike":
      return "~~";
    case "highlight":
      return "==";
    case "link":
      return "[";
    default:
      return "";
  }
}

function markCloseToken(mark: RichMarkJSON): string {
  switch (mark.type) {
    case "bold":
      return "**";
    case "italic":
      return "*";
    case "strike":
      return "~~";
    case "highlight":
      return "==";
    case "link": {
      const href = typeof mark.attrs?.href === "string" ? mark.attrs.href : "";
      const title = typeof mark.attrs?.title === "string" && mark.attrs.title.length > 0
        ? ` "${mark.attrs.title.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`
        : "";
      return `](${href}${title})`;
    }
    default:
      return "";
  }
}

function serializeInlineCode(code: string): string {
  const maxTicks = longestBacktickRun(code);
  const delim = "`".repeat(maxTicks + 1);
  const needsSpacePad =
    code.startsWith("`") ||
    code.endsWith("`") ||
    (code.startsWith(" ") && code.endsWith(" ") && code.trim().length > 0);
  return needsSpacePad ? `${delim} ${code} ${delim}` : `${delim}${code}${delim}`;
}

/**
 * Escape `$` in plain text if leaving it unescaped could falsely parse as
 * inline math `$...$`. Escapes both the opening and closing `$` of any
 * accidental pair and repeats until no unescaped `$` can form a math span.
 */
function escapePlainTextDollars(text: string): string {
  if (!text.includes("$")) return text;
  let result = text;
  for (let pass = 0; pass < 8; pass += 1) {
    let changed = false;
    let out = "";
    let i = 0;
    while (i < result.length) {
      const ch = result[i];
      if (ch === "\\" && i + 1 < result.length) {
        out += ch + result[i + 1];
        i += 2;
        continue;
      }
      if (ch === "$" && result[i + 1] !== "$") {
        const closeIdx = findClosingInlineMath(result, i);
        if (closeIdx !== -1) {
          out += "\\$" + result.slice(i + 1, closeIdx) + "\\$";
          i = closeIdx + 1;
          changed = true;
          continue;
        }
      }
      out += ch;
      i += 1;
    }
    result = out;
    if (!changed) break;
  }
  return result;
}

function serializeInlineNodes(nodes: RichNodeJSON[]): string {
  if (nodes.length === 0) return "";

  let out = "";
  const activeMarks: RichMarkJSON[] = [];

  const closeTo = (targetLen: number) => {
    while (activeMarks.length > targetLen) {
      const m = activeMarks.pop()!;
      out += markCloseToken(m);
    }
  };

  for (let idx = 0; idx < nodes.length; idx += 1) {
    const node = nodes[idx];
    if (node.type === "text") {
      const text = node.text ?? "";
      if (text.length === 0) continue;

      const sorted = sortMarks(node.marks);
      const hasCode = sorted.some((m) => m.type === "code");
      const outerMarks = sorted.filter((m) => m.type !== "code");

      // Find shared prefix with currently active marks
      let shared = 0;
      while (
        shared < activeMarks.length &&
        shared < outerMarks.length &&
        sameMark(activeMarks[shared], outerMarks[shared])
      ) {
        shared += 1;
      }

      closeTo(shared);

      if (hasCode) {
        for (let k = shared; k < outerMarks.length; k += 1) {
          activeMarks.push(outerMarks[k]);
          out += markOpenToken(outerMarks[k]);
        }
        out += serializeInlineCode(text);
        continue;
      }

      // Determine how many outerMarks will remain open into the next text node
      const nextNode = nodes[idx + 1];
      const nextOuterMarks =
        nextNode && nextNode.type === "text" && (nextNode.text?.length ?? 0) > 0
          ? sortMarks(nextNode.marks).filter((m) => m.type !== "code")
          : [];
      let nextShared = 0;
      while (
        nextShared < outerMarks.length &&
        nextShared < nextOuterMarks.length &&
        sameMark(outerMarks[nextShared], nextOuterMarks[nextShared])
      ) {
        nextShared += 1;
      }

      const openingNewMarks = outerMarks.length > shared;
      const closingMarksHere = outerMarks.length > nextShared;

      const leadingSpaces = openingNewMarks ? (text.match(/^[ \t]+/)?.[0] ?? "") : "";
      const trailingSpaces = closingMarksHere ? (text.match(/[ \t]+$/)?.[0] ?? "") : "";
      const coreEnd =
        trailingSpaces.length > 0 ? text.length - trailingSpaces.length : text.length;
      const core = leadingSpaces.length <= coreEnd ? text.slice(leadingSpaces.length, coreEnd) : "";

      if (openingNewMarks && core.length === 0) {
        // Whitespace-only text with newly opened marks: emit outside marks
        out += text;
        continue;
      }

      if (leadingSpaces.length > 0) {
        out += leadingSpaces;
      }
      for (let k = shared; k < outerMarks.length; k += 1) {
        activeMarks.push(outerMarks[k]);
        out += markOpenToken(outerMarks[k]);
      }
      out += escapePlainTextDollars(core);
      if (trailingSpaces.length > 0) {
        closeTo(nextShared);
        out += trailingSpaces;
      }
      continue;
    }

    // Non-text inline nodes close any open formatting marks first
    closeTo(0);

    if (node.type === "inlineMath") {
      const latex = String(node.attrs?.latex ?? "");
      out += `$${latex}$`;
      continue;
    }

    if (node.type === "inlineTag") {
      const tag = String(node.attrs?.tag ?? "").trim();
      if (tag) out += `#${tag}`;
      continue;
    }

    if (node.type === "hardBreak") {
      out += "\\\n";
      continue;
    }

    if (node.type === "image") {
      const src = typeof node.attrs?.src === "string" ? node.attrs.src : "";
      const alt = typeof node.attrs?.alt === "string" ? node.attrs.alt : "";
      const title = typeof node.attrs?.title === "string" && node.attrs.title.length > 0
        ? ` "${node.attrs.title.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`
        : "";
      const width = typeof node.attrs?.width === "string" && node.attrs.width.trim().length > 0
        ? `{width=${node.attrs.width.trim()}}`
        : "";
      out += `![${alt}](${src}${title})${width}`;
      continue;
    }
  }

  closeTo(0);
  return out;
}
