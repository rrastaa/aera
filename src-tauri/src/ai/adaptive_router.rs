use std::collections::BTreeSet;

use crate::database::repositories::provider_variant::ProviderVariantRecord;

use super::catalog::{
    self, ModelCatalogEntry, humanize_model_display_name, infer_model_capabilities,
    infer_model_cost_tier, infer_model_reasoning_tier,
};
use super::providers::{
    AIResponseMode, ProviderCapabilities, ProviderCapability, RoutingDecisionMetadata,
    provider_display_name,
};
use super::routing::{AttachmentRouteMode, ResolvedRoute, RoutingConfig};

/// Ringkasan konteks lampiran untuk pengambilan keputusan Adaptive Router.
#[derive(Debug, Clone)]
pub struct AttachmentRoutingContext {
    pub mime_type: String,
    pub category: String, // "document" | "spreadsheet" | "presentation" | "image" | "code" | "other"
    pub size_bytes: i64,
    pub page_count: Option<i64>,
    #[allow(dead_code)]
    pub sheet_count: Option<i64>,
    pub has_adapted_text: bool,
}

#[derive(Debug, Clone)]
pub struct AdaptiveRoutingInput<'a> {
    pub mode: AIResponseMode,
    pub user_prompt: &'a str,
    pub attachments: &'a [AttachmentRoutingContext],
    pub require_streaming: bool,
    pub require_tool_calling: bool,
}

#[derive(Debug, Clone)]
pub struct AdaptiveCandidate {
    pub provider: String,
    pub variant_id: String,
    pub variant_name: String,
    pub api_model_id: String,
    pub display_name: String,
    pub capabilities: ProviderCapabilities,
    pub verified: bool,
    pub context_window: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct AdaptiveRoutingDecision {
    pub resolved: ResolvedRoute,
    pub metadata: RoutingDecisionMetadata,
    pub primary_capabilities: ProviderCapabilities,
}

#[derive(Debug, Clone)]
struct RequirementProfile {
    hard_caps: Vec<ProviderCapability>,
    preferred_caps: Vec<ProviderCapability>,
    has_images: bool,
    has_pdf: bool,
    has_spreadsheet: bool,
    has_long_document: bool,
    wants_file_generation: bool,
}

fn mode_display_label(mode: AIResponseMode) -> &'static str {
    match mode {
        AIResponseMode::Quick => "Quick",
        AIResponseMode::Conversation => "Conversation",
        AIResponseMode::Deep => "Deep",
    }
}

fn detect_file_generation_intent(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    let verbs = [
        "create ",
        "generate ",
        "make ",
        "export ",
        "convert ",
        "build ",
        "turn this into",
        "buat ",
        "buatkan ",
        "bikin ",
        "ekspor ",
        "konversi ",
        "ubah menjadi",
        "jadikan ",
    ];
    let formats = [
        "pptx",
        "powerpoint",
        "presentation",
        "presentasi",
        "slide",
        "docx",
        "word document",
        "pdf",
        "xlsx",
        "excel",
        "spreadsheet",
        "csv",
        "markdown",
        ".md",
        ".txt",
        "laporan",
        "report",
    ];
    verbs.iter().any(|v| lower.contains(v)) && formats.iter().any(|f| lower.contains(f))
}

