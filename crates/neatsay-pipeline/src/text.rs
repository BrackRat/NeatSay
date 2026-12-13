//! Cleaning ASR output and finishing polished text (Chinese numbers, trailing full stops).

use crate::models::{PolishStyle, StyleDef};

/// The model's answer, made ready to replace `source`: wrappers the model may
/// add are taken off, and the whitespace around the selection (a selected line
/// break, say) is kept, so the text around it is left as it was.
pub fn finish(source: &str, answer: &str) -> String {
    let mut body = answer.trim();
    // A fenced block around the whole answer.
    if let Some(rest) = body.strip_prefix("```") {
        if let Some(inner) = rest.strip_suffix("```") {
            body = inner.split_once('\n').map_or("", |(_, b)| b).trim();
        }
    }
    // Our own tags echoed back.
    for tag in ["result", "selection", "rewritten"] {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        if let Some(inner) = body.strip_prefix(open.as_str()).and_then(|b| b.strip_suffix(close.as_str())) {
            body = inner.trim();
        }
    }
    let lead = &source[..source.len() - source.trim_start().len()];
    let trail = &source[source.trim_end().len()..];
    format!("{lead}{body}{trail}")
}

/// Strips ASR control tokens like `<|zh|>`, `<|nospeech|>`, `<|NEUTRAL|>` and trims whitespace.
pub fn clean_asr_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("<|") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("|>") {
            rest = &after[end + 2..];
        } else {
            out.push_str("<|");
            rest = after;
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Returns true only if the cleaned transcript contains at least one spoken letter or digit,
/// preventing empty/punctuation-only ASR responses from stalling the LLM polish step.
pub fn has_meaningful_speech_text(s: &str) -> bool {
    let cleaned = clean_asr_text(s);
    cleaned.chars().any(|c| c.is_alphanumeric())
}

pub(super) fn is_cn_numeral_char(c: char) -> bool {
    matches!(
        c,
        '零' | '〇'
            | '一'
            | '二'
            | '两'
            | '三'
            | '四'
            | '五'
            | '六'
            | '七'
            | '八'
            | '九'
            | '十'
            | '百'
            | '千'
            | '万'
    )
}

pub(super) fn cn_digit_val(c: char) -> Option<u64> {
    match c {
        '一' => Some(1),
        '二' | '两' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    }
}

pub(super) fn cn_unit_val(c: char) -> Option<u64> {
    match c {
        '千' => Some(1000),
        '百' => Some(100),
        '十' => Some(10),
        _ => None,
    }
}

pub(super) fn parse_under_wan(chars: &[char], allow_implicit_ten: bool) -> Option<u64> {
    if chars.is_empty() || matches!(chars.last(), Some('零' | '〇')) {
        return None;
    }

    let mut total = 0_u64;
    let mut pending_digit: Option<u64> = None;
    let mut last_unit = 10_000_u64;
    let mut saw_zero = false;

    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '零' | '〇') {
            if pending_digit.is_some() || saw_zero {
                return None;
            }
            saw_zero = true;
            continue;
        }

        if let Some(d) = cn_digit_val(c) {
            if pending_digit.is_some() {
                return None;
            }
            if c == '两' && !matches!(chars.get(i + 1), Some('百' | '千')) {
                return None;
            }
            pending_digit = Some(d);
            continue;
        }

        if let Some(unit) = cn_unit_val(c) {
            if unit >= last_unit {
                return None;
            }
            if saw_zero && unit * 10 == last_unit {
                return None;
            }
            let d = match pending_digit.take() {
                Some(d) => d,
                None if allow_implicit_ten && unit == 10 && last_unit == 10_000 && !saw_zero => 1,
                None => return None,
            };
            total += d * unit;
            last_unit = unit;
            saw_zero = false;
            continue;
        }

        return None;
    }

    if let Some(d) = pending_digit {
        if saw_zero {
            if last_unit < 100 {
                return None;
            }
            total += d;
        } else {
            let mult = match last_unit {
                10 => 1,
                100 => 10,
                1000 => 100,
                10_000 => 1,
                _ => return None,
            };
            total += d * mult;
        }
    }

    Some(total)
}

