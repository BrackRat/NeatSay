//! How the personal dictionary reaches a speech model. Decided by the model,
//! not the provider: SiliconFlow and Bailian relay other vendors' models.

use crate::models::ProviderId;

pub const DOUBAO_HOTWORD_LIMIT: usize = 5000;
pub const ZHIPU_HOTWORD_LIMIT: usize = 100;
pub const DEEPGRAM_KEYTERM_LIMIT: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotwordChannel {
    /// The model ignores vocabulary hints; send nothing.
    None,
    /// OpenAI-compatible `/audio/transcriptions` `prompt` field.
    Prompt,
    /// A leading `system` message (Qwen3-ASR on Bailian's chat endpoint).
    SystemMessage,
    /// DashScope `qwen3-asr-flash-realtime` `session.update` `corpus.text`.
    DashscopeRealtimeCorpus,
    /// Gemini's own vocabulary handling (unchanged).
    GeminiVocabulary,
    /// Doubao hotwords, at most this many words.
    DoubaoContext { limit: usize },
    /// Deepgram `keyterm` (Nova-3) or `keywords` (Nova-2/older) query params.
    DeepgramKeyterm { limit: usize },
    /// Zhipu GLM-ASR `hotwords` JSON array multipart field.
    ZhipuHotwords { limit: usize },
}

pub fn channel_for(provider: ProviderId, model: &str) -> HotwordChannel {
    let m = model.to_ascii_lowercase();
    match provider {
        ProviderId::Gemini => return HotwordChannel::GeminiVocabulary,
        ProviderId::Doubao => return HotwordChannel::DoubaoContext { limit: DOUBAO_HOTWORD_LIMIT },
        ProviderId::Deepgram => {
            return HotwordChannel::DeepgramKeyterm { limit: DEEPGRAM_KEYTERM_LIMIT };
        }
        ProviderId::Zhipu => return HotwordChannel::ZhipuHotwords { limit: ZHIPU_HOTWORD_LIMIT },
        ProviderId::Xfyun => return HotwordChannel::None,
        _ => {}
    }
    if m.contains("qwen3-asr") {
        if provider == ProviderId::Dashscope {
            if m.contains("realtime") {
                HotwordChannel::DashscopeRealtimeCorpus
            } else {
                HotwordChannel::SystemMessage
            }
        } else {
            HotwordChannel::Prompt
        }
    } else if m.contains("whisper") || m.contains("gpt-4o") {
        HotwordChannel::Prompt
    } else {
        HotwordChannel::None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HotwordPick {
    pub words: Vec<String>,
    /// Words left out because of the channel's limit.
    pub overflow: usize,
}

/// The words to send. The dictionary is stored newest first, so a limit keeps
/// the most recently added words.
pub fn pick(dictionary: &[String], channel: HotwordChannel) -> HotwordPick {
    if channel == HotwordChannel::None {
        return HotwordPick::default();
    }
    let words: Vec<String> = dictionary
        .iter()
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    let limit = match channel {
        HotwordChannel::DoubaoContext { limit }
        | HotwordChannel::DeepgramKeyterm { limit }
        | HotwordChannel::ZhipuHotwords { limit } => Some(limit),
        _ => None,
    };
    match limit {
        Some(limit) if words.len() > limit => HotwordPick {
            overflow: words.len() - limit,
            words: words.into_iter().take(limit).collect(),
        },
        _ => HotwordPick { words, overflow: 0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_by_model_not_provider() {
        use HotwordChannel::*;
        assert_eq!(channel_for(ProviderId::Siliconflow, "Qwen/Qwen3-ASR-1.7B"), Prompt);
        assert_eq!(channel_for(ProviderId::Dashscope, "qwen3-asr-flash"), SystemMessage);
        assert_eq!(
            channel_for(ProviderId::Dashscope, "qwen3-asr-flash-realtime"),
            DashscopeRealtimeCorpus
        );
        assert_eq!(channel_for(ProviderId::Custom, "whisper-1"), Prompt);
        assert_eq!(channel_for(ProviderId::Openai, "gpt-4o-mini-transcribe"), Prompt);
        assert_eq!(channel_for(ProviderId::Siliconflow, "FunAudioLLM/SenseVoiceSmall"), None);
        assert_eq!(channel_for(ProviderId::Dashscope, "paraformer-realtime-v2"), None);
        assert_eq!(channel_for(ProviderId::Gemini, "gemini-3.5-transcribe"), GeminiVocabulary);
        assert_eq!(
            channel_for(ProviderId::Doubao, "volc.seedasr.sauc.duration"),
            DoubaoContext { limit: 5000 }
        );
        assert_eq!(
            channel_for(ProviderId::Deepgram, "nova-3"),
            DeepgramKeyterm { limit: 100 }
        );
        assert_eq!(
            channel_for(ProviderId::Zhipu, "glm-asr-2512"),
            ZhipuHotwords { limit: 100 }
        );
        assert_eq!(channel_for(ProviderId::Xfyun, "rtasr"), None);
    }

    #[test]
    fn words_budget_keeps_newest_first() {
        let dict: Vec<String> = (0..5003).map(|i| format!("词{i}")).collect();
        let p = pick(&dict, HotwordChannel::DoubaoContext { limit: 5000 });
        assert_eq!(p.words.len(), 5000);
        assert_eq!(p.overflow, 3);
        assert_eq!(p.words[0], "词0");
        assert_eq!(p.words[4999], "词4999");

        let z = pick(&dict, HotwordChannel::ZhipuHotwords { limit: 100 });
        assert_eq!(z.words.len(), 100);
        assert_eq!(z.overflow, 4903);
    }

    #[test]
    fn empty_and_blank_entries() {
        assert_eq!(pick(&[], HotwordChannel::Prompt), HotwordPick::default());
        let p = pick(&[" ".into(), " 豆包 ".into()], HotwordChannel::Prompt);
        assert_eq!(p.words, vec!["豆包".to_string()]);
        assert_eq!(pick(&["x".into()], HotwordChannel::None).words.len(), 0);
    }
}