fn build_requirements(input: &AdaptiveRoutingInput<'_>) -> RequirementProfile {
    let mut hard_caps = vec![
        ProviderCapability::TextGeneration,
        ProviderCapability::SystemInstruction,
    ];
    if input.require_streaming {
        hard_caps.push(ProviderCapability::Streaming);
        hard_caps.push(ProviderCapability::Cancellation);
    }

    let mut preferred_caps = Vec::new();
    let mut has_images = false;
    let mut has_pdf = false;
    let mut has_spreadsheet = false;
    let mut has_long_document = false;
    let mut total_size: i64 = 0;

    for att in input.attachments {
        total_size += att.size_bytes;
        let mime = att.mime_type.to_lowercase();
        if att.category == "image" || mime.starts_with("image/") {
            has_images = true;
        }
        if mime == "application/pdf" {
            has_pdf = true;
        }
        if att.category == "spreadsheet"
            || mime.contains("spreadsheet")
            || mime == "text/csv"
            || mime == "application/vnd.ms-excel"
        {
            has_spreadsheet = true;
        }
        if att.page_count.unwrap_or(0) >= 12 || att.size_bytes >= 512_000 {
            has_long_document = true;
        }
    }

    if has_images {
        hard_caps.push(ProviderCapability::Vision);
        hard_caps.push(ProviderCapability::ImageInput);
    }

    if !input.attachments.is_empty() {
        hard_caps.push(ProviderCapability::DocumentInput);
    }

    if has_pdf {
        // If no local adapted text is available, native PDF input is strictly required
        let any_pdf_without_text = input
            .attachments
            .iter()
            .any(|a| a.mime_type.eq_ignore_ascii_case("application/pdf") && !a.has_adapted_text);
        if any_pdf_without_text {
            hard_caps.push(ProviderCapability::PDFInput);
        } else {
            preferred_caps.push(ProviderCapability::PDFInput);
        }
    }

    if has_spreadsheet {
        preferred_caps.push(ProviderCapability::StructuredOutput);
    }

    if has_long_document || total_size >= 1_000_000 || input.attachments.len() >= 3 {
        preferred_caps.push(ProviderCapability::LongContext);
    }

    let wants_file_generation = detect_file_generation_intent(input.user_prompt);
    if input.require_tool_calling || wants_file_generation {
        preferred_caps.push(ProviderCapability::ToolCalling);
        preferred_caps.push(ProviderCapability::StructuredOutput);
    }

    RequirementProfile {
        hard_caps,
        preferred_caps,
        has_images,
        has_pdf,
        has_spreadsheet,
        has_long_document,
        wants_file_generation,
    }
}

fn satisfies_all(caps: &ProviderCapabilities, required: &[ProviderCapability]) -> bool {
    required.iter().all(|c| caps.supports(*c))
}

fn score_candidate(
    candidate: &AdaptiveCandidate,
    mode: AIResponseMode,
    reqs: &RequirementProfile,
    is_configured_attachment: bool,
    is_configured_default: bool,
) -> i32 {
    let mut score: i32 = 0;

    if candidate.verified {
        score += 35;
    }

    if is_configured_attachment {
        score += 120;
    } else if is_configured_default {
        score += 45;
    }

    for pref in &reqs.preferred_caps {
        if candidate.capabilities.supports(*pref) {
            score += match pref {
                ProviderCapability::PDFInput => 65,
                ProviderCapability::LongContext => 40,
                ProviderCapability::StructuredOutput => 30,
                ProviderCapability::ToolCalling => 30,
                _ => 20,
            };
        }
    }

    let cost_tier = infer_model_cost_tier(&candidate.api_model_id);
    let reasoning_tier = infer_model_reasoning_tier(&candidate.api_model_id);

    match mode {
        AIResponseMode::Quick => {
            // Quick favors economical/fast capable models
            score += match cost_tier {
                1 => 50,
                2 => 25,
                _ => 0,
            };
        }
        AIResponseMode::Conversation => {
            // Conversation favors balanced models with strong multimodal support
            score += match reasoning_tier {
                2 => 45,
                3 => 30,
                _ => 20,
            };
        }
        AIResponseMode::Deep => {
            // Deep favors highest reasoning depth + long context
            score += match reasoning_tier {
                3 => 75,
                2 => 30,
                _ => 0,
            };
            if candidate.capabilities.long_context {
                score += 25;
            }
        }
    }

    // Bonus for large verified context windows on complex documents
    if reqs.has_long_document {
        if let Some(ctx) = candidate.context_window {
            if ctx >= 500_000 {
                score += 35;
            } else if ctx >= 128_000 {
                score += 20;
            }
        }
    }

    score
}