pub(super) fn parse_cn_compound_number(span: &str) -> Option<u64> {
    if span == "二百五" {
        return None;
    }

    let chars: Vec<char> = span.chars().collect();
    let first = *chars.first()?;
    if cn_digit_val(first).is_none() {
        return None;
    }
    if !chars.iter().any(|&c| c == '百' || c == '千') {
        return None;
    }
    if matches!(chars.last(), Some('零' | '〇')) {
        return None;
    }

    let mut wan_positions = chars.iter().enumerate().filter(|&(_, &c)| c == '万');
    if let Some((wan_idx, _)) = wan_positions.next() {
        if wan_positions.next().is_some() {
            return None;
        }
        let hi_chars = &chars[..wan_idx];
        let lo_chars = &chars[wan_idx + 1..];
        if hi_chars.is_empty() || lo_chars.is_empty() {
            return None;
        }
        let hi = parse_under_wan(hi_chars, true)?;
        let lo = if matches!(lo_chars.first(), Some('零' | '〇')) {
            let rest = &lo_chars[1..];
            if rest.is_empty() || matches!(rest.first(), Some('零' | '〇')) || rest.contains(&'千')
            {
                return None;
            }
            parse_under_wan(rest, false)?
        } else {
            parse_under_wan(lo_chars, false)?
        };
        return Some(hi * 10_000 + lo);
    }

    parse_under_wan(&chars, false)
}

/// Converts unambiguous spoken Chinese compound numbers (with 百/千, e.g. "三千八百" -> "3800")
/// into Arabic digits while leaving idioms, vague quantities, and standalone units untouched.
pub fn normalize_cn_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut idx = 0;

    while idx < text.len() {
        let rest = &text[idx..];
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if !is_cn_numeral_char(ch) {
            let ch_len = ch.len_utf8();
            out.push_str(&text[idx..idx + ch_len]);
            idx += ch_len;
            continue;
        }

        let run_len = rest
            .char_indices()
            .find(|&(_, c)| !is_cn_numeral_char(c))
            .map(|(offset, _)| offset)
            .unwrap_or(rest.len());
        let run = &rest[..run_len];
        let core = run.trim_end_matches(['万', '两']);
        let suffix = &run[core.len()..];

        if let Some(num) = parse_cn_compound_number(core) {
            out.push_str(&num.to_string());
            out.push_str(suffix);
        } else {
            out.push_str(run);
        }
        idx += run_len;
    }

    out
}

pub(super) fn ends_with_plain_english_word(s: &str) -> bool {
    let word_start = s
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c.is_ascii_alphabetic())
        .last()
        .map(|(idx, _)| idx);
    let Some(start) = word_start else {
        return false;
    };
    let word = &s[start..];
    if word.len() < 2 || !word.bytes().last().is_some_and(|b| b.is_ascii_lowercase()) {
        return false;
    }
    if s[..start].ends_with('.') {
        return false;
    }
    !matches!(
        word.to_ascii_lowercase().as_str(),
        "mr" | "mrs"
            | "ms"
            | "dr"
            | "jr"
            | "sr"
            | "vs"
            | "etc"
            | "inc"
            | "ltd"
            | "co"
            | "prof"
            | "fig"
            | "no"
    )
}

pub(super) fn strip_single_paragraph_trailing_period(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.contains('\n') {
        return trimmed.to_string();
    }
    if let Some(rest) = trimmed.strip_suffix('。') {
        let rest = rest.trim_end();
        if !rest.is_empty() {
            return rest.to_string();
        }
    }
    if let Some(rest) = trimmed.strip_suffix('.') {
        if !rest.ends_with('.') && ends_with_plain_english_word(rest) {
            return rest.to_string();
        }
    }
    trimmed.to_string()
}

pub(super) fn should_drop_trailing_period(style: &PolishStyle, styles: &[StyleDef]) -> bool {
    (style == &PolishStyle::Light || style == &PolishStyle::Natural)
        && crate::styles::find(styles, style)
            .map(|d| d.prompt.trim().is_empty())
            .unwrap_or(true)
}

