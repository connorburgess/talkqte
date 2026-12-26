//! Shared model-provider selection, curated model catalog, custom model ID
//! validation, prompt/schema helpers, and usage accounting across Anthropic,
//! OpenAI, and Gemini.

use crate::cue_evaluator::{
    Cancellation, EvaluationLifecycle, Evaluator, Failure, Request, Settlement, Worker,
};
use crate::provider_keys::Provider;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::Read,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};

/// Each cue request's deadline.
pub const DEADLINE: Duration = Duration::from_secs(8);
/// Shortest gap between two cue requests on the session clock.
pub const MIN_GAP_MS: u64 = 2_000;
/// Cue reply text bound.
pub const MAX_TEXT_BYTES: usize = 4_096;
/// One server-sent event line.
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// Whole streamed response bound.
pub const MAX_RESPONSE_BYTES: u64 = 1 << 20;
/// Request body bound.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// Unusable cue replies in a row that stop cues.
pub const INVALID_REPLIES_IN_A_ROW: u32 = 3;
/// Maximum length of a user-entered custom model ID.
pub const MAX_MODEL_ID_CHARS: usize = 96;
/// Maximum refusal body bytes inspected to distinguish billing/key errors.
pub const REFUSAL_BYTES: u64 = 4 * 1024;

/// Which cloud provider the person chose for cue decisions and meeting notes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CueProvider {
    #[default]
    Anthropic,
    OpenAi,
    Gemini,
}

impl CueProvider {
    pub const ALL: [Self; 3] = [Self::Anthropic, Self::OpenAi, Self::Gemini];

    pub fn id(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Anthropic => "Anthropic",
            Self::OpenAi => "OpenAI",
            Self::Gemini => "Gemini",
        }
    }

    pub fn key_provider(self) -> Provider {
        match self {
            Self::Anthropic => Provider::Anthropic,
            Self::OpenAi => Provider::OpenAi,
            Self::Gemini => Provider::Gemini,
        }
    }

    pub fn processor_id(self) -> &'static str {
        match self {
            Self::Anthropic => crate::anthropic_api::PROCESSOR_ID,
            Self::OpenAi => crate::openai_api::PROCESSOR_ID,
            Self::Gemini => crate::gemini_api::PROCESSOR_ID,
        }
    }

    pub fn disclosure_name(self) -> &'static str {
        match self {
            Self::Anthropic => "Claude (your Anthropic API key)",
            Self::OpenAi => "OpenAI (your OpenAI API key)",
            Self::Gemini => "Gemini (your Gemini API key)",
        }
    }

    pub fn console_name(self) -> &'static str {
        match self {
            Self::Anthropic => "Anthropic Console",
            Self::OpenAi => "OpenAI Platform",
            Self::Gemini => "Google AI Studio",
        }
    }

    pub fn terms_url(self) -> &'static str {
        match self {
            Self::Anthropic => "https://www.anthropic.com/legal/commercial-terms",
            Self::OpenAi => "https://openai.com/policies/business-terms",
            Self::Gemini => "https://ai.google.dev/gemini-api/terms",
        }
    }

    pub fn cue_destination(self) -> &'static str {
        match self {
            Self::Anthropic => "the Anthropic API, with your own API key",
            Self::OpenAi => "the OpenAI API, with your own API key",
            Self::Gemini => "the Gemini API, with your own API key",
        }
    }

    pub fn notes_destination(self) -> &'static str {
        match self {
            Self::Anthropic => {
                "the Anthropic API (US), with your own Anthropic API key, billed to your Anthropic account"
            }
            Self::OpenAi => {
                "the OpenAI API (US), with your own OpenAI API key, billed to your OpenAI account"
            }
            Self::Gemini => {
                "the Gemini API (Google AI Studio), with your own Gemini API key, billed to your Google account"
            }
        }
    }

    pub fn cue_account_scope(self) -> &'static str {
        match self {
            Self::Anthropic => "the Anthropic API (US), with your own Anthropic API key, billed to your Anthropic account per token",
            Self::OpenAi => "the OpenAI API (US), with your own OpenAI API key, billed to your OpenAI account per token",
            Self::Gemini => "the Gemini API (Google AI Studio), with your own Gemini API key, billed to your Google account per token",
        }
    }
}

/// The provider's standard rates in USD per million tokens:
/// `[input, cache_write, cache_read, output]`, and the higher ones some
/// providers charge for the whole request once its prompt is long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub rates: [f64; 4],
    pub long: Option<LongPrompt>,
}

/// The rates for a request with more than `over` input tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongPrompt {
    pub over: u64,
    pub rates: [f64; 4],
}

impl Price {
    const fn flat(rates: [f64; 4]) -> Self {
        Self { rates, long: None }
    }

    /// The rates for a request with this many input tokens, cached or not.
    pub fn rates_for(self, input_tokens: f64) -> [f64; 4] {
        match self.long {
            Some(long) if input_tokens > long.over as f64 => long.rates,
            _ => self.rates,
        }
    }
}

impl From<[f64; 4]> for Price {
    fn from(rates: [f64; 4]) -> Self {
        Self::flat(rates)
    }
}

/// A model TalkQTE has a price and request settings for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CuratedModel {
    pub id: &'static str,
    pub provider: CueProvider,
    pub thinking: Option<&'static str>,
    /// OpenAI and Gemini: the least thinking the model accepts, in the
    /// provider's own word. `None` sends no setting.
    pub least_effort: Option<&'static str>,
    pub price: Price,
}

/// Checked on 26 December 2026 against
/// <https://platform.claude.com/docs/en/about-claude/pricing> (standard rates
/// and the 5-minute cache write). Only Haiku 5.5 charges more for a long
/// prompt: over 100,000 input tokens, cache reads and writes included, the
/// whole request pays its higher rates. The other two have one price at any
/// length.
pub const ANTHROPIC_MODELS: [CuratedModel; 3] = [
    CuratedModel {
        id: "claude-opus-5-5",
        provider: CueProvider::Anthropic,
        thinking: None,
        least_effort: None,
        price: Price::flat([4.0, 5.0, 0.2, 20.0]),
    },
    CuratedModel {
        id: "claude-sonnet-5-5",
        provider: CueProvider::Anthropic,
        thinking: Some("between_tools"),
        least_effort: None,
        price: Price::flat([2.0, 2.5, 0.1, 10.0]),
    },
    CuratedModel {
        id: "claude-haiku-5-5",
        provider: CueProvider::Anthropic,
        thinking: None,
        least_effort: None,
        price: Price {
            rates: [0.1, 0.125, 0.01, 0.5],
            long: Some(LongPrompt {
                over: 100_000,
                rates: [0.5, 0.625, 0.05, 2.5],
            }),
        },
    },
];

/// OpenAI prices a request with more input tokens than this as a long one.
const OPENAI_LONG_PROMPT: u64 = 272_000;

/// Checked on 26 December 2026 against
/// <https://developers.openai.com/api/docs/pricing> (standard rates and the
/// 30-minute cache write these models make by default) and each model's page.
pub const OPENAI_MODELS: [CuratedModel; 3] = [
    CuratedModel {
        id: "gpt-6-luna",
        provider: CueProvider::OpenAi,
        thinking: None,
        least_effort: Some("none"),
        price: Price {
            rates: [0.10, 0.125, 0.01, 0.50],
            long: Some(LongPrompt {
                over: OPENAI_LONG_PROMPT,
                rates: [0.20, 0.25, 0.02, 0.75],
            }),
        },
    },
    CuratedModel {
        id: "gpt-6.2-sol",
        provider: CueProvider::OpenAi,
        thinking: None,
        least_effort: Some("low"),
        price: Price {
            rates: [2.0, 2.5, 0.10, 10.0],
            long: Some(LongPrompt {
                over: OPENAI_LONG_PROMPT,
                rates: [4.0, 5.0, 0.20, 15.0],
            }),
        },
    },
    CuratedModel {
        id: "gpt-6.3-astra",
        provider: CueProvider::OpenAi,
        thinking: None,
        least_effort: Some("low"),
        price: Price {
            rates: [8.0, 10.0, 0.40, 40.0],
            long: Some(LongPrompt {
                over: OPENAI_LONG_PROMPT,
                rates: [16.0, 20.0, 0.80, 60.0],
            }),
        },
    },
];

/// Checked on 26 December 2026 against
/// <https://aistudio.google.com/docs/pricing> and each model's page. None has
/// a price by prompt length. From 12 January 2027 Google charges 1.25 times
/// the input rate for what a Gemini 4 model (Helium, Carbon) writes to its
/// cache, which is the write rate here from now on.
pub const GEMINI_MODELS: [CuratedModel; 3] = [
    CuratedModel {
        id: "gemini-3.5-flash-lite",
        provider: CueProvider::Gemini,
        thinking: None,
        least_effort: Some("MINIMAL"),
        price: Price::flat([0.30, 0.30, 0.03, 2.50]),
    },
    CuratedModel {
        id: "gemini-helium",
        provider: CueProvider::Gemini,
        thinking: None,
        least_effort: Some("MINIMAL"),
        price: Price::flat([1.50, 1.875, 0.075, 7.50]),
    },
    CuratedModel {
        id: "gemini-4-carbon",
        provider: CueProvider::Gemini,
        thinking: None,
        least_effort: Some("LOW"),
        price: Price::flat([4.0, 5.0, 0.20, 20.0]),
    },
];