fn build_routing_label(
    mode: AIResponseMode,
    reqs: &RequirementProfile,
    has_attachments: bool,
) -> String {
    let base = mode_display_label(mode);
    if !has_attachments {
        return base.to_string();
    }
    if reqs.has_images && (reqs.has_pdf || reqs.has_spreadsheet) {
        return format!("{base} Multimodal Analysis");
    }
    if reqs.has_images {
        return format!("{base} Vision Analysis");
    }
    if reqs.has_spreadsheet {
        return format!("{base} Spreadsheet Analysis");
    }
    if reqs.wants_file_generation {
        return format!("{base} Document Generation");
    }
    format!("{base} Attachment Analysis")
}

/// Membangun daftar kandidat model dari seluruh varian aktif & terkonfigurasi plus katalog modelnya.
pub fn collect_available_candidates(
    variants: &[ProviderVariantRecord],
    has_variant_credential: impl Fn(&str) -> bool,
    catalog_for_variant: impl Fn(&ProviderVariantRecord) -> Vec<ModelCatalogEntry>,
) -> Vec<AdaptiveCandidate> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

    for variant in variants {
        if !variant.enabled || !has_variant_credential(&variant.id) {
            continue;
        }
        let entries = catalog_for_variant(variant);
        for entry in entries {
            if !entry.capabilities.text_generation {
                continue;
            }
            let key = (variant.id.clone(), entry.api_model_id.clone());
            if seen.insert(key) {
                out.push(AdaptiveCandidate {
                    provider: variant.provider_id.clone(),
                    variant_id: variant.id.clone(),
                    variant_name: variant.name.clone(),
                    api_model_id: entry.api_model_id,
                    display_name: entry.display_name,
                    capabilities: entry.capabilities,
                    verified: entry.verified,
                    context_window: entry.context_window,
                });
            }
        }
    }

    out
}

