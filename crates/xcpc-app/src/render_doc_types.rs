//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]` / `JsValue`) for rendered Markdown
//! documents (`xcpc_info::FeedRenderDoc`, matching `nsh/base`'s `TextViewDocument`).
//!
//! Shared across Notes, Snippets, and (in Batch 4) Info/Wiki readers so rendered documents
//! cross the native NSH bridge directly with zero `JSON.parse`.

use std::collections::BTreeMap;

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};
use xcpc_info::wiki_render::{RenderCell, RenderListItem};
use xcpc_info::{FeedRenderDoc, RenderBlock, RenderFootnote, RenderInline};

#[cfg(feature = "nsh")]
use crate::types::{read_opt_field, write_opt_field};

fn u32_sat(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

#[cfg(feature = "nsh")]
fn read_req_field<T: JsValue>(obj: JsIn<'_>, key: &str) -> Result<T, PropError> {
    let field = obj.field(key)?;
    T::from_js(field.get()).map_err(|e| PropError(format!("`{key}`: {e}")))
}

#[cfg(feature = "nsh")]
fn write_req_field<T: JsValue>(
    host: &dyn JsHost,
    obj: nsh_core::element::JsRaw,
    key: &str,
    val: &T,
) -> Result<(), PropError> {
    host.set_field(obj, key, val.to_js(host)?.into_raw())
}

/// Rendered Markdown document compatible with `nsh/base`'s `TextViewDocument`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct FeedRenderDocJs {
    pub blocks: Vec<RenderBlockJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub footnotes: Option<Vec<RenderFootnoteJs>>,
}

impl From<FeedRenderDoc> for FeedRenderDocJs {
    fn from(doc: FeedRenderDoc) -> Self {
        let footnotes = if doc.footnotes.is_empty() {
            None
        } else {
            Some(
                doc.footnotes
                    .into_iter()
                    .map(RenderFootnoteJs::from)
                    .collect(),
            )
        };
        Self {
            blocks: doc.blocks.into_iter().map(RenderBlockJs::from).collect(),
            footnotes,
        }
    }
}

/// Result of `notes_render_markdown`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RenderDocResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub doc: Option<FeedRenderDocJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl RenderDocResultJs {
    pub fn ok(doc: FeedRenderDocJs) -> Self {
        Self {
            ok: true,
            doc: Some(doc),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            doc: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// A footnote (`TextViewFootnote`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RenderFootnoteJs {
    pub label: String,
    pub index: u32,
    pub children: Vec<RenderBlockJs>,
}

impl From<RenderFootnote> for RenderFootnoteJs {
    fn from(f: RenderFootnote) -> Self {
        Self {
            label: f.label,
            index: u32_sat(f.index),
            children: f.children.into_iter().map(RenderBlockJs::from).collect(),
        }
    }
}

/// A list item (`TextViewListItem`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RenderListItemJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub checked: Option<bool>,
    pub children: Vec<RenderBlockJs>,
}

impl From<RenderListItem> for RenderListItemJs {
    fn from(it: RenderListItem) -> Self {
        Self {
            checked: it.checked,
            children: it.children.into_iter().map(RenderBlockJs::from).collect(),
        }
    }
}

/// A table cell (`TextViewCell`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RenderCellJs {
    pub content: Vec<RenderInlineJs>,
}

impl From<RenderCell> for RenderCellJs {
    fn from(c: RenderCell) -> Self {
        Self {
            content: c.content.into_iter().map(RenderInlineJs::from).collect(),
        }
    }
}