pub(super) fn finalize_polished_text(
    text: &str,
    style: &PolishStyle,
    styles: &[StyleDef],
) -> String {
    let normalized = normalize_cn_numbers(text.trim());
    if should_drop_trailing_period(style, styles) {
        strip_single_paragraph_trailing_period(&normalized)
    } else {
        normalized
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::{gemini::*, http::*, models_list::*, openai::*, prompts::*, text::*, *};

    #[test]
    fn light_and_natural_drop_the_final_full_stop_of_a_single_paragraph() {
        for style in [PolishStyle::Light, PolishStyle::Natural] {
            assert!(
                default_style_prompt(&style).contains("末尾不加句号"),
                "{}",
                style.as_str()
            );
        }
        assert!(!default_style_prompt(&PolishStyle::Concise).contains("末尾不加句号"));

        let mut styles = crate::styles::builtin_defs();
        assert_eq!(
            finalize_polished_text("好的，我马上看。", &PolishStyle::Light, &styles),
            "好的，我马上看"
        );
        assert_eq!(
            finalize_polished_text("好的。待会发你。", &PolishStyle::Natural, &styles),
            "好的。待会发你"
        );
        assert_eq!(
            finalize_polished_text("Sounds good.", &PolishStyle::Natural, &styles),
            "Sounds good"
        );
        assert_eq!(
            finalize_polished_text("真的吗？", &PolishStyle::Light, &styles),
            "真的吗？"
        );
        assert_eq!(
            finalize_polished_text("第一段。\n第二段。", &PolishStyle::Natural, &styles),
            "第一段。\n第二段。"
        );
        assert_eq!(
            finalize_polished_text("See you at 3 p.m.", &PolishStyle::Natural, &styles),
            "See you at 3 p.m."
        );
        assert_eq!(
            finalize_polished_text("Wait...", &PolishStyle::Natural, &styles),
            "Wait..."
        );
        assert_eq!(
            finalize_polished_text("好的，我马上看。", &PolishStyle::Concise, &styles),
            "好的，我马上看。"
        );

        // An edited built-in prompt keeps its own trailing-period preference.
        styles[0].prompt = "总是保留句号".to_string();
        assert_eq!(
            finalize_polished_text("好的。", &PolishStyle::Light, &styles),
            "好的。"
        );
    }

    #[test]
    fn filters_empty_and_control_only_asr_text() {
        assert!(!has_meaningful_speech_text(""));
        assert!(!has_meaningful_speech_text("   \n\t "));
        assert!(!has_meaningful_speech_text("..."));
        assert!(!has_meaningful_speech_text("。，！？"));
        assert!(!has_meaningful_speech_text("<|nospeech|>"));
        assert!(!has_meaningful_speech_text("<|zh|><|NEUTRAL|> ... "));
        assert_eq!(clean_asr_text("<|zh|><|NEUTRAL|>你好世界"), "你好世界");
        assert!(has_meaningful_speech_text("<|zh|><|NEUTRAL|>你好"));
        assert!(has_meaningful_speech_text("OK 123"));
    }

    #[test]
    fn normalizes_compound_chinese_numbers_without_touching_idioms() {
        assert_eq!(
            normalize_cn_numbers("我说一个三千八百日元"),
            "我说一个3800日元"
        );
        assert_eq!(normalize_cn_numbers("两百五十块"), "250块");
        assert_eq!(normalize_cn_numbers("三千八"), "3800");
        assert_eq!(normalize_cn_numbers("三千八百五"), "3850");
        assert_eq!(normalize_cn_numbers("两千零五"), "2005");
        assert_eq!(normalize_cn_numbers("一百零一"), "101");
        assert_eq!(normalize_cn_numbers("一百一"), "110");
        assert_eq!(normalize_cn_numbers("九百九十九"), "999");
        assert_eq!(normalize_cn_numbers("一万两千五百"), "12500");
        assert_eq!(normalize_cn_numbers("一万零八百"), "10800");
        assert_eq!(normalize_cn_numbers("两百万"), "200万");
        assert_eq!(normalize_cn_numbers("三千万"), "3000万");
        assert_eq!(normalize_cn_numbers("三百两银子"), "300两银子");
        assert_eq!(normalize_cn_numbers("一千两百"), "1200");

        for untouched in [
            "千万不要",
            "万一失败",
            "十分感谢",
            "一般来讲",
            "一个人的三心二意",
            "千方百计",
            "成千上万",
            "百分之十五",
            "二百五",
            "一两百",
            "两三千",
            "百万富翁",
        ] {
            assert_eq!(normalize_cn_numbers(untouched), untouched);
        }
    }
}