/// Adaptive Model Router utama AERA.
/// Mematuhi urutan prioritas:
/// 1. Mode AI pilihan pengguna (Quick / Conversation / Deep)
/// 2. Preferensi Attachment Model pengguna (jika ada lampiran)
/// 3. Kapabilitas tugas wajib (Vision / ImageInput / DocumentInput / PDFInput / dll.)
/// 4. Pemilihan model otomatis adaptif dari kandidat aktif
/// 5. Ketersediaan provider & efisiensi biaya
/// 6. Fallback yang kompatibel (tidak pernah downgrade diam-diam ke model tidak kompatibel)
pub fn resolve_adaptive_route(
    config: &RoutingConfig,
    input: &AdaptiveRoutingInput<'_>,
    variants: &[ProviderVariantRecord],
    has_variant_credential: impl Fn(&str) -> bool,
    catalog_for_variant: impl Fn(&ProviderVariantRecord) -> Vec<ModelCatalogEntry>,
) -> Result<AdaptiveRoutingDecision, String> {
    let get_variant = |vid: &str| variants.iter().find(|v| v.id == vid).cloned();
    let base_resolved =
        config.resolve_for_mode_with_variants(input.mode, get_variant, &has_variant_credential)?;

    let route = config.get_route(input.mode);
    let reqs = build_requirements(input);
    let req_labels: Vec<String> = reqs
        .hard_caps
        .iter()
        .chain(reqs.preferred_caps.iter())
        .map(|c| c.label().to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    // Jalur tanpa lampiran: selalu gunakan Default Model sesuai mode pilihan user
    if input.attachments.is_empty() {
        let primary_caps = infer_model_capabilities(
            &base_resolved.primary_provider,
            &base_resolved.primary_api_model,
        );
        let primary_variant_name = base_resolved
            .primary_variant_id
            .as_deref()
            .and_then(|vid| variants.iter().find(|v| v.id == vid))
            .map(|v| v.name.clone());
        let display_name = humanize_model_display_name(
            &base_resolved.primary_provider,
            &base_resolved.primary_api_model,
        );

        let metadata = RoutingDecisionMetadata {
            user_mode: input.mode,
            actual_provider: base_resolved.primary_provider.clone(),
            actual_variant_id: base_resolved.primary_variant_id.clone(),
            actual_variant_name: primary_variant_name,
            actual_model: base_resolved.primary_api_model.clone(),
            actual_model_display_name: display_name,
            is_attachment_route: false,
            auto_selected: false,
            required_capabilities: req_labels,
            routing_label: mode_display_label(input.mode).to_string(),
            routing_reason: format!(
                "Using configured {} mode default model.",
                mode_display_label(input.mode)
            ),
        };

        return Ok(AdaptiveRoutingDecision {
            resolved: base_resolved,
            metadata,
            primary_capabilities: primary_caps,
        });
    }

    // Kumpulkan semua kandidat aktif dari varian yang terkonfigurasi
    let mut candidates =
        collect_available_candidates(variants, &has_variant_credential, &catalog_for_variant);

    // Pastikan model yang dikonfigurasi user (primary, attachment, fallback) ikut masuk pool jika variannya valid
    let mut ensure_configured_candidate = |provider: &str,
                                           variant_id: Option<&str>,
                                           model: &str| {
        let Some(vid) = variant_id else { return };
        let Some(var) = variants.iter().find(|v| v.id == vid) else {
            return;
        };
        if !var.enabled || !has_variant_credential(vid) || var.provider_id != provider {
            return;
        }
        if !candidates
            .iter()
            .any(|c| c.variant_id == vid && c.api_model_id == model)
        {
            let caps = infer_model_capabilities(provider, model);
            let resolved_entry = catalog::resolve_and_validate_model(provider, model, true).ok();
            candidates.push(AdaptiveCandidate {
                provider: provider.to_string(),
                variant_id: vid.to_string(),
                variant_name: var.name.clone(),
                api_model_id: model.to_string(),
                display_name: resolved_entry
                    .as_ref()
                    .map(|e| e.display_name.clone())
                    .unwrap_or_else(|| humanize_model_display_name(provider, model)),
                capabilities: caps,
                verified: resolved_entry.as_ref().map(|e| e.verified).unwrap_or(false),
                context_window: resolved_entry.and_then(|e| e.context_window),
            });
        }
    };

    ensure_configured_candidate(
        &base_resolved.primary_provider,
        base_resolved.primary_variant_id.as_deref(),
        &base_resolved.primary_api_model,
    );
    if let Some((fb_p, fb_v, fb_m)) = &base_resolved.fallback {
        ensure_configured_candidate(fb_p, fb_v.as_deref(), fb_m);
    }
    if route.attachment_mode == AttachmentRouteMode::Custom {
        if let (Some(ap), Some(am)) = (&route.attachment_provider, &route.attachment_model) {
            ensure_configured_candidate(ap, route.attachment_variant_id.as_deref(), am);
        }
    }

    // Prioritas 2: Evaluasi Attachment Model pilihan user terlebih dahulu (jika Custom)
    let mut selected_primary: Option<(AdaptiveCandidate, bool, String)> = None;
    if route.attachment_mode == AttachmentRouteMode::Custom {
        if let (Some(att_p), Some(att_v), Some(att_m)) = (
            route.attachment_provider.as_deref(),
            route.attachment_variant_id.as_deref(),
            route.attachment_model.as_deref(),
        ) {
            if let Some(pref_cand) = candidates
                .iter()
                .find(|c| c.provider == att_p && c.variant_id == att_v && c.api_model_id == att_m)
                .cloned()
            {
                if satisfies_all(&pref_cand.capabilities, &reqs.hard_caps) {
                    let reason = format!(
                        "Using preferred {} attachment model ({} via {}).",
                        mode_display_label(input.mode),
                        pref_cand.display_name,
                        provider_display_name(&pref_cand.provider)
                    );
                    selected_primary = Some((pref_cand, false, reason));
                }
            }
        }
    }

    // Filter semua kandidat yang memenuhi hard capability requirements (tidak pernah downgrade ke model tidak kompatibel)
    let mut compatible: Vec<AdaptiveCandidate> = candidates
        .into_iter()
        .filter(|c| satisfies_all(&c.capabilities, &reqs.hard_caps))
        .collect();

    if compatible.is_empty() {
        let missing_list: Vec<&str> = reqs.hard_caps.iter().map(|c| c.label()).collect();
        return Err(format!(
            "No configured AI model supports the required capabilities for the attached file(s) ({}). Configure a vision/document-capable model in Settings → Model Routing.",
            missing_list.join(", ")
        ));
    }

    // Prioritas 3–5: Adaptive Auto Select bila attachment_mode == Auto atau model preferensi tidak kompatibel
    let (chosen, auto_selected, routing_reason) = if let Some(found) = selected_primary {
        found
    } else {
        compatible.sort_by(|a, b| {
            let a_is_att = route.attachment_variant_id.as_deref() == Some(a.variant_id.as_str())
                && route.attachment_model.as_deref() == Some(a.api_model_id.as_str());
            let b_is_att = route.attachment_variant_id.as_deref() == Some(b.variant_id.as_str())
                && route.attachment_model.as_deref() == Some(b.api_model_id.as_str());
            let a_is_def = base_resolved.primary_variant_id.as_deref()
                == Some(a.variant_id.as_str())
                && base_resolved.primary_api_model == a.api_model_id;
            let b_is_def = base_resolved.primary_variant_id.as_deref()
                == Some(b.variant_id.as_str())
                && base_resolved.primary_api_model == b.api_model_id;

            let sa = score_candidate(a, input.mode, &reqs, a_is_att, a_is_def);
            let sb = score_candidate(b, input.mode, &reqs, b_is_att, b_is_def);
            sb.cmp(&sa)
        });

        let best = compatible[0].clone();
        let reason = if route.attachment_mode == AttachmentRouteMode::Custom {
            format!(
                "Preferred attachment model lacked required capabilities; automatically routed to {} ({}) for {} mode.",
                best.display_name,
                provider_display_name(&best.provider),
                mode_display_label(input.mode)
            )
        } else {
            format!(
                "Auto-selected {} ({}) based on {} mode and attachment capabilities.",
                best.display_name,
                provider_display_name(&best.provider),
                mode_display_label(input.mode)
            )
        };
        (best, true, reason)
    };

    // Prioritas 6: Pilih fallback yang kompatibel (cek fallback user terlebih dahulu, lalu kandidat kompatibel berikutnya)
    let mut compatible_fallback: Option<(String, Option<String>, String)> = None;
    if let Some((fb_p, Some(fb_v), fb_m)) = &base_resolved.fallback {
        let is_different =
            fb_p != &chosen.provider || fb_v != &chosen.variant_id || fb_m != &chosen.api_model_id;
        if is_different {
            let fb_caps = infer_model_capabilities(fb_p, fb_m);
            if satisfies_all(&fb_caps, &reqs.hard_caps) {
                compatible_fallback = Some((fb_p.clone(), Some(fb_v.clone()), fb_m.clone()));
            }
        }
    }

    if compatible_fallback.is_none() {
        if let Some(alt) = compatible.iter().find(|c| {
            c.variant_id != chosen.variant_id
                || c.api_model_id != chosen.api_model_id
                || c.provider != chosen.provider
        }) {
            compatible_fallback = Some((
                alt.provider.clone(),
                Some(alt.variant_id.clone()),
                alt.api_model_id.clone(),
            ));
        }
    }

    let routing_label = build_routing_label(input.mode, &reqs, true);
    let primary_caps = chosen.capabilities;

    let metadata = RoutingDecisionMetadata {
        user_mode: input.mode,
        actual_provider: chosen.provider.clone(),
        actual_variant_id: Some(chosen.variant_id.clone()),
        actual_variant_name: Some(chosen.variant_name.clone()),
        actual_model: chosen.api_model_id.clone(),
        actual_model_display_name: chosen.display_name.clone(),
        is_attachment_route: true,
        auto_selected,
        required_capabilities: req_labels,
        routing_label,
        routing_reason,
    };

    Ok(AdaptiveRoutingDecision {
        resolved: ResolvedRoute {
            primary_provider: chosen.provider,
            primary_variant_id: Some(chosen.variant_id),
            primary_api_model: chosen.api_model_id,
            fallback: compatible_fallback,
        },
        metadata,
        primary_capabilities: primary_caps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_variant(id: &str, provider_id: &str, name: &str) -> ProviderVariantRecord {
        ProviderVariantRecord {
            id: id.to_string(),
            provider_id: provider_id.to_string(),
            name: name.to_string(),
            description: None,
            base_url: None,
            enabled: true,
            created_at: "2026-12-06T00:00:00Z".to_string(),
            updated_at: "2026-12-06T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn text_only_request_uses_configured_default_without_switching() {
        let v_oa = mk_variant("oa-1", "openai", "OpenAI Main");
        let v_gm = mk_variant("gm-1", "gemini", "Gemini Main");
        let variants = [v_oa.clone(), v_gm.clone()];

        let mut cfg = RoutingConfig::recommended_defaults();
        cfg.deep.variant_id = Some("oa-1".to_string());
        cfg.deep.fallback_variant_id = Some("gm-1".to_string());
        cfg.quick.variant_id = Some("oa-1".to_string());
        cfg.quick.fallback_variant_id = Some("gm-1".to_string());
        cfg.conversation.variant_id = Some("gm-1".to_string());
        cfg.conversation.fallback_variant_id = Some("oa-1".to_string());

        let decision = resolve_adaptive_route(
            &cfg,
            &AdaptiveRoutingInput {
                mode: AIResponseMode::Deep,
                user_prompt: "Explain elliptic curve cryptography",
                attachments: &[],
                require_streaming: true,
                require_tool_calling: false,
            },
            &variants,
            |_| true,
            |v| catalog::static_models_for_provider(&v.provider_id, true),
        )
        .unwrap();

        assert_eq!(decision.resolved.primary_api_model, "gpt-6.1-sol");
        assert!(!decision.metadata.is_attachment_route);
        assert_eq!(decision.metadata.routing_label, "Deep");
    }

    #[test]
    fn image_attachment_rejects_text_only_and_selects_vision_model() {
        let v_tm = mk_variant("tm-1", "tokenmurah", "TokenMurah");
        let variants = [v_tm.clone()];

        let mut cfg = RoutingConfig::recommended_defaults();
        cfg.quick.provider = "tokenmurah".to_string();
        cfg.quick.variant_id = Some("tm-1".to_string());
        cfg.quick.model = "deepseek-chat".to_string(); // text-only!
        cfg.quick.fallback_provider = None;
        cfg.quick.fallback_variant_id = None;
        cfg.quick.fallback_model = None;
        cfg.quick.attachment_mode = AttachmentRouteMode::Auto;

        let decision = resolve_adaptive_route(
            &cfg,
            &AdaptiveRoutingInput {
                mode: AIResponseMode::Quick,
                user_prompt: "What is in this screenshot?",
                attachments: &[AttachmentRoutingContext {
                    mime_type: "image/png".to_string(),
                    category: "image".to_string(),
                    size_bytes: 50_000,
                    page_count: None,
                    sheet_count: None,
                    has_adapted_text: false,
                }],
                require_streaming: true,
                require_tool_calling: false,
            },
            &variants,
            |_| true,
            |v| {
                catalog::build_variant_catalog(
                    &v.provider_id,
                    &v.id,
                    &[
                        "deepseek-chat".to_string(),
                        "qwen2.5-vl-72b-instruct".to_string(),
                    ],
                    true,
                    true,
                )
                .unwrap()
            },
        )
        .unwrap();

        assert_eq!(
            decision.resolved.primary_api_model,
            "qwen2.5-vl-72b-instruct"
        );
        assert!(decision.primary_capabilities.vision);
        assert!(decision.metadata.is_attachment_route);
        assert!(decision.metadata.auto_selected);
    }

    #[test]
    fn custom_attachment_model_is_honored_when_compatible_and_overridden_when_incompatible() {
        let v_tm = mk_variant("tm-1", "tokenmurah", "TokenMurah");
        let v_gm = mk_variant("gm-1", "gemini", "Gemini");
        let variants = [v_tm.clone(), v_gm.clone()];

        let mut cfg = RoutingConfig::recommended_defaults();
        cfg.quick.provider = "tokenmurah".to_string();
        cfg.quick.variant_id = Some("tm-1".to_string());
        cfg.quick.model = "deepseek-chat".to_string();
        cfg.quick.fallback_provider = None;
        cfg.quick.fallback_variant_id = None;
        cfg.quick.fallback_model = None;
        cfg.quick.attachment_mode = AttachmentRouteMode::Custom;
        cfg.quick.attachment_provider = Some("tokenmurah".to_string());
        cfg.quick.attachment_variant_id = Some("tm-1".to_string());
        cfg.quick.attachment_model = Some("qwen2.5-vl-72b-instruct".to_string());

        let img_ctx = [AttachmentRoutingContext {
            mime_type: "image/jpeg".to_string(),
            category: "image".to_string(),
            size_bytes: 20_000,
            page_count: None,
            sheet_count: None,
            has_adapted_text: false,
        }];

        // Compatible custom model -> honored
        let ok = resolve_adaptive_route(
            &cfg,
            &AdaptiveRoutingInput {
                mode: AIResponseMode::Quick,
                user_prompt: "Read this receipt",
                attachments: &img_ctx,
                require_streaming: true,
                require_tool_calling: false,
            },
            &variants,
            |_| true,
            |v| {
                if v.provider_id == "tokenmurah" {
                    catalog::build_variant_catalog(
                        &v.provider_id,
                        &v.id,
                        &[
                            "deepseek-chat".to_string(),
                            "qwen2.5-vl-72b-instruct".to_string(),
                        ],
                        true,
                        true,
                    )
                    .unwrap()
                } else {
                    catalog::static_models_for_provider(&v.provider_id, true)
                }
            },
        )
        .unwrap();
        assert_eq!(ok.resolved.primary_api_model, "qwen2.5-vl-72b-instruct");
        assert!(!ok.metadata.auto_selected);

        // Incompatible custom model (text-only deepseek-chat for image) -> automatically selects compatible alternative
        cfg.quick.attachment_model = Some("deepseek-chat".to_string());
        let fallback_decision = resolve_adaptive_route(
            &cfg,
            &AdaptiveRoutingInput {
                mode: AIResponseMode::Quick,
                user_prompt: "Read this receipt",
                attachments: &img_ctx,
                require_streaming: true,
                require_tool_calling: false,
            },
            &variants,
            |_| true,
            |v| {
                if v.provider_id == "tokenmurah" {
                    catalog::build_variant_catalog(
                        &v.provider_id,
                        &v.id,
                        &["deepseek-chat".to_string()],
                        true,
                        true,
                    )
                    .unwrap()
                } else {
                    catalog::static_models_for_provider(&v.provider_id, true)
                }
            },
        )
        .unwrap();
        assert_eq!(fallback_decision.resolved.primary_provider, "gemini");
        assert!(fallback_decision.primary_capabilities.vision);
        assert!(fallback_decision.metadata.auto_selected);
    }

    #[test]
    fn errors_explicitly_when_no_compatible_vision_model_exists() {
        let v_tm = mk_variant("tm-1", "tokenmurah", "TokenMurah");
        let variants = [v_tm.clone()];

        let mut cfg = RoutingConfig::recommended_defaults();
        cfg.quick.provider = "tokenmurah".to_string();
        cfg.quick.variant_id = Some("tm-1".to_string());
        cfg.quick.model = "deepseek-chat".to_string();
        cfg.quick.fallback_provider = None;
        cfg.quick.fallback_variant_id = None;
        cfg.quick.fallback_model = None;

        let err = resolve_adaptive_route(
            &cfg,
            &AdaptiveRoutingInput {
                mode: AIResponseMode::Quick,
                user_prompt: "Describe image",
                attachments: &[AttachmentRoutingContext {
                    mime_type: "image/png".to_string(),
                    category: "image".to_string(),
                    size_bytes: 10_000,
                    page_count: None,
                    sheet_count: None,
                    has_adapted_text: false,
                }],
                require_streaming: true,
                require_tool_calling: false,
            },
            &variants,
            |_| true,
            |v| {
                catalog::build_variant_catalog(
                    &v.provider_id,
                    &v.id,
                    &["deepseek-chat".to_string()],
                    true,
                    true,
                )
                .unwrap()
            },
        )
        .unwrap_err();

        assert!(err.contains("Vision"));
    }
}
