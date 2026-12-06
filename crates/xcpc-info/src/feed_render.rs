//! Render stage of the feed reader (`docs/specs/9d-convergence.md` §4.2): an article's sanitized
//! Markdown (`content_md`) as the block tree NSH's `TextView` shows, through the same mapping as
//! the wiki reader (`wiki_render`), with the differences an article needs:
//!
//! - a leading title is kept (it is the article's own text, not a repeat of the reader's header);
//! - links resolve against the article's URL, and only `http(s)` ones stay links;
//! - the body is not split into H2/H3 sections;
//! - every image is a placeholder card (`blockedImage`): the reader never fetches remote images;
//! - raw HTML left in the Markdown is prose (`vector<int>`), not markup.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::security::resolve_and_validate_external_url;
use crate::wiki_render::{
    RENDER_NODE_BLOCKED_IMAGE, RenderBlock, RenderCell, RenderFootnote, RenderInline,
    RenderListItem, render_blocks,
};

/// An article ready for the reader (`TextViewDocument`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedRenderDoc {
    pub blocks: Vec<RenderBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footnotes: Vec<RenderFootnote>,
}

/// Builds the reader's document from an article's sanitized Markdown; `article_url` is the base
/// for relative links and images.
pub fn render_feed_markdown(content_md: &str, article_url: Option<&str>) -> FeedRenderDoc {
    let base = article_url.and_then(|u| Url::parse(u.trim()).ok());
    let (blocks, footnotes) = render_blocks(content_md, true, true);
    let ctx = Ctx {
        base: base.as_ref(),
        local_images: false,
    };
    FeedRenderDoc {
        blocks: ctx.blocks(blocks),
        footnotes: footnotes
            .into_iter()
            .map(|f| RenderFootnote {
                children: ctx.blocks(f.children),
                ..f
            })
            .collect(),
    }
}

/// Builds a note's document (Phase 10 §4.2): like an article, except that images under the
/// note's own `assets/` stay images (the app loads them from `notes/assets/`), and single
/// newlines stay line breaks.
pub fn render_note_markdown(body_md: &str) -> FeedRenderDoc {
    let (blocks, footnotes) = render_blocks(body_md, true, true);
    let ctx = Ctx {
        base: None,
        local_images: true,
    };
    FeedRenderDoc {
        blocks: ctx.blocks(blocks),
        footnotes: footnotes
            .into_iter()
            .map(|f| RenderFootnote {
                children: ctx.blocks(f.children),
                ..f
            })
            .collect(),
    }
}

/// `assets/<name>` with a plain file name (no scheme, no `..`, no sub-directories).
fn is_note_asset(src: &str) -> bool {
    src.strip_prefix("assets/")
        .or_else(|| src.strip_prefix("./assets/"))
        .is_some_and(|name| {
            !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
        })
}

struct Ctx<'a> {
    base: Option<&'a Url>,
    local_images: bool,
}

impl Ctx<'_> {
    fn blocks(&self, blocks: Vec<RenderBlock>) -> Vec<RenderBlock> {
        blocks.into_iter().map(|b| self.block(b)).collect()
    }

    fn block(&self, block: RenderBlock) -> RenderBlock {
        match block {
            RenderBlock::Paragraph { content } => RenderBlock::Paragraph {
                content: self.inlines(content),
            },
            RenderBlock::Heading { level, content, .. } => RenderBlock::Heading {
                level,
                content: self.inlines(content),
                anchor: None,
            },
            RenderBlock::Blockquote { children, alert } => RenderBlock::Blockquote {
                children: self.blocks(children),
                alert,
            },
            RenderBlock::List {
                ordered,
                start,
                loose,
                items,
            } => RenderBlock::List {
                ordered,
                start,
                loose,
                items: items
                    .into_iter()
                    .map(|it| RenderListItem {
                        checked: it.checked,
                        children: self.blocks(it.children),
                    })
                    .collect(),
            },
            RenderBlock::Table { align, head, rows } => RenderBlock::Table {
                align,
                head: self.cells(head),
                rows: rows.into_iter().map(|r| self.cells(r)).collect(),
            },
            RenderBlock::Details {
                open,
                summary,
                children,
            } => RenderBlock::Details {
                open,
                summary: self.inlines(summary),
                children: self.blocks(children),
            },
            RenderBlock::Custom {
                name,
                attributes,
                children,
            } => RenderBlock::Custom {
                name,
                attributes,
                children: self.blocks(children),
            },
            other => other,
        }
    }

    fn cells(&self, cells: Vec<RenderCell>) -> Vec<RenderCell> {
        cells
            .into_iter()
            .map(|c| RenderCell {
                content: self.inlines(c.content),
            })
            .collect()
    }

    fn inlines(&self, content: Vec<RenderInline>) -> Vec<RenderInline> {
        let mut out = Vec::with_capacity(content.len());
        for node in content {
            match node {
                RenderInline::Link { url, content } => {
                    let content = self.inlines(content);
                    match resolve_and_validate_external_url(&url, self.base) {
                        Some(url) => out.push(RenderInline::Link { url, content }),
                        // Not a web link (`javascript:`, a bare fragment without a base, ...):
                        // its text stays, the link goes.
                        None => out.extend(content),
                    }
                }
                RenderInline::Image { src, alt } if self.local_images && is_note_asset(&src) => {
                    let src = src.trim_start_matches("./").to_owned();
                    out.push(RenderInline::Image { src, alt });
                }
                RenderInline::Image { src, alt } => {
                    let mut attributes = BTreeMap::new();
                    attributes.insert("label".to_string(), alt);
                    if let Some(url) = resolve_and_validate_external_url(&src, self.base) {
                        attributes.insert("url".to_string(), url);
                    }
                    out.push(RenderInline::Custom {
                        name: RENDER_NODE_BLOCKED_IMAGE.to_string(),
                        attributes,
                    });
                }
                RenderInline::Strong { content } => out.push(RenderInline::Strong {
                    content: self.inlines(content),
                }),
                RenderInline::Emphasis { content } => out.push(RenderInline::Emphasis {
                    content: self.inlines(content),
                }),
                RenderInline::Strikethrough { content } => out.push(RenderInline::Strikethrough {
                    content: self.inlines(content),
                }),
                RenderInline::Superscript { content } => out.push(RenderInline::Superscript {
                    content: self.inlines(content),
                }),
                RenderInline::Subscript { content } => out.push(RenderInline::Subscript {
                    content: self.inlines(content),
                }),
                RenderInline::Highlight { content } => out.push(RenderInline::Highlight {
                    content: self.inlines(content),
                }),
                other => out.push(other),
            }
        }
        out
    }
}