/// Models no longer offered that still work, at their own price, for a
/// person who chose one earlier. Google keeps this one only for projects that
/// already used a 2.5 model, and its replacement costs several times more. It
/// takes no thinking level, and does not think unless asked.
const KEPT_MODELS: [CuratedModel; 1] = [CuratedModel {
    id: "gemini-2.5-flash-lite",
    provider: CueProvider::Gemini,
    thinking: None,
    least_effort: None,
    price: Price::flat([0.10, 0.10, 0.01, 0.40]),
}];

/// A model TalkQTE used to offer that its provider has retired or is about to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetiredModel {
    pub id: &'static str,
    pub provider: CueProvider,
    /// What the provider did, as a sentence without its full stop.
    pub reason: &'static str,
    /// The offered model nearest to it in price, which meeting notes use
    /// instead. One notes request can cost cents, so a choice of a cheap
    /// model never moves to a dear default. Cues, the live list and Ask use
    /// their default, already the cheapest offered.
    pub nearest: &'static str,
}

/// From <https://developers.openai.com/api/docs/deprecations> and
/// <https://aistudio.google.com/docs/deprecations>, 26 December 2026.
pub const RETIRED_MODELS: [RetiredModel; 6] = [
    RetiredModel {
        id: "gpt-5-mini",
        provider: CueProvider::OpenAi,
        reason: "OpenAI shut it down on 11 December 2026",
        nearest: "gpt-6-luna",
    },
    RetiredModel {
        id: "gpt-5",
        provider: CueProvider::OpenAi,
        reason: "OpenAI shut it down on 11 December 2026",
        nearest: "gpt-6.2-sol",
    },
    RetiredModel {
        id: "gpt-4.1-mini",
        provider: CueProvider::OpenAi,
        reason: "OpenAI's shutdown date for it is 14 January 2027",
        nearest: "gpt-6-luna",
    },
    RetiredModel {
        id: "gpt-4.1",
        provider: CueProvider::OpenAi,
        reason: "OpenAI's shutdown date for it is 14 January 2027",
        nearest: "gpt-6-luna",
    },
    RetiredModel {
        id: "gemini-2.5-flash",
        provider: CueProvider::Gemini,
        reason: "Google has retired it and answers with a different model",
        nearest: "gemini-3.5-flash-lite",
    },
    RetiredModel {
        id: "gemini-2.5-pro",
        provider: CueProvider::Gemini,
        reason: "Google has retired it and answers with a different model",
        nearest: "gemini-helium",
    },
];

pub fn retired_model(provider: CueProvider, id: &str) -> Option<&'static RetiredModel> {
    RETIRED_MODELS
        .iter()
        .find(|model| model.provider == provider && model.id == id)
}

/// The models offered for a provider.
pub fn curated_models(provider: CueProvider) -> &'static [CuratedModel] {
    match provider {
        CueProvider::Anthropic => &ANTHROPIC_MODELS,
        CueProvider::OpenAi => &OPENAI_MODELS,
        CueProvider::Gemini => &GEMINI_MODELS,
    }
}

pub fn curated_model(provider: CueProvider, id: &str) -> Option<&'static CuratedModel> {
    curated_models(provider).iter().find(|model| model.id == id)
}

/// An offered model, or one still priced for the people who chose it earlier.
pub fn priced_model(provider: CueProvider, id: &str) -> Option<&'static CuratedModel> {
    curated_model(provider, id).or_else(|| {
        KEPT_MODELS
            .iter()
            .find(|model| model.provider == provider && model.id == id)
    })
}

pub fn default_cue_model(provider: CueProvider) -> &'static CuratedModel {
    match provider {
        CueProvider::Anthropic => &ANTHROPIC_MODELS[2],
        CueProvider::OpenAi => &OPENAI_MODELS[0],
        CueProvider::Gemini => &GEMINI_MODELS[0],
    }
}

pub fn default_notes_model(provider: CueProvider) -> &'static CuratedModel {
    match provider {
        CueProvider::Anthropic => &ANTHROPIC_MODELS[0],
        CueProvider::OpenAi => &OPENAI_MODELS[1],
        CueProvider::Gemini => &GEMINI_MODELS[1],
    }
}

/// How much an OpenAI or Gemini model is asked to think. Its thinking counts
/// toward the request's output limit, and most think a good deal unless told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effort {
    /// The least the model accepts: a cue has seconds to be useful.
    Least,
    Low,
    Medium,
}

/// Adds the model's thinking setting to an OpenAI or Gemini request. A model
/// without a known setting, such as a custom ID, gets none: a wrong one would
/// fail the request. Anthropic requests name their own.
pub fn with_effort(target: &ResolvedModel, mut body: Value, effort: Effort) -> Value {
    let Some(least) = target.least_effort else {
        return body;
    };
    match target.provider {
        CueProvider::Anthropic => {}
        CueProvider::OpenAi => {
            let effort = match effort {
                Effort::Least => least,
                Effort::Low => "low",
                Effort::Medium => "medium",
            };
            body["reasoning"] = json!({ "effort": effort });
        }
        CueProvider::Gemini => {
            let level = match effort {
                Effort::Least => least,
                Effort::Low => "LOW",
                Effort::Medium => "MEDIUM",
            };
            body["generationConfig"]["thinkingConfig"] = json!({ "thinkingLevel": level });
        }
    }
    body
}

/// A model ID the person entered for `provider`: see [`validate_model_id`].
/// A retired model TalkQTE used to offer is refused with the reason.
pub fn accept_model_id(provider: CueProvider, raw: &str) -> Result<Option<String>, String> {
    let id = validate_model_id(raw)?;
    match id.as_deref().and_then(|id| retired_model(provider, id)) {
        Some(retired) => Err(format!(
            "{} is no longer offered: {}. Choose another model. Nothing was changed.",
            retired.id, retired.reason
        )),
        None => Ok(id),
    }
}

/// Validates an optional user-supplied model ID. Empty/whitespace becomes `None`
/// (use the provider's curated default). Non-empty IDs must be bounded ASCII
/// `[A-Za-z0-9._:/-]+`, at most 96 characters, and contain no `..`.
pub fn validate_model_id(raw: &str) -> Result<Option<String>, &'static str> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let trimmed = raw.trim_matches(' ');
    if trimmed.len() <= MAX_MODEL_ID_CHARS
        && !trimmed.contains("..")
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'/' | b'-'))
    {
        Ok(Some(trimmed.to_string()))
    } else {
        Err("Model ID must be up to 96 ASCII characters (letters, digits, ., _, :, /, -).")
    }
}

/// Effective model configuration passed to a provider adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedModel {
    pub provider: CueProvider,
    pub id: String,
    pub price: Option<Price>,
    pub thinking: Option<&'static str>,
    /// See [`CuratedModel::least_effort`]; `None` for a custom ID.
    pub least_effort: Option<&'static str>,
    /// True when `id` is a custom model string not in TalkQTE's built-in price table.
    pub custom: bool,
}

impl ResolvedModel {
    pub fn from_curated(model: &'static CuratedModel) -> Self {
        Self {
            provider: model.provider,
            id: model.id.to_string(),
            price: Some(model.price),
            thinking: model.thinking,
            least_effort: model.least_effort,
            custom: false,
        }
    }

    /// The model a saved choice comes to. A retired one that TalkQTE used to
    /// offer gives the fallback, which [`Preferences::snapshot`] reports.
    pub fn resolve(
        provider: CueProvider,
        override_id: Option<&str>,
        fallback: &'static CuratedModel,
    ) -> Self {
        match override_id.map(str::trim).filter(|s| !s.is_empty()) {
            None => Self::from_curated(fallback),
            Some(id) if retired_model(provider, id).is_some() => Self::from_curated(fallback),
            Some(id) => {
                if let Some(known) = priced_model(provider, id) {
                    Self::from_curated(known)
                } else {
                    Self {
                        provider,
                        id: id.to_string(),
                        price: None,
                        thinking: None,
                        least_effort: None,
                        custom: true,
                    }
                }
            }
        }
    }
}