/// A rendered block node (`TextViewBlock`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderBlockJs {
    Paragraph {
        content: Vec<RenderInlineJs>,
    },
    Heading {
        level: u32,
        content: Vec<RenderInlineJs>,
        anchor: Option<String>,
    },
    Blockquote {
        children: Vec<RenderBlockJs>,
        alert: Option<String>,
    },
    List {
        ordered: bool,
        start: Option<u32>,
        loose: bool,
        items: Vec<RenderListItemJs>,
    },
    CodeBlock {
        id: String,
        language: Option<String>,
        code: String,
    },
    Math {
        tex: String,
    },
    Table {
        align: Vec<String>,
        head: Vec<RenderCellJs>,
        rows: Vec<Vec<RenderCellJs>>,
    },
    Rule,
    Details {
        open: bool,
        summary: Vec<RenderInlineJs>,
        children: Vec<RenderBlockJs>,
    },
    Custom {
        name: String,
        attributes: BTreeMap<String, String>,
        children: Vec<RenderBlockJs>,
    },
}

impl From<RenderBlock> for RenderBlockJs {
    fn from(b: RenderBlock) -> Self {
        match b {
            RenderBlock::Paragraph { content } => Self::Paragraph {
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderBlock::Heading {
                level,
                content,
                anchor,
            } => Self::Heading {
                level: u32::from(level),
                content: content.into_iter().map(RenderInlineJs::from).collect(),
                anchor,
            },
            RenderBlock::Blockquote { children, alert } => Self::Blockquote {
                children: children.into_iter().map(RenderBlockJs::from).collect(),
                alert,
            },
            RenderBlock::List {
                ordered,
                start,
                loose,
                items,
            } => Self::List {
                ordered,
                start: start.map(|n| u32::try_from(n).unwrap_or(u32::MAX)),
                loose,
                items: items.into_iter().map(RenderListItemJs::from).collect(),
            },
            RenderBlock::CodeBlock { id, language, code } => Self::CodeBlock { id, language, code },
            RenderBlock::Math { tex } => Self::Math { tex },
            RenderBlock::Table { align, head, rows } => Self::Table {
                align,
                head: head.into_iter().map(RenderCellJs::from).collect(),
                rows: rows
                    .into_iter()
                    .map(|r| r.into_iter().map(RenderCellJs::from).collect())
                    .collect(),
            },
            RenderBlock::Rule => Self::Rule,
            RenderBlock::Details {
                open,
                summary,
                children,
            } => Self::Details {
                open,
                summary: summary.into_iter().map(RenderInlineJs::from).collect(),
                children: children.into_iter().map(RenderBlockJs::from).collect(),
            },
            RenderBlock::Custom {
                name,
                attributes,
                children,
            } => Self::Custom {
                name,
                attributes,
                children: children.into_iter().map(RenderBlockJs::from).collect(),
            },
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for RenderBlockJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("RenderBlockJs", |types| {
            let inline_ty = RenderInlineJs::ts_type(types);
            let list_item_ty = RenderListItemJs::ts_type(types);
            let cell_ty = RenderCellJs::ts_type(types);
            format!(
                "export type RenderBlockJs =\n  \
  | {{ type: \"paragraph\"; content: {inline_ty}[] }}\n  \
  | {{ type: \"heading\"; level: 1 | 2 | 3 | 4 | 5 | 6; content: {inline_ty}[]; anchor?: string }}\n  \
  | {{ type: \"blockquote\"; children: RenderBlockJs[]; alert?: \"note\" | \"tip\" | \"important\" | \"warning\" | \"caution\" }}\n  \
  | {{ type: \"list\"; ordered?: boolean; start?: number; loose?: boolean; items: {list_item_ty}[] }}\n  \
  | {{ type: \"codeBlock\"; id: string; language?: string; code: string }}\n  \
  | {{ type: \"math\"; tex: string }}\n  \
  | {{ type: \"table\"; align: (\"left\" | \"center\" | \"right\" | \"none\")[]; head: {cell_ty}[]; rows: {cell_ty}[][] }}\n  \
  | {{ type: \"rule\" }}\n  \
  | {{ type: \"details\"; open: boolean; summary: {inline_ty}[]; children: RenderBlockJs[] }}\n  \
  | {{ type: \"custom\"; name: string; attributes?: Record<string, string>; children?: RenderBlockJs[] }};"
            )
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("a RenderBlockJs object"));
        }
        let kind: String = read_req_field(value, "type")?;
        match kind.as_str() {
            "paragraph" => Ok(Self::Paragraph {
                content: read_req_field(value, "content")?,
            }),
            "heading" => Ok(Self::Heading {
                level: read_req_field(value, "level")?,
                content: read_req_field(value, "content")?,
                anchor: read_opt_field(value, "anchor")?,
            }),
            "blockquote" => Ok(Self::Blockquote {
                children: read_req_field(value, "children")?,
                alert: read_opt_field(value, "alert")?,
            }),
            "list" => Ok(Self::List {
                ordered: read_opt_field::<bool>(value, "ordered")?.unwrap_or(false),
                start: read_opt_field(value, "start")?,
                loose: read_opt_field::<bool>(value, "loose")?.unwrap_or(false),
                items: read_req_field(value, "items")?,
            }),
            "codeBlock" => Ok(Self::CodeBlock {
                id: read_req_field(value, "id")?,
                language: read_opt_field(value, "language")?,
                code: read_req_field(value, "code")?,
            }),
            "math" => Ok(Self::Math {
                tex: read_req_field(value, "tex")?,
            }),
            "table" => Ok(Self::Table {
                align: read_req_field(value, "align")?,
                head: read_req_field(value, "head")?,
                rows: read_req_field(value, "rows")?,
            }),
            "rule" => Ok(Self::Rule),
            "details" => Ok(Self::Details {
                open: read_req_field(value, "open")?,
                summary: read_req_field(value, "summary")?,
                children: read_req_field(value, "children")?,
            }),
            "custom" => Ok(Self::Custom {
                name: read_req_field(value, "name")?,
                attributes: read_opt_field(value, "attributes")?.unwrap_or_default(),
                children: read_opt_field(value, "children")?.unwrap_or_default(),
            }),
            other => Err(PropError(format!("unknown RenderBlockJs type: {other:?}"))),
        }
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        match self {
            Self::Paragraph { content } => {
                write_req_field(host, obj, "type", &"paragraph".to_owned())?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Heading {
                level,
                content,
                anchor,
            } => {
                write_req_field(host, obj, "type", &"heading".to_owned())?;
                write_req_field(host, obj, "level", level)?;
                write_req_field(host, obj, "content", content)?;
                write_opt_field(host, obj, "anchor", anchor)?;
            }
            Self::Blockquote { children, alert } => {
                write_req_field(host, obj, "type", &"blockquote".to_owned())?;
                write_req_field(host, obj, "children", children)?;
                write_opt_field(host, obj, "alert", alert)?;
            }
            Self::List {
                ordered,
                start,
                loose,
                items,
            } => {
                write_req_field(host, obj, "type", &"list".to_owned())?;
                if *ordered {
                    write_req_field(host, obj, "ordered", ordered)?;
                }
                write_opt_field(host, obj, "start", start)?;
                if *loose {
                    write_req_field(host, obj, "loose", loose)?;
                }
                write_req_field(host, obj, "items", items)?;
            }
            Self::CodeBlock { id, language, code } => {
                write_req_field(host, obj, "type", &"codeBlock".to_owned())?;
                write_req_field(host, obj, "id", id)?;
                write_opt_field(host, obj, "language", language)?;
                write_req_field(host, obj, "code", code)?;
            }
            Self::Math { tex } => {
                write_req_field(host, obj, "type", &"math".to_owned())?;
                write_req_field(host, obj, "tex", tex)?;
            }
            Self::Table { align, head, rows } => {
                write_req_field(host, obj, "type", &"table".to_owned())?;
                write_req_field(host, obj, "align", align)?;
                write_req_field(host, obj, "head", head)?;
                write_req_field(host, obj, "rows", rows)?;
            }
            Self::Rule => {
                write_req_field(host, obj, "type", &"rule".to_owned())?;
            }
            Self::Details {
                open,
                summary,
                children,
            } => {
                write_req_field(host, obj, "type", &"details".to_owned())?;
                write_req_field(host, obj, "open", open)?;
                write_req_field(host, obj, "summary", summary)?;
                write_req_field(host, obj, "children", children)?;
            }
            Self::Custom {
                name,
                attributes,
                children,
            } => {
                write_req_field(host, obj, "type", &"custom".to_owned())?;
                write_req_field(host, obj, "name", name)?;
                if !attributes.is_empty() {
                    write_req_field(host, obj, "attributes", attributes)?;
                }
                if !children.is_empty() {
                    write_req_field(host, obj, "children", children)?;
                }
            }
        }
        Ok(owned)
    }
}

/// A rendered inline node (`TextViewInline`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderInlineJs {
    Text {
        text: String,
    },
    Strong {
        content: Vec<RenderInlineJs>,
    },
    Emphasis {
        content: Vec<RenderInlineJs>,
    },
    Strikethrough {
        content: Vec<RenderInlineJs>,
    },
    Superscript {
        content: Vec<RenderInlineJs>,
    },
    Subscript {
        content: Vec<RenderInlineJs>,
    },
    Highlight {
        content: Vec<RenderInlineJs>,
    },
    Code {
        code: String,
    },
    Keyboard {
        text: String,
    },
    Link {
        url: String,
        content: Vec<RenderInlineJs>,
    },
    Image {
        src: String,
        alt: String,
    },
    Math {
        tex: String,
    },
    Break,
    FootnoteReference {
        label: String,
        index: u32,
    },
    Custom {
        name: String,
        attributes: BTreeMap<String, String>,
    },
}

impl From<RenderInline> for RenderInlineJs {
    fn from(i: RenderInline) -> Self {
        match i {
            RenderInline::Text { text } => Self::Text { text },
            RenderInline::Strong { content } => Self::Strong {
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderInline::Emphasis { content } => Self::Emphasis {
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderInline::Strikethrough { content } => Self::Strikethrough {
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderInline::Superscript { content } => Self::Superscript {
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderInline::Subscript { content } => Self::Subscript {
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderInline::Highlight { content } => Self::Highlight {
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderInline::Code { code } => Self::Code { code },
            RenderInline::Keyboard { text } => Self::Keyboard { text },
            RenderInline::Link { url, content } => Self::Link {
                url,
                content: content.into_iter().map(RenderInlineJs::from).collect(),
            },
            RenderInline::Image { src, alt } => Self::Image { src, alt },
            RenderInline::Math { tex } => Self::Math { tex },
            RenderInline::Break => Self::Break,
            RenderInline::FootnoteReference { label, index } => Self::FootnoteReference {
                label,
                index: u32_sat(index),
            },
            RenderInline::Custom { name, attributes } => Self::Custom { name, attributes },
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for RenderInlineJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("RenderInlineJs", |_| {
            "export type RenderInlineJs =\n  \
  | { type: \"text\"; text: string }\n  \
  | { type: \"strong\"; content: RenderInlineJs[] }\n  \
  | { type: \"emphasis\"; content: RenderInlineJs[] }\n  \
  | { type: \"strikethrough\"; content: RenderInlineJs[] }\n  \
  | { type: \"superscript\"; content: RenderInlineJs[] }\n  \
  | { type: \"subscript\"; content: RenderInlineJs[] }\n  \
  | { type: \"highlight\"; content: RenderInlineJs[] }\n  \
  | { type: \"code\"; code: string }\n  \
  | { type: \"keyboard\"; text: string }\n  \
  | { type: \"link\"; url: string; content: RenderInlineJs[] }\n  \
  | { type: \"image\"; src: string; alt?: string }\n  \
  | { type: \"math\"; tex: string }\n  \
  | { type: \"break\" }\n  \
  | { type: \"footnoteReference\"; label: string; index: number }\n  \
  | { type: \"custom\"; name: string; attributes?: Record<string, string> };"
                .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("a RenderInlineJs object"));
        }
        let kind: String = read_req_field(value, "type")?;
        match kind.as_str() {
            "text" => Ok(Self::Text {
                text: read_req_field(value, "text")?,
            }),
            "strong" => Ok(Self::Strong {
                content: read_req_field(value, "content")?,
            }),
            "emphasis" => Ok(Self::Emphasis {
                content: read_req_field(value, "content")?,
            }),
            "strikethrough" => Ok(Self::Strikethrough {
                content: read_req_field(value, "content")?,
            }),
            "superscript" => Ok(Self::Superscript {
                content: read_req_field(value, "content")?,
            }),
            "subscript" => Ok(Self::Subscript {
                content: read_req_field(value, "content")?,
            }),
            "highlight" => Ok(Self::Highlight {
                content: read_req_field(value, "content")?,
            }),
            "code" => Ok(Self::Code {
                code: read_req_field(value, "code")?,
            }),
            "keyboard" => Ok(Self::Keyboard {
                text: read_req_field(value, "text")?,
            }),
            "link" => Ok(Self::Link {
                url: read_req_field(value, "url")?,
                content: read_req_field(value, "content")?,
            }),
            "image" => Ok(Self::Image {
                src: read_req_field(value, "src")?,
                alt: read_opt_field::<String>(value, "alt")?.unwrap_or_default(),
            }),
            "math" => Ok(Self::Math {
                tex: read_req_field(value, "tex")?,
            }),
            "break" => Ok(Self::Break),
            "footnoteReference" => Ok(Self::FootnoteReference {
                label: read_req_field(value, "label")?,
                index: read_req_field(value, "index")?,
            }),
            "custom" => Ok(Self::Custom {
                name: read_req_field(value, "name")?,
                attributes: read_opt_field(value, "attributes")?.unwrap_or_default(),
            }),
            other => Err(PropError(format!("unknown RenderInlineJs type: {other:?}"))),
        }
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        match self {
            Self::Text { text } => {
                write_req_field(host, obj, "type", &"text".to_owned())?;
                write_req_field(host, obj, "text", text)?;
            }
            Self::Strong { content } => {
                write_req_field(host, obj, "type", &"strong".to_owned())?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Emphasis { content } => {
                write_req_field(host, obj, "type", &"emphasis".to_owned())?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Strikethrough { content } => {
                write_req_field(host, obj, "type", &"strikethrough".to_owned())?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Superscript { content } => {
                write_req_field(host, obj, "type", &"superscript".to_owned())?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Subscript { content } => {
                write_req_field(host, obj, "type", &"subscript".to_owned())?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Highlight { content } => {
                write_req_field(host, obj, "type", &"highlight".to_owned())?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Code { code } => {
                write_req_field(host, obj, "type", &"code".to_owned())?;
                write_req_field(host, obj, "code", code)?;
            }
            Self::Keyboard { text } => {
                write_req_field(host, obj, "type", &"keyboard".to_owned())?;
                write_req_field(host, obj, "text", text)?;
            }
            Self::Link { url, content } => {
                write_req_field(host, obj, "type", &"link".to_owned())?;
                write_req_field(host, obj, "url", url)?;
                write_req_field(host, obj, "content", content)?;
            }
            Self::Image { src, alt } => {
                write_req_field(host, obj, "type", &"image".to_owned())?;
                write_req_field(host, obj, "src", src)?;
                if !alt.is_empty() {
                    write_req_field(host, obj, "alt", alt)?;
                }
            }
            Self::Math { tex } => {
                write_req_field(host, obj, "type", &"math".to_owned())?;
                write_req_field(host, obj, "tex", tex)?;
            }
            Self::Break => {
                write_req_field(host, obj, "type", &"break".to_owned())?;
            }
            Self::FootnoteReference { label, index } => {
                write_req_field(host, obj, "type", &"footnoteReference".to_owned())?;
                write_req_field(host, obj, "label", label)?;
                write_req_field(host, obj, "index", index)?;
            }
            Self::Custom { name, attributes } => {
                write_req_field(host, obj, "type", &"custom".to_owned())?;
                write_req_field(host, obj, "name", name)?;
                if !attributes.is_empty() {
                    write_req_field(host, obj, "attributes", attributes)?;
                }
            }
        }
        Ok(owned)
    }
}
