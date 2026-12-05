//! Rich-text document model used by the Quick Look preview. Preserves headings, paragraph
//! emphasis / indentation and tables so previews resemble the source layout instead of showing a
//! flat stream of text.

/// A single styled run inside a paragraph.
#[derive(Clone, Debug, Default)]
pub(crate) struct TextRun {
    pub(crate) text: String,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
}

impl TextRun {
    pub(crate) fn plain(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// A block in the document flow.
#[derive(Clone, Debug)]
pub(crate) enum DocBlock {
    /// Heading with a 1-based level; level 1 is the largest.
    Heading { text: String, level: u8 },
    /// A paragraph made of styled runs. `indent` is the list / nesting depth.
    Paragraph { runs: Vec<TextRun>, indent: u8 },
    /// A table with rows of cells.
    Table { rows: Vec<Vec<String>> },
}

impl DocBlock {
    /// Drop all content, used once the byte budget is exhausted.
    pub(crate) fn clear(&mut self) {
        match self {
            Self::Heading { text, .. } => text.clear(),
            Self::Paragraph { runs, .. } => runs.clear(),
            Self::Table { rows } => rows.clear(),
        }
    }

    /// Truncate every text field to the shared byte budget; return the bytes consumed so far.
    pub(crate) fn truncate_at(&mut self, budget: usize) -> usize {
        let mut used = 0;
        match self {
            Self::Heading { text, .. } => {
                used += text.len();
                truncate_utf8(text, budget);
            }
            Self::Paragraph { runs, .. } => {
                for run in runs {
                    used += run.text.len();
                    truncate_utf8(&mut run.text, budget.saturating_sub(used));
                }
            }
            Self::Table { rows } => {
                for row in rows {
                    for cell in row {
                        used += cell.len();
                        truncate_utf8(cell, budget.saturating_sub(used));
                    }
                }
            }
        }
        used
    }
}

fn truncate_utf8(text: &mut String, limit: usize) {
    if text.len() <= limit {
        return;
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}

/// A titled section of a document (e.g. a worksheet or a slide).
#[derive(Clone, Debug)]
pub(crate) struct DocumentSection {
    pub(crate) title: String,
    pub(crate) blocks: Vec<DocBlock>,
}

impl DocumentSection {
    pub(crate) fn new(title: String) -> Self {
        Self {
            title,
            blocks: Vec::new(),
        }
    }

    /// Append a plain paragraph, collapsing empty text.
    pub(crate) fn push_paragraph(&mut self, text: String) {
        if text.trim().is_empty() {
            return;
        }
        self.blocks.push(DocBlock::Paragraph {
            runs: vec![TextRun::plain(text)],
            indent: 0,
        });
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}