/// Active provider and model choices for this launch, synchronized with `settings.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub cue_provider: CueProvider,
    pub cue_model_override: Option<String>,
    /// Legacy Anthropic curated notes model selection from `settings.json`.
    pub notes_model: &'static str,
    pub notes_model_override: Option<String>,
    /// On unless the person turns it off: the next session's review and
    /// requests then include the running list of older session lines.
    pub cue_running_list: bool,
    /// On unless the person turns it off: the next session keeps the quiet
    /// live list (`live_list.rs`), named in its review (topics only; held
    /// sections stay off in `live_list.rs`).
    pub live_list: bool,
    /// On unless the person turns it off: the next session's cue requests
    /// join one speaker's split lines into whole utterances (the same lines,
    /// written differently).
    pub cue_utterances: bool,
    /// Lab flag, off by default: the stronger owner-or-date wording in the
    /// next session's cue requests.
    pub cue_owner_date_rule: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            cue_provider: CueProvider::Anthropic,
            cue_model_override: None,
            notes_model: crate::meeting_notes::DEFAULT_MODEL,
            notes_model_override: None,
            cue_running_list: true,
            live_list: true,
            cue_utterances: true,
            cue_owner_date_rule: false,
        }
    }
}

impl Preferences {
    pub fn resolved_cue_model(&self) -> ResolvedModel {
        let fallback = default_cue_model(self.cue_provider);
        ResolvedModel::resolve(
            self.cue_provider,
            self.cue_model_override.as_deref(),
            fallback,
        )
    }

    pub fn resolved_notes_model(&self) -> ResolvedModel {
        let nearest = self
            .notes_model_override
            .as_deref()
            .and_then(|id| retired_model(self.cue_provider, id.trim()))
            .and_then(|retired| curated_model(self.cue_provider, retired.nearest));
        let fallback = match nearest {
            Some(nearest) => nearest,
            None if self.cue_provider == CueProvider::Anthropic => {
                curated_model(CueProvider::Anthropic, self.notes_model)
                    .unwrap_or_else(|| default_notes_model(CueProvider::Anthropic))
            }
            None => default_notes_model(self.cue_provider),
        };
        ResolvedModel::resolve(
            self.cue_provider,
            self.notes_model_override.as_deref(),
            fallback,
        )
    }

    /// Says that a saved choice was retired and what is used instead, until
    /// the person chooses again. The saved choice itself is left as it is.
    fn retired_notice(
        &self,
        saved: Option<&str>,
        used: &ResolvedModel,
        what: &str,
    ) -> Option<String> {
        let retired = retired_model(self.cue_provider, saved?.trim())?;
        let [input, _, _, output] = used.price?.rates;
        Some(format!(
            "You chose {} for {what}. {}, so TalkQTE now uses {}: ${input:.2} per million input tokens and ${output:.2} per million output tokens.",
            retired.id, retired.reason, used.id
        ))
    }

    /// Set while the saved meeting-notes model is a retired one. No notes
    /// request is sent until the person has chosen.
    pub fn notes_model_notice(&self) -> Option<String> {
        self.retired_notice(
            self.notes_model_override.as_deref(),
            &self.resolved_notes_model(),
            "meeting notes",
        )
    }

    pub fn snapshot(&self) -> ProviderPreferences {
        let cue = self.resolved_cue_model();
        let notes = self.resolved_notes_model();
        let cue_model_notice = self.retired_notice(
            self.cue_model_override.as_deref(),
            &cue,
            "cues, the live list and Ask",
        );
        let notes_model_notice = self.notes_model_notice();
        ProviderPreferences {
            cue_provider: self.cue_provider,
            cue_model_override: self.cue_model_override.clone(),
            notes_model: notes.id.clone(),
            notes_model_override: self.notes_model_override.clone(),
            effective_cue_model: cue.id,
            effective_cue_custom: cue.custom,
            effective_notes_model: notes.id,
            effective_notes_custom: notes.custom,
            cue_model_notice,
            notes_model_notice,
            cue_running_list: self.cue_running_list,
            live_list: self.live_list,
            cue_utterances: self.cue_utterances,
        }
    }
}

/// Serialized provider/model preferences sent to the notebook UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPreferences {
    pub cue_provider: CueProvider,
    pub cue_model_override: Option<String>,
    pub notes_model: String,
    pub notes_model_override: Option<String>,
    pub effective_cue_model: String,
    pub effective_cue_custom: bool,
    pub effective_notes_model: String,
    pub effective_notes_custom: bool,
    /// Set while the saved cue model is a retired one, not in use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue_model_notice: Option<String>,
    /// The same for the saved meeting-notes model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes_model_notice: Option<String>,
    pub cue_running_list: bool,
    pub live_list: bool,
    pub cue_utterances: bool,
}

fn store() -> &'static Mutex<Preferences> {
    static PREFS: OnceLock<Mutex<Preferences>> = OnceLock::new();
    PREFS.get_or_init(|| Mutex::new(Preferences::default()))
}

pub fn preferences() -> Preferences {
    store()
        .lock()
        .map(|prefs| prefs.clone())
        .unwrap_or_default()
}

pub fn cue_provider() -> CueProvider {
    preferences().cue_provider
}

pub fn resolved_cue_model() -> ResolvedModel {
    preferences().resolved_cue_model()
}

pub fn resolved_notes_model() -> ResolvedModel {
    preferences().resolved_notes_model()
}

pub fn apply_preferences(next: Preferences) {
    if let Ok(mut prefs) = store().lock() {
        *prefs = next;
    }
}

pub fn set_cue_provider(provider: CueProvider) -> ProviderPreferences {
    if let Ok(mut prefs) = store().lock() {
        if prefs.cue_provider != provider {
            prefs.cue_provider = provider;
            // Clear overrides when switching provider so a model ID for one
            // provider is never sent to another.
            prefs.cue_model_override = None;
            prefs.notes_model_override = None;
        }
        return prefs.snapshot();
    }
    Preferences::default().snapshot()
}

pub fn set_cue_model_override(override_id: Option<String>) -> ProviderPreferences {
    if let Ok(mut prefs) = store().lock() {
        prefs.cue_model_override = override_id;
        return prefs.snapshot();
    }
    Preferences::default().snapshot()
}

/// Turns the running list on or off for the next live session.
pub fn set_cue_running_list(on: bool) -> ProviderPreferences {
    if let Ok(mut prefs) = store().lock() {
        prefs.cue_running_list = on;
        return prefs.snapshot();
    }
    Preferences::default().snapshot()
}

/// Turns whole utterances on or off for the next live session.
pub fn set_cue_utterances(on: bool) -> ProviderPreferences {
    if let Ok(mut prefs) = store().lock() {
        prefs.cue_utterances = on;
        return prefs.snapshot();
    }
    Preferences::default().snapshot()
}

/// Turns the live list on or off for the next live session.
pub fn set_live_list(on: bool) -> ProviderPreferences {
    if let Ok(mut prefs) = store().lock() {
        prefs.live_list = on;
        return prefs.snapshot();
    }
    Preferences::default().snapshot()
}

pub fn set_notes_model_override(override_id: Option<String>) -> ProviderPreferences {
    if let Ok(mut prefs) = store().lock() {
        prefs.notes_model_override = override_id;
        return prefs.snapshot();
    }
    Preferences::default().snapshot()
}

pub fn set_curated_notes_model(id: &str) -> Result<ProviderPreferences, String> {
    let mut prefs = store()
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;
    let model = curated_model(prefs.cue_provider, id)
        .ok_or_else(|| "That model is not offered.".to_string())?;
    if prefs.cue_provider == CueProvider::Anthropic {
        prefs.notes_model = model.id;
        prefs.notes_model_override = None;
    } else if model.id == default_notes_model(prefs.cue_provider).id {
        prefs.notes_model_override = None;
    } else {
        prefs.notes_model_override = Some(model.id.to_string());
    }
    Ok(prefs.snapshot())
}

const CUE_CONTRACT: &str = include_str!("../../scripts/fixtures/cue-decision.json");

/// One fixed cue system prompt variant. Explicit request fields choose
/// it, so each variant is byte-stable and cached on its own
/// (`anthropicSystemPrompt` in `scripts/cue-lab-anthropic-core.mjs`):
/// `sessionMode: "interview"` adds the interview paragraph, and
/// `runningList: true`, sent only with the optional running list on, uses the
/// stricter reminder rule and adds the promise-and-close exception. Two lab
/// flags, off by default, add their own: `utterances: true` adds the note on
/// joined events, and `ownerDateRule: true` replaces the ownership sentence
/// with the stronger owner-or-date wording. The approved selected-notes
/// projection appends its rule to any of them. Thirty-two variants in all,
/// enumerated in a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromptVariant {
    pub interview: bool,
    pub running_list: bool,
    pub selected: bool,
    pub utterances: bool,
    pub owner_date_rule: bool,
}

impl PromptVariant {
    pub const ALL: [PromptVariant; 32] = {
        let mut all = [PromptVariant {
            interview: false,
            running_list: false,
            selected: false,
            utterances: false,
            owner_date_rule: false,
        }; 32];
        let mut i = 0;
        while i < 32 {
            all[i] = PromptVariant {
                interview: i & 1 != 0,
                running_list: i & 2 != 0,
                selected: i & 4 != 0,
                utterances: i & 8 != 0,
                owner_date_rule: i & 16 != 0,
            };
            i += 1;
        }
        all
    };

