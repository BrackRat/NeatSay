//! Rewriting selected text by voice: which selections qualify, what the capsule
//! is told about them, and how the model's answer becomes the replacement.
//!
//! The selection is read at the hotkey press (platform::read_selection); the
//! speech is then an instruction, not text to type. Questions are treated as
//! instructions too: answering them is left for a later local agent (ACP).

use crate::models::RewriteInfo;
use crate::platform::{Selection, SelectionTarget};

/// Longer selections are not rewritten: slow and costly, and rarely meant.
pub const MAX_CHARS: usize = 4000;
/// The capsule only shows the ends of a selection; this much of each is sent.
const EXCERPT_END: usize = 60;
/// UIA's stand-in for an embedded object (image, attachment, some mentions).
const OBJECT: char = '\u{FFFC}';

/// A rewrite in progress: the selected text, and where to put the result back
/// (`None` when it is redone from history, which never pastes).
#[derive(Debug, Clone)]
pub struct RewriteJob {
    pub source: String,
    pub target: Option<SelectionTarget>,
}

/// Why a selection is not rewritten even though one was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    TooLong,
    HasObjects,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::TooLong => "选中内容太长，暂不支持修改",
            Refusal::HasObjects => "选中内容含图片，暂不支持修改",
        }
    }
}

/// What a read selection turns into: a rewrite, or a refusal to show the user.
pub fn job_for(selection: Selection) -> Result<RewriteJob, Refusal> {
    check(&selection.text)?;
    Ok(RewriteJob { source: selection.text, target: Some(selection.target) })
}

pub fn check(text: &str) -> Result<(), Refusal> {
    if text.contains(OBJECT) {
        return Err(Refusal::HasObjects);
    }
    if text.chars().count() > MAX_CHARS {
        return Err(Refusal::TooLong);
    }
    Ok(())
}

/// The capsule's view of a selection: its length and enough of both ends to show.
pub fn overlay_info(source: &str) -> RewriteInfo {
    let chars: Vec<char> = source.chars().collect();
    let excerpt = if chars.len() > EXCERPT_END * 2 {
        let head: String = chars[..EXCERPT_END].iter().collect();
        let tail: String = chars[chars.len() - EXCERPT_END..].iter().collect();
        format!("{head}…{tail}")
    } else {
        source.to_string()
    };
    RewriteInfo { chars: chars.len(), excerpt }
}

#[cfg(test)]
pub use neatsay_pipeline::text::finish;

#[cfg(test)]
mod tests {
    use super::*;

    fn sel(text: &str) -> Selection {
        Selection { text: text.into(), target: SelectionTarget { window: 7 } }
    }

    #[test]
    fn refuses_objects_and_overlong_selections() {
        assert_eq!(job_for(sel("看\u{FFFC}这张图")).unwrap_err(), Refusal::HasObjects);
        assert_eq!(job_for(sel(&"字".repeat(MAX_CHARS + 1))).unwrap_err(), Refusal::TooLong);
        let ok = job_for(sel(&"字".repeat(MAX_CHARS))).unwrap();
        assert_eq!(ok.target, Some(SelectionTarget { window: 7 }));
        assert!(Refusal::TooLong.message().contains("太长"));
        assert!(Refusal::HasObjects.message().contains("图片"));
    }

    #[test]
    fn overlay_gets_whole_short_text_and_both_ends_of_long_text() {
        let short = overlay_info("明天下午三点开会");
        assert_eq!(short.chars, 8);
        assert_eq!(short.excerpt, "明天下午三点开会");

        let long: String = (0..300).map(|i| char::from_u32(0x4E00 + i).unwrap()).collect();
        let info = overlay_info(&long);
        assert_eq!(info.chars, 300);
        let parts: Vec<&str> = info.excerpt.split('…').collect();
        assert_eq!(parts.len(), 2);
        assert!(long.starts_with(parts[0]) && parts[0].chars().count() == 60);
        assert!(long.ends_with(parts[1]) && parts[1].chars().count() == 60);
    }

    #[test]
    fn finish_strips_wrappers_and_keeps_surrounding_whitespace() {
        assert_eq!(finish("原文", "  改好了 \n"), "改好了");
        assert_eq!(finish("  原文\n", "改好了"), "  改好了\n");
        assert_eq!(finish("原文", "```text\n改好了\n```"), "改好了");
        assert_eq!(finish("原文", "<result>改好了</result>"), "改好了");
        assert_eq!(finish("原文", "<selection>\n改好了\n</selection>"), "改好了");
        // Inner line breaks and tags that are content stay.
        assert_eq!(finish("a", "第一行\n\n第二行"), "第一行\n\n第二行");
        assert_eq!(finish("a", "用 <b> 标签"), "用 <b> 标签");
    }
}