    fn index(self) -> usize {
        usize::from(self.interview)
            | (usize::from(self.running_list) << 1)
            | (usize::from(self.selected) << 2)
            | (usize::from(self.utterances) << 3)
            | (usize::from(self.owner_date_rule) << 4)
    }

    /// The variant a request's input asks for.
    pub fn of_input(input: &str) -> Self {
        let value = serde_json::from_str::<Value>(input).ok();
        let field =
            |name: &str, expected: Value| value.as_ref().is_some_and(|v| v[name] == expected);
        Self {
            interview: field("sessionMode", json!("interview")),
            running_list: field("runningList", json!(true)),
            selected: field("inputContract", json!("selected-prior-context-v2")),
            utterances: field("utterances", json!(true)),
            owner_date_rule: field("ownerDateRule", json!(true)),
        }
    }

    pub fn prompt(self) -> &'static str {
        static PROMPTS: OnceLock<Vec<String>> = OnceLock::new();
        &PROMPTS.get_or_init(|| Self::ALL.iter().map(|v| v.build()).collect())[self.index()]
    }

    fn build(self) -> String {
        let contract: Value = serde_json::from_str(CUE_CONTRACT).expect("the cue contract is JSON");
        let prompt = |name: &str| contract_prompt(&contract, name);
        let mut live = prompt("liveCompact");
        if self.running_list {
            let soft = prompt("reminderRule");
            assert_eq!(
                live.matches(&soft).count(),
                1,
                "the reminder rule appears once"
            );
            live = live.replace(&soft, &prompt("runningListReminderRule"));
            let after = prompt("promiseCloseAfter");
            assert_eq!(
                live.matches(&after).count(),
                1,
                "the quiet sentence appears once"
            );
            live = live.replace(
                &after,
                &format!("{after} {}", prompt("runningListPromiseCloseRule")),
            );
        }
        if self.owner_date_rule {
            let ownership = prompt("ownershipRule");
            assert_eq!(
                live.matches(&ownership).count(),
                1,
                "the ownership sentence appears once"
            );
            live = live.replace(&ownership, &prompt("ownerDateRule"));
        }
        let mut text = live;
        if self.interview {
            text += &prompt("interviewNote");
        }
        for name in ["glanceRule", "nameNote", "historyNote", "askedNote"] {
            text += &prompt(name);
        }
        if self.utterances {
            text += &prompt("utterancesNote");
        }
        if self.selected {
            text += &prompt("selectedNotesRule");
        }
        text
    }
}

/// The meeting prompt: no interview paragraph, the default reminder rule.
/// Never changes, so the provider can cache it.
pub fn cue_system_prompt() -> &'static str {
    PromptVariant {
        interview: false,
        running_list: false,
        selected: false,
        utterances: false,
        owner_date_rule: false,
    }
    .prompt()
}

/// The same prompt with the interview paragraph.
pub fn cue_interview_system_prompt() -> &'static str {
    PromptVariant {
        interview: true,
        running_list: false,
        selected: false,
        utterances: false,
        owner_date_rule: false,
    }
    .prompt()
}

fn contract_prompt(contract: &Value, name: &str) -> String {
    contract["prompts"][name]
        .as_str()
        .expect("the cue contract has every prompt")
        .to_string()
}

/// Which cue is on screen, which chooses the reply schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnScreen {
    Nothing,
    Cue,
    /// TalkQTE's own "Asked you" cue: keep it or say it was answered.
    Asked,
}

impl OnScreen {
    pub fn of(request: &Request) -> Self {
        match request.existing_cue() {
            None => Self::Nothing,
            Some(cue) if cue.asked => Self::Asked,
            Some(_) => Self::Cue,
        }
    }
}

/// The three fixed structured-output schemas for cue evaluation.
pub fn cue_schema(on_screen: OnScreen) -> Value {
    let (actions, cue) = match on_screen {
        OnScreen::Nothing => (
            json!(["show", "quiet"]),
            json!({"anyOf": [{"type": "string"}, {"type": "null"}]}),
        ),
        OnScreen::Cue => (
            json!(["quiet", "resolved", "withdraw"]),
            json!({"type": "null"}),
        ),
        OnScreen::Asked => (json!(["quiet", "resolved"]), json!({"type": "null"})),
    };
    json!({
        "type": "object",
        "properties": {
            "action": {"type": "string", "enum": actions},
            "cue": cue,
            "sourceIds": {"type": "array", "minItems": 1, "items": {"type": "string"}},
        },
        "required": ["action", "cue", "sourceIds"],
        "additionalProperties": false,
    })
}

/// Normalizes a provider's JSON reply and checks the shared cue rules.
#[cfg(test)]
pub fn normalized(text: &str, request: &Request, on_screen: OnScreen) -> Option<String> {
    normalized_observed(
        text,
        request,
        on_screen,
        &mut crate::cue_evaluator::ReplyObservation::unobserved(),
    )
}

pub fn normalized_observed(
    text: &str,
    request: &Request,
    on_screen: OnScreen,
    observation: &mut crate::cue_evaluator::ReplyObservation,
) -> Option<String> {
    *observation = crate::cue_evaluator::ReplyObservation::unobserved();
    let mut value: Value = serde_json::from_str(text).ok()?;
    let object = value.as_object_mut()?;
    observation.raw =
        crate::cue_evaluator::ObservedAction::parse(object.get("action").and_then(Value::as_str));
    if let Some(action) = object.get("action").and_then(Value::as_str) {
        let action = action.to_lowercase();
        object.insert("action".into(), Value::String(action));
    }
    let quiet_reason = crate::cue_evaluator::take_quiet_reason(object).ok()?;
    let action = object.get("action").and_then(Value::as_str);
    let keep = matches!(
        (on_screen, action),
        (OnScreen::Cue | OnScreen::Asked, Some("show")) | (OnScreen::Asked, Some("withdraw"))
    );
    if keep {
        let sources = object.get("sourceIds").cloned()?;
        value = json!({"action": "quiet", "cue": null, "sourceIds": sources});
    }
    if reply_problem(&value, request) {
        None
    } else {
        observation.normalized = crate::cue_evaluator::ObservedAction::parse(
            value.get("action").and_then(Value::as_str),
        );
        observation.quiet_reason = quiet_reason;
        Some(value.to_string())
    }
}

/// Validates a normalized cue reply: exact three fields, known action,
/// one to four distinct cited lines from this request, bounded cue only with
/// `show`, and the 10-word glance rule.
pub fn reply_problem(value: &Value, request: &Request) -> bool {
    let Some(object) = value.as_object() else {
        return true;
    };
    if object.len() != 3
        || !["action", "cue", "sourceIds"]
            .iter()
            .all(|k| object.contains_key(*k))
    {
        return true;
    }
    let action = object["action"].as_str().unwrap_or("");
    if !["show", "quiet", "resolved", "withdraw"].contains(&action) {
        return true;
    }
    let Some(ids) = object["sourceIds"].as_array() else {
        return true;
    };
    let known = |id: &Value| {
        id.as_str()
            .is_some_and(|id| request.sources().iter().any(|source| source.id == id))
    };
    if ids.is_empty()
        || ids.len() > 4
        || !ids.iter().all(known)
        || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
    {
        return true;
    }
    let existing = request.existing_cue().is_some();
    if matches!(action, "resolved" | "withdraw") && !existing {
        return true;
    }
    if action == "show" && existing {
        return true;
    }
    match (action, &object["cue"]) {
        ("show", Value::String(cue)) => {
            cue.trim().is_empty()
                || cue.encode_utf16().count() > 240
                || cue.split_whitespace().count() > 10
        }
        ("show", _) => true,
        (_, Value::Null) => value.to_string().len() > MAX_TEXT_BYTES,
        _ => true,
    }
}

/// The system prompt for one request's input: the fixed variant its
/// explicit fields choose (see `PromptVariant`). A transcript-only meeting
/// request without the running list gets the default prompt, unchanged.
pub fn cue_system_prompt_for_input(input: &str) -> &'static str {
    PromptVariant::of_input(input).prompt()
}

/// Tracks consecutive unusable cue replies across requests in a session.
#[derive(Default)]
pub struct DecisionValidator {
    invalid_in_a_row: u32,
    observation: crate::cue_evaluator::ReplyObservation,
}

impl DecisionValidator {
    pub(crate) fn reset_observation(&mut self) {
        self.observation = crate::cue_evaluator::ReplyObservation::unobserved();
    }
    pub(crate) fn take_observation(&mut self) -> crate::cue_evaluator::ReplyObservation {
        std::mem::replace(
            &mut self.observation,
            crate::cue_evaluator::ReplyObservation::unobserved(),
        )
    }

    pub fn check(
        &mut self,
        text: &str,
        request: &Request,
        on_screen: OnScreen,
    ) -> Result<String, Failure> {
        match normalized_observed(text, request, on_screen, &mut self.observation) {
            Some(reply) => {
                self.invalid_in_a_row = 0;
                Ok(reply)
            }
            None => {
                self.invalid_in_a_row += 1;
                Err(if self.invalid_in_a_row < INVALID_REPLIES_IN_A_ROW {
                    Failure::Refused
                } else {
                    Failure::InvalidDecision
                })
            }
        }
    }
}

/// No reply was received. No detail beyond whether the request could have
/// left the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoReply {
    Unsent,
    Lost,
}

impl NoReply {
    pub fn from_ureq(error: &ureq::Error) -> Self {
        use std::io::ErrorKind;
        match error {
            ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::Tls(_)
            | ureq::Error::Rustls(_)
            | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => Self::Unsent,
            ureq::Error::Io(io)
                if matches!(
                    io.kind(),
                    ErrorKind::ConnectionRefused
                        | ErrorKind::NotConnected
                        | ErrorKind::AddrNotAvailable
                        | ErrorKind::NetworkUnreachable
                        | ErrorKind::HostUnreachable
                ) =>
            {
                Self::Unsent
            }
            _ => Self::Lost,
        }
    }
}

pub struct Reply {
    pub status: u16,
    pub body: Box<dyn Read + Send>,
}

/// What a streamed reply came to, before its text is checked.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Decision(String),
    Cancelled,
    Refusal,
    OutputLimit,
    ConfigurationMismatch,
    Protocol,
    Provider,
}

/// Reads the start of an HTTP refusal body without keeping or exposing text.
pub fn read_refusal_prefix(body: Box<dyn Read + Send>) -> String {
    let mut text = String::new();
    let _ = body.take(REFUSAL_BYTES).read_to_string(&mut text);
    text
}

/// Whether a provider's 404 says the model is shut down or not available.
pub fn model_unavailable(provider: CueProvider, body: Box<dyn std::io::Read + Send>) -> bool {
    match provider {
        CueProvider::Anthropic => false,
        CueProvider::OpenAi => crate::openai_api::is_model_unavailable(body),
        CueProvider::Gemini => crate::gemini_api::is_model_unavailable(body),
    }
}

/// Whether `echo` names the model asked for, `expected`, or a dated snapshot
/// of it (e.g. `gpt-6-luna-2026-10-01` for `gpt-6-luna`). For a model with a
/// price here only a date may follow, so a sibling at another price
/// (`gemini-helium-lite`) is not taken for it.
///
/// The check keeps the cost shown and the model the person chose true: a
/// provider can answer a retired ID with another model at that model's rates.
pub fn model_echo_matches(expected: &str, echo: Option<&str>) -> bool {
    let Some(echo) = echo else {
        return false;
    };
    let expected = expected.strip_prefix("models/").unwrap_or(expected);
    let echo = echo.strip_prefix("models/").unwrap_or(echo);
    let priced = CueProvider::ALL
        .into_iter()
        .any(|provider| priced_model(provider, expected).is_some());
    echo == expected
        || echo
            .strip_prefix(expected)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|rest| {
                !priced
                    || (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
            })
}

/// Worst-case micro-USD estimate for a known price table.
pub fn worst_case_micro_usd(
    price: impl Into<Price>,
    prompt_bytes: usize,
    max_output_tokens: u64,
) -> u64 {
    let tokens = prompt_bytes.div_ceil(2) as f64 + 1_500.0;
    let [input_price, write_price, _, output_price] = price.into().rates_for(tokens);
    (tokens * input_price.max(write_price) + max_output_tokens as f64 * output_price).ceil() as u64
}

pub fn token_cost_micro_usd(
    price: impl Into<Price>,
    input: Option<u64>,
    cache_write: Option<u64>,
    cache_read: Option<u64>,
    output: Option<u64>,
) -> u64 {
    let n = |v: Option<u64>| v.unwrap_or(0) as f64;
    let prompt = n(input) + n(cache_write) + n(cache_read);
    let [input_p, write_p, read_p, output_p] = price.into().rates_for(prompt);
    (n(input) * input_p + n(cache_write) * write_p + n(cache_read) * read_p + n(output) * output_p)
        .ceil() as u64
}

/// Content-free session cue usage for any provider, honoring custom-model spend honesty.
#[derive(Debug)]
pub struct CueUsageTracker {
    pub provider: CueProvider,
    pub model: String,
    pub custom_model: bool,
    pub requests: AtomicU64,
    /// Live list requests this session, counted apart from cue requests;
    /// their spend is in `spent_micro_usd` with the cues'.
    pub list_requests: AtomicU64,
    pub spent_micro_usd: AtomicU64,
}

impl CueUsageTracker {
    pub fn new(provider: CueProvider, model: impl Into<String>, custom_model: bool) -> Self {
        Self {
            provider,
            model: model.into(),
            custom_model,
            requests: AtomicU64::new(0),
            list_requests: AtomicU64::new(0),
            spent_micro_usd: AtomicU64::new(0),
        }
    }

    pub fn snapshot(&self) -> CueUsageSnapshot {
        CueUsageSnapshot {
            provider: self.provider,
            model: self.model.clone(),
            requests: self.requests.load(Ordering::Acquire),
            list_requests: self.list_requests.load(Ordering::Acquire),
            request_cap: None,
            spent_micro_usd: (!self.custom_model)
                .then(|| self.spent_micro_usd.load(Ordering::Acquire)),
            custom_model: self.custom_model,
        }
    }

    pub fn record_request(&self) {
        self.requests.fetch_add(1, Ordering::AcqRel);
    }

    pub fn record_list_request(&self) {
        self.list_requests.fetch_add(1, Ordering::AcqRel);
    }

    pub fn charge(&self, micro_usd: u64) {
        if !self.custom_model {
            self.spent_micro_usd.fetch_add(micro_usd, Ordering::AcqRel);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CueUsageSnapshot {
    pub provider: CueProvider,
    pub model: String,
    pub requests: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub list_requests: u64,
    pub request_cap: Option<u64>,
    pub spent_micro_usd: Option<u64>,
    pub custom_model: bool,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

fn current_tracker() -> &'static Mutex<Option<Arc<CueUsageTracker>>> {
    static CURRENT: Mutex<Option<Arc<CueUsageTracker>>> = Mutex::new(None);
    &CURRENT
}

pub fn register_usage(tracker: Arc<CueUsageTracker>) {
    if let Ok(mut current) = current_tracker().lock() {
        *current = Some(tracker);
    }
}

/// The usage tracker of the latest cue connection, so the live list counts
/// its requests and spend in the same session usage line.
pub fn current_usage_tracker() -> Option<Arc<CueUsageTracker>> {
    current_tracker().lock().ok()?.clone()
}

pub fn cue_usage() -> Option<CueUsageSnapshot> {
    current_tracker()
        .lock()
        .ok()?
        .as_ref()
        .map(|tracker| tracker.snapshot())
}

/// The in-app settlement lifecycle shared by Anthropic, OpenAI, and Gemini cue runs.
pub struct InApp;

impl EvaluationLifecycle for InApp {
    fn terminal(&self) -> Option<Failure> {
        None
    }
    fn cancel(&self) {}
    fn settle(&self, _: &Request, _: Settlement) -> Result<(), Failure> {
        Ok(())
    }
    fn ends_run_on_control(&self) -> bool {
        false
    }
}

/// What the session processing review shows before anything is sent.
pub fn cue_data_policy(provider: CueProvider, model_id: &str, custom_model: bool) -> String {
    cue_data_policy_for(provider, model_id, custom_model, "Deepgram")
}

/// Same disclosure copy parameterized by active transcription provider (`Deepgram` or `ElevenLabs`).
pub fn cue_data_policy_for(
    provider: CueProvider,
    model_id: &str,
    custom_model: bool,
    audio_provider: &str,
) -> String {
    let cap_text = if custom_model {
        "No fixed per-session request or spend cap; estimated spend unavailable for custom model, and there is no daily cap."
    } else {
        "No fixed per-session request or spend cap; spend so far is shown as an estimate, not your bill, and there is no daily cap."
    };
    format!(
        "Sends to {}: up to six recent transcript lines and any lines the cue on screen cites, the cue on screen, up to four earlier cues with how each ended, and your session name if you set one. It sends after new lines, at most once every two seconds and one request at a time, until you turn this off, stop the session, or a failure stops it, so nearly every transcript line is sent, a few at a time. {} Pause and Off stop these requests but not the audio to {audio_provider}; only ending the session ends both. Model {}. Imported notes are off by default. Explicit review may add exact selected copies; removing the last approved note returns to new speech only. It never sends {} audio, the full transcript, manual notes or focus lines. {} handles what is sent under your API account's terms ({}); lines already sent cannot be recalled. If it fails, no other service is used.",
        provider.cue_account_scope(),
        cap_text,
        model_id,
        provider.name(),
        provider.name(),
        provider.terms_url()
    )
}

/// Registers any provider evaluator into an `Engine` under the shared spacing and settlement rules.
pub fn register_cue_engine<E: Evaluator>(
    adapter: E,
    provider: CueProvider,
    model_id: &str,
    custom_model: bool,
    effort: Option<&str>,
    transcription: Option<String>,
) -> crate::engine::Engine {
    use crate::engine::{ProcessingLocation, ProcessorConfiguration, ProcessorDisclosure};
    let policy = cue_data_policy_for(
        provider,
        model_id,
        custom_model,
        crate::transcription::cloud::active_provider_name(),
    );
    let policy = match &transcription {
        Some(transcription) => format!("{policy} {transcription}"),
        None => policy,
    };
    let mut config = ProcessorConfiguration::new(
        provider.processor_id().into(),
        1,
        model_id.into(),
        ProcessingLocation::Hosted {
            service: provider.cue_destination().into(),
        },
        "own-key-cues-selected-notes-v2".into(),
        ProcessorDisclosure::new(provider.disclosure_name().into(), policy)
            .expect("the fixed disclosure is within its bound"),
    )
    .expect("the fixed configuration is valid");
    if let Some(effort) = effort {
        config = config.with_effort(effort.into());
    }
    // Read once, as the session is set up: the review then names it, and a
    // change during the session waits for the next one. A review too long to
    // add the sentence runs this session without the running list, so what
    // is sent always matches what the review says.
    if preferences().cue_running_list {
        if let Ok(with_list) = config.clone().with_running_list() {
            config = with_list;
        }
    }
    // Whole utterances (on unless turned off) and the owner-or-date lab
    // flag, read once like the running list. Neither changes which lines are
    // sent, so neither changes the review's wording.
    if preferences().cue_utterances {
        config = config.with_utterances();
    }
    if preferences().cue_owner_date_rule {
        config = config.with_owner_date_rule();
    }
    // The live list, read once like the running list: the review names it
    // and every list request goes to this same provider, model and key.
    // Never in unit tests, which must not reach a network adapter.
    #[cfg(not(test))]
    let list = preferences()
        .live_list
        .then(|| config.clone().with_live_list().ok())
        .flatten()
        .and_then(|with_list| {
            let model = preferences().resolved_cue_model();
            (model.provider == provider && model.id == model_id)
                .then(|| crate::live_list::net::worker_for(model, current_usage_tracker()))
                .flatten()
                .map(|worker| (with_list, worker))
        });
    #[cfg(test)]
    let list: Option<(
        crate::engine::ProcessorConfiguration,
        crate::live_list::net::ListWorker,
    )> = None;
    let list = list.map(|(with_list, worker)| {
        config = with_list;
        worker
    });
    if let (Some(_), Some(destination)) = (
        transcription,
        crate::transcription::cloud::audio_destination(),
    ) {
        config = config.with_audio_destination(destination);
    }
    let worker =
        Worker::start(adapter, DEADLINE).expect("the deadline is within the worker's ceiling");
    let engine = crate::engine::Engine::live_with_evaluator(worker, config)
        .with_lab_lifecycle(Arc::new(InApp))
        .with_min_gap_ms(MIN_GAP_MS)
        .with_short_trigger_skip(true);
    match list {
        Some(worker) => engine.with_live_list(worker),
        None => engine,
    }
}

/// The worst-case estimated cost of one request for a built-in model, charged
/// when a reply does not report its usage. Custom models are never charged.
/// There is no fixed per-session spend cap.
pub fn cue_worst_case(price: Option<Price>, prompt_bytes: usize, max_output_tokens: u64) -> u64 {
    price.map_or(0, |price| {
        worst_case_micro_usd(price, prompt_bytes, max_output_tokens)
    })
}

/// Helper used by HTTP transports for mapping `NoReply` and returning an error.
pub fn finish_no_reply(
    usage: &CueUsageTracker,
    worst: u64,
    no_reply: NoReply,
    cancel: &Cancellation,
) -> Failure {
    if no_reply == NoReply::Lost {
        usage.charge(worst);
    }
    if cancel.is_cancelled() {
        Failure::Cancelled
    } else {
        Failure::Unreachable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirty_two_fixed_prompt_variants_chosen_only_by_explicit_request_fields() {
        let contract: Value = serde_json::from_str(CUE_CONTRACT).unwrap();
        let prompt = |name: &str| contract["prompts"][name].as_str().unwrap().to_string();
        let (soft, strict) = (prompt("reminderRule"), prompt("runningListReminderRule"));
        let texts: Vec<_> = PromptVariant::ALL.iter().map(|v| v.prompt()).collect();
        // All distinct, each one fixed string.
        for (i, a) in texts.iter().enumerate() {
            for b in &texts[i + 1..] {
                assert_ne!(a, b);
            }
        }
        for variant in PromptVariant::ALL {
            let text = variant.prompt();
            assert!(std::ptr::eq(text, variant.prompt()));
            assert_eq!(text.contains(&strict), variant.running_list);
            // The promise-and-close exception, only with the running list,
            // right after the small-talk quiet sentence.
            assert_eq!(
                text.contains(&format!(
                    "{} {} cue must be null.",
                    prompt("promiseCloseAfter"),
                    prompt("runningListPromiseCloseRule")
                )),
                variant.running_list
            );
            assert_eq!(
                text.contains(&prompt("runningListPromiseCloseRule")),
                variant.running_list
            );
            assert_eq!(text.contains(&soft), !variant.running_list);
            assert_eq!(text.contains("\"Earlier: <detail>\""), variant.interview);
            assert_eq!(
                text.ends_with(&prompt("selectedNotesRule")),
                variant.selected
            );
            // The lab flags: each changes only its own part.
            assert_eq!(text.contains(&prompt("utterancesNote")), variant.utterances);
            assert_eq!(
                text.contains(&prompt("ownerDateRule")),
                variant.owner_date_rule
            );
            assert_eq!(
                text.contains(&prompt("ownershipRule")),
                !variant.owner_date_rule
            );
            // The input that asks for it, built as the app serializes it.
            let input = format!(
                "{{{}\"events\":[],\"existingCue\":null{}{}{}{}}}",
                if variant.selected {
                    "\"inputContract\":\"selected-prior-context-v2\","
                } else {
                    ""
                },
                if variant.interview {
                    ",\"sessionMode\":\"interview\""
                } else {
                    ""
                },
                if variant.running_list {
                    ",\"runningList\":true"
                } else {
                    ""
                },
                if variant.utterances {
                    ",\"utterances\":true"
                } else {
                    ""
                },
                if variant.owner_date_rule {
                    ",\"ownerDateRule\":true"
                } else {
                    ""
                },
            );
            assert_eq!(PromptVariant::of_input(&input), variant, "{input}");
            assert_eq!(cue_system_prompt_for_input(&input), text);
        }
        // Without either field: the meeting prompt, as before the option.
        assert_eq!(
            cue_system_prompt(),
            [
                "liveCompact",
                "glanceRule",
                "nameNote",
                "historyNote",
                "askedNote"
            ]
            .map(prompt)
            .concat()
        );
        // Only the exact values count.
        assert_eq!(
            cue_system_prompt_for_input(r#"{"events":[],"runningList":"yes"}"#),
            cue_system_prompt()
        );
        assert_eq!(
            cue_system_prompt_for_input(r#"{"events":[],"utterances":1,"ownerDateRule":"true"}"#),
            cue_system_prompt()
        );
        // The two lab flags are separable: each alone is its own variant.
        let base = r#"{"events":[],"existingCue":null"#;
        let joined = cue_system_prompt_for_input(&format!(r#"{base},"utterances":true}}"#));
        let owner = cue_system_prompt_for_input(&format!(r#"{base},"ownerDateRule":true}}"#));
        assert_eq!(
            joined,
            format!("{}{}", cue_system_prompt(), prompt("utterancesNote"))
        );
        assert_eq!(
            owner,
            cue_system_prompt().replace(&prompt("ownershipRule"), &prompt("ownerDateRule"))
        );
    }

    #[test]
    fn session_mode_selects_one_of_two_stable_prompts_and_meeting_has_no_interview_framing() {
        let contract: Value = serde_json::from_str(CUE_CONTRACT).unwrap();
        let prompt = |name: &str| contract["prompts"][name].as_str().unwrap().to_string();
        let meeting = r#"{"events":[{"id":"transcript:line-1","speaker":"Speaker","text":"A fictional line."}],"existingCue":null}"#;
        let interview = r#"{"events":[{"id":"transcript:line-1","speaker":"Speaker","text":"A fictional line."}],"existingCue":null,"sessionMode":"interview"}"#;
        assert_eq!(cue_system_prompt_for_input(meeting), cue_system_prompt());
        assert_eq!(
            cue_system_prompt_for_input(interview),
            cue_interview_system_prompt()
        );
        // Each variant is one fixed string, so the provider caches each.
        assert!(std::ptr::eq(
            cue_system_prompt_for_input(meeting),
            cue_system_prompt_for_input(meeting)
        ));
        assert_eq!(
            cue_interview_system_prompt(),
            [
                "liveCompact",
                "interviewNote",
                "glanceRule",
                "nameNote",
                "historyNote",
                "askedNote"
            ]
            .map(prompt)
            .concat()
        );
        assert_eq!(
            cue_system_prompt(),
            [
                "liveCompact",
                "glanceRule",
                "nameNote",
                "historyNote",
                "askedNote"
            ]
            .map(prompt)
            .concat()
        );
        assert!(!cue_system_prompt().contains("Earlier:"));
        assert!(!cue_system_prompt().contains("sessionMode is \"interview\""));
        assert!(cue_interview_system_prompt().contains("\"Earlier: <detail>\""));
        for text in [cue_system_prompt(), cue_interview_system_prompt()] {
            assert!(
                text.contains("A reminder of something said earlier must cite that earlier line")
            );
            assert!(text.contains("a date just inside a stated deadline"));
            assert!(text.contains("A cue citing only sourceIds an earlier cue cited is a repeat."));
        }
        // The selected-notes projection keeps the same mode split.
        let selected = |mode: &str| {
            format!(
                r#"{{"inputContract":"selected-prior-context-v2","events":[],"priorNotes":[],"existingCue":null{mode}}}"#
            )
        };
        let rule = prompt("selectedNotesRule");
        assert_eq!(
            cue_system_prompt_for_input(&selected("")),
            format!("{}{rule}", cue_system_prompt())
        );
        assert_eq!(
            cue_system_prompt_for_input(&selected(r#","sessionMode":"interview""#)),
            format!("{}{rule}", cue_interview_system_prompt())
        );
    }

    #[test]
    fn custom_model_id_validation_accepts_safe_ids_and_rejects_unsafe_ones() {
        assert_eq!(validate_model_id(""), Ok(None));
        assert_eq!(validate_model_id("   \n\t  "), Ok(None));
        assert_eq!(
            validate_model_id("  gpt-5.4-codex:latest  "),
            Ok(Some("gpt-5.4-codex:latest".into()))
        );
        assert_eq!(
            validate_model_id("ft:gpt-4.1-mini:org/team_1-v2"),
            Ok(Some("ft:gpt-4.1-mini:org/team_1-v2".into()))
        );
        assert_eq!(
            validate_model_id(&"a".repeat(MAX_MODEL_ID_CHARS)),
            Ok(Some("a".repeat(MAX_MODEL_ID_CHARS)))
        );
        for bad in [
            "a".repeat(MAX_MODEL_ID_CHARS + 1),
            "gpt 5".into(),
            "gpt-5\n".into(),
            "gpt-5?key=secret".into(),
            "../other".into(),
            "models/../secret".into(),
            "gemini-2.5#frag".into(),
            "café".into(),
        ] {
            assert!(validate_model_id(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn curated_vs_custom_models_report_spend_honestly() {
        let curated = ResolvedModel::resolve(
            CueProvider::OpenAi,
            Some("gpt-6.2-sol"),
            default_cue_model(CueProvider::OpenAi),
        );
        assert!(!curated.custom);
        assert!(curated.price.is_some());

        let custom = ResolvedModel::resolve(
            CueProvider::OpenAi,
            Some("gpt-5.4-codex"),
            default_cue_model(CueProvider::OpenAi),
        );
        assert!(custom.custom);
        assert!(custom.price.is_none());

        let tracker = CueUsageTracker::new(CueProvider::OpenAi, &custom.id, custom.custom);
        tracker.record_request();
        tracker.charge(999); // ignored for custom models
        let snap = tracker.snapshot();
        assert_eq!(snap.requests, 1);
        assert_eq!(snap.request_cap, None);
        assert_eq!(snap.spent_micro_usd, None);
        assert!(snap.custom_model);

        let policy = cue_data_policy(CueProvider::OpenAi, &custom.id, true);
        assert!(policy.contains("estimated spend unavailable for custom model"));
        assert!(policy.contains("No fixed per-session request or spend cap"));
        assert!(!policy.contains("400 requests"));
        assert!(policy.contains("OpenAI"));

        let curated_tracker = CueUsageTracker::new(CueProvider::OpenAi, &curated.id, false);
        let curated_snap = curated_tracker.snapshot();
        assert_eq!(curated_snap.request_cap, None);
        // Past $0.50 the estimate keeps counting; nothing caps it.
        curated_tracker.charge(600_000);
        curated_tracker.charge(1_000);
        assert_eq!(curated_tracker.snapshot().spent_micro_usd, Some(601_000));
        assert_eq!(
            cue_worst_case(curated.price, 1_000, 256),
            worst_case_micro_usd(curated.price.unwrap(), 1_000, 256)
        );
        assert_eq!(cue_worst_case(None, 1_000, 256), 0);
        let curated_policy = cue_data_policy(CueProvider::OpenAi, &curated.id, false);
        assert!(curated_policy.contains("No fixed per-session request or spend cap"));
        assert!(curated_policy.contains("spend so far is shown as an estimate"));
        assert!(!curated_policy.contains("$0.50"));
        assert!(!curated_policy.contains("400 requests"));
    }

    #[test]
    fn model_echo_matches_exact_and_dated_snapshots() {
        for (asked, echo) in [
            ("gpt-6-luna", "gpt-6-luna"),
            ("gpt-6-luna", "gpt-6-luna-2026-10-01"),
            ("gemini-helium", "gemini-helium-001"),
            ("models/gemini-helium", "gemini-helium"),
            // An alias a person typed may be answered by any of its versions.
            ("gpt-5.4", "gpt-5.4-codex"),
        ] {
            assert!(model_echo_matches(asked, Some(echo)), "{asked} {echo}");
        }
        for (asked, echo) in [
            ("gpt-6-luna", "gpt-6"),
            ("gpt-6-luna", "gpt-6-luna2"),
            ("gpt-6-luna", "gpt-6-luna-"),
            // Siblings at another price.
            ("gpt-6-luna", "gpt-6-luna-pro"),
            ("gemini-helium", "gemini-helium-lite"),
            ("gemini-2.5-flash-lite", "gemini-3.5-flash-lite"),
        ] {
            assert!(!model_echo_matches(asked, Some(echo)), "{asked} {echo}");
        }
        assert!(!model_echo_matches("gpt-6-luna", None));
    }

    /// The providers' published rates, written out from their pages on
    /// 26 December 2026: input, cache write, cached input, output.
    #[test]
    fn offered_models_and_their_prices_are_the_published_ones() {
        let offered: Vec<_> = [CueProvider::OpenAi, CueProvider::Gemini]
            .into_iter()
            .flat_map(curated_models)
            .map(|m| (m.id, m.price.rates, m.price.long.map(|l| (l.over, l.rates))))
            .collect();
        let long = |rates| Some((272_000, rates));
        assert_eq!(
            offered,
            [
                (
                    "gpt-6-luna",
                    [0.10, 0.125, 0.01, 0.50],
                    long([0.20, 0.25, 0.02, 0.75])
                ),
                (
                    "gpt-6.2-sol",
                    [2.0, 2.5, 0.10, 10.0],
                    long([4.0, 5.0, 0.20, 15.0])
                ),
                (
                    "gpt-6.3-astra",
                    [8.0, 10.0, 0.40, 40.0],
                    long([16.0, 20.0, 0.80, 60.0])
                ),
                ("gemini-3.5-flash-lite", [0.30, 0.30, 0.03, 2.50], None),
                ("gemini-helium", [1.50, 1.875, 0.075, 7.50], None),
                ("gemini-4-carbon", [4.0, 5.0, 0.20, 20.0], None),
            ]
        );
        assert_eq!(default_cue_model(CueProvider::OpenAi).id, "gpt-6-luna");
        assert_eq!(default_notes_model(CueProvider::OpenAi).id, "gpt-6.2-sol");
        assert_eq!(
            default_cue_model(CueProvider::Gemini).id,
            "gemini-3.5-flash-lite"
        );
        assert_eq!(default_notes_model(CueProvider::Gemini).id, "gemini-helium");
        for retired in RETIRED_MODELS {
            assert_eq!(priced_model(retired.provider, retired.id), None);
        }
    }

    #[test]
    fn a_long_prompt_is_priced_at_the_long_rates_for_the_whole_request() {
        let sol = curated_model(CueProvider::OpenAi, "gpt-6.2-sol").unwrap();
        // Cached and written tokens count toward the length.
        let cost = |input| {
            token_cost_micro_usd(sol.price, Some(input), Some(1_000), Some(1_000), Some(100))
        };
        assert_eq!(cost(270_000), 540_000 + 2_500 + 100 + 1_000);
        assert_eq!(cost(270_001), 1_080_004 + 5_000 + 200 + 1_500);
        // Two bytes a token and 1,500 more: the estimate changes there too.
        assert_eq!(
            worst_case_micro_usd(sol.price, 541_000, 100),
            680_000 + 1_000
        );
        assert_eq!(
            worst_case_micro_usd(sol.price, 541_002, 100),
            1_360_005 + 1_500
        );
    }

    fn saved(provider: CueProvider, cue: &str, notes: &str) -> Preferences {
        Preferences {
            cue_provider: provider,
            cue_model_override: Some(cue.into()),
            notes_model_override: Some(notes.into()),
            ..Preferences::default()
        }
    }

    #[test]
    fn a_saved_retired_model_gives_a_current_one_and_says_so_with_its_price() {
        for (provider, cue, notes, cue_notice, notes_notice) in [
            (
                CueProvider::OpenAi,
                "gpt-5-mini",
                "gpt-4.1",
                "You chose gpt-5-mini for cues, the live list and Ask. OpenAI shut it down on 11 December 2026, so TalkQTE now uses gpt-6-luna: $0.10 per million input tokens and $0.50 per million output tokens.",
                "You chose gpt-4.1 for meeting notes. OpenAI's shutdown date for it is 14 January 2027, so TalkQTE now uses gpt-6-luna: $0.10 per million input tokens and $0.50 per million output tokens.",
            ),
            (
                CueProvider::Gemini,
                "gemini-2.5-pro",
                "gemini-2.5-flash",
                "You chose gemini-2.5-pro for cues, the live list and Ask. Google has retired it and answers with a different model, so TalkQTE now uses gemini-3.5-flash-lite: $0.30 per million input tokens and $2.50 per million output tokens.",
                "You chose gemini-2.5-flash for meeting notes. Google has retired it and answers with a different model, so TalkQTE now uses gemini-3.5-flash-lite: $0.30 per million input tokens and $2.50 per million output tokens.",
            ),
        ] {
            let prefs = saved(provider, cue, notes);
            let shown = prefs.snapshot();
            assert_eq!(shown.effective_cue_model, default_cue_model(provider).id);
            assert!(!shown.effective_cue_custom && !shown.effective_notes_custom);
            assert_eq!(shown.cue_model_notice.as_deref(), Some(cue_notice));
            assert_eq!(shown.notes_model_notice.as_deref(), Some(notes_notice));
            // The saved choice itself is kept as it was.
            assert_eq!(shown.cue_model_override.as_deref(), Some(cue));
        }
        // Notes move to the nearest price; everything else to the default.
        for (id, notes) in [
            ("gpt-5-mini", "gpt-6-luna"),
            ("gpt-5", "gpt-6.2-sol"),
            ("gpt-4.1-mini", "gpt-6-luna"),
            ("gpt-4.1", "gpt-6-luna"),
            ("gemini-2.5-flash", "gemini-3.5-flash-lite"),
            ("gemini-2.5-pro", "gemini-helium"),
        ] {
            let retired = RETIRED_MODELS.iter().find(|m| m.id == id).unwrap();
            let prefs = saved(retired.provider, id, id);
            assert_eq!(prefs.resolved_notes_model().id, notes, "{id}");
            assert!(prefs.notes_model_notice().unwrap().contains(notes), "{id}");
            assert_eq!(
                prefs.resolved_cue_model().id,
                default_cue_model(retired.provider).id
            );
        }
        assert_eq!(RETIRED_MODELS.len(), 6);
    }

    #[test]
    fn a_working_earlier_choice_and_a_typed_id_stay_as_they_are() {
        let kept = saved(
            CueProvider::Gemini,
            "gemini-2.5-flash-lite",
            "gemini-2.5-flash-lite",
        );
        let model = kept.resolved_cue_model();
        assert_eq!(model.id, "gemini-2.5-flash-lite");
        assert!(!model.custom);
        assert_eq!(model.price.unwrap().rates, [0.10, 0.10, 0.01, 0.40]);
        assert_eq!(kept.snapshot().cue_model_notice, None);

        // A dated or fine-tuned version of a retired model is the person's own.
        for id in ["gpt-5-mini-2025-08-07", "ft:gpt-4.1-mini:org/team_1-v2"] {
            let typed = saved(CueProvider::OpenAi, id, id);
            assert_eq!(typed.resolved_cue_model().id, id);
            assert!(typed.resolved_cue_model().custom);
            assert_eq!(typed.snapshot().cue_model_notice, None);
            assert_eq!(
                accept_model_id(CueProvider::OpenAi, id),
                Ok(Some(id.into()))
            );
        }
        // Only the provider that retired it refuses it.
        assert!(accept_model_id(CueProvider::Gemini, "gpt-5").is_ok());
        assert_eq!(
            accept_model_id(CueProvider::OpenAi, " gpt-5 ").unwrap_err(),
            "gpt-5 is no longer offered: OpenAI shut it down on 11 December 2026. Choose another model. Nothing was changed."
        );
    }
}

#[cfg(test)]
mod decision_observation_tests {
    use super::*;
    use crate::cue_evaluator::{ExistingCue, ObservedAction, Provenance, ReplyObservation, Source};
    fn input(existing: bool) -> Request {
        Request::new(
            1,
            1,
            vec![Source {
                id: "fictional".into(),
                revision: 1,
                provenance: Provenance::Transcript {
                    at_ms: 10,
                    speaker: "Fictional".into(),
                },
                text: "The fictional garden delivery needs an owner.".into(),
            }],
            existing.then(|| ExistingCue {
                id: "fictional-cue".into(),
                text: "Who owns the delivery?".into(),
                source_ids: vec!["fictional".into()],
                asked: false,
            }),
        )
        .unwrap()
    }
    #[test]
    fn observation_preserves_exact_normalized_bytes_and_invalid_metadata() {
        for (existing, action, cue, raw, normal) in [
            (
                false,
                "QUIET",
                serde_json::Value::Null,
                ObservedAction::Quiet,
                ObservedAction::Quiet,
            ),
            (
                true,
                "show",
                serde_json::json!("Who owns the delivery?"),
                ObservedAction::Show,
                ObservedAction::Quiet,
            ),
            (
                false,
                "show",
                serde_json::json!("Who owns the delivery?"),
                ObservedAction::Show,
                ObservedAction::Show,
            ),
        ] {
            let request = input(existing);
            let screen = OnScreen::of(&request);
            let text = serde_json::json!({"action":action,"cue":cue,"sourceIds":["fictional"]})
                .to_string();
            let mut observation = ReplyObservation::default();
            let result = normalized_observed(&text, &request, screen, &mut observation);
            assert_eq!(result, normalized(&text, &request, screen));
            let expected=serde_json::json!({"action":if normal==ObservedAction::Show {"show"} else {"quiet"},"cue":if normal==ObservedAction::Show {serde_json::json!("Who owns the delivery?")} else {serde_json::Value::Null},"sourceIds":["fictional"]}).to_string();
            assert_eq!(result, Some(expected));
            assert_eq!(observation.raw, raw);
            assert_eq!(observation.normalized, normal);
            assert_eq!(
                observation.support,
                crate::cue_evaluator::ObservationSupport::Supported
            );
        }
        let request = input(false);
        let mut observation = ReplyObservation::default();
        let invalid = r#"{"action":"show","cue":null,"sourceIds":["fictional"]}"#;
        assert_eq!(
            normalized_observed(invalid, &request, OnScreen::Nothing, &mut observation),
            None
        );
        assert_eq!(observation.raw, ObservedAction::Show);
        assert_eq!(observation.normalized, ObservedAction::Unknown);
        assert_eq!(
            normalized_observed("not JSON", &request, OnScreen::Nothing, &mut observation),
            None
        );
        assert_eq!(observation.raw, ObservedAction::Unknown);
    }
    #[test]
    fn metadata_does_not_relax_consecutive_invalid_reply_policy() {
        let request = input(false);
        let mut validator = DecisionValidator::default();
        for expected in [Failure::Refused, Failure::Refused, Failure::InvalidDecision] {
            assert_eq!(
                validator.check("{}", &request, OnScreen::Nothing),
                Err(expected)
            );
            let observation = validator.take_observation();
            assert_eq!(
                observation.support,
                crate::cue_evaluator::ObservationSupport::Supported
            );
            assert_eq!(observation.normalized, ObservedAction::Unknown);
        }
        let quiet = r#"{"action":"quiet","cue":null,"sourceIds":["fictional"]}"#;
        assert!(validator.check(quiet, &request, OnScreen::Nothing).is_ok());
        assert_eq!(
            validator.check("{}", &request, OnScreen::Nothing),
            Err(Failure::Refused)
        );
    }

    #[test]
    fn normalized_observed_classifies_quiet_reason_and_strips_raw_text() {
        use crate::cue_evaluator::QuietReasonCategory;
        let request = input(false);
        let mut observation = ReplyObservation::default();
        let raw_reply = serde_json::json!({
            "action": "quiet",
            "cue": null,
            "sourceIds": ["fictional"],
            "reason": "Already answered in prior line mentioning FICTIONAL_SECRET_SENTINEL"
        })
        .to_string();
        let normalized =
            normalized_observed(&raw_reply, &request, OnScreen::Nothing, &mut observation)
                .expect("quiet reply with reason normalizes");
        assert!(!normalized.contains("SENTINEL"));
        assert!(!normalized.contains("reason"));
        assert_eq!(
            observation.quiet_reason,
            Some(QuietReasonCategory::AlreadyAnswered)
        );
        assert_eq!(observation.normalized, ObservedAction::Quiet);
    }
}
