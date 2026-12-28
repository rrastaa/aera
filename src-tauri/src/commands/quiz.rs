use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;
use uuid::Uuid;

use crate::AppState;
use crate::ai::gateway::AIGateway;
use crate::ai::providers::{AIMessage, AIResponseMode};
use crate::commands::ai::generate_oneshot_text_for_mode;
use crate::database::repositories::productivity as prod_repo;
use crate::database::repositories::quiz::{self as quiz_repo, QuizQuestion, QuizSetRecord};
use crate::files::{adapters, python_reports, storage};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizBlueprintTopic {
    pub id: String,
    pub title: String,
    pub key_points: String,
    pub question_count: usize,
    #[serde(default)]
    pub suggest_visual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizBlueprint {
    pub suggested_title: String,
    pub total_questions: usize,
    pub summary: String,
    pub topics: Vec<QuizBlueprintTopic>,
    pub pdf_image_count: usize,
}

#[derive(Debug, Deserialize)]
pub struct PlanQuizBlueprintInput {
    pub title: Option<String>,
    pub raw_text: Option<String>,
    #[serde(default)]
    pub file_ids: Vec<String>,
    #[serde(default)]
    pub note_ids: Vec<String>,
    pub source_mode: String,
    pub difficulty: String,
    #[serde(default)]
    pub custom_instructions: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub variant_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GenerateQuizInput {
    pub title: Option<String>,
    pub raw_text: Option<String>,
    #[serde(default)]
    pub file_ids: Vec<String>,
    #[serde(default)]
    pub note_ids: Vec<String>,
    /// "strict" (only from provided material) | "enriched" (may add relevant concepts/examples)
    pub source_mode: String,
    pub question_count: usize,
    /// "easy" | "medium" | "hard" | "mixed"
    pub difficulty: String,
    /// "mcq" | "true_false" | "mixed"
    pub question_type: String,
    /// "none" | "auto" | "charts_svg" | "pdf_only"
    #[serde(default)]
    pub visual_mode: Option<String>,
    /// Optional approved topic blueprint from `plan_quiz_blueprint` for 100% full-coverage generation
    #[serde(default)]
    pub blueprint_topics: Option<Vec<QuizBlueprintTopic>>,
    #[serde(default)]
    pub custom_instructions: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub variant_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

struct ExtractedPdfVisual {
    ref_id: String,
    page_number: Option<usize>,
    data_url: String,
    width: u32,
    height: u32,
}

fn collect_material_and_pdf_images(
    state: &AppState,
    raw_text: Option<&str>,
    file_ids: &[String],
    note_ids: &[String],
    extract_pdf_images: bool,
) -> Result<(String, Vec<String>, Vec<ExtractedPdfVisual>), String> {
    let mut combined_material = String::new();
    let mut source_labels: Vec<String> = Vec::new();
    let mut pdf_visuals: Vec<ExtractedPdfVisual> = Vec::new();

    if let Some(raw) = raw_text.map(str::trim).filter(|s| !s.is_empty()) {
        combined_material.push_str("=== MATERI TEKS ===\n");
        combined_material.push_str(raw);
        combined_material.push_str("\n\n");
        let words = raw.split_whitespace().count();
        source_labels.push(format!("Teks ({words} kata)"));
    }

    for fid in file_ids {
        if let Ok((rec, bytes)) = storage::read_file_bytes(&state.database, &state.app_data_dir, fid) {
            if let Ok(repr) = adapters::extract_document_representation(
                &rec.extension,
                &rec.mime_type,
                &bytes,
                28_000,
                None,
            ) {
                if !repr.text.trim().is_empty() {
                    combined_material.push_str(&format!("=== FILE: {} ===\n", rec.display_name));
                    combined_material.push_str(&repr.text);
                    combined_material.push_str("\n\n");
                    source_labels.push(rec.display_name.clone());
                }
            }
            if extract_pdf_images
                && rec.extension.eq_ignore_ascii_case("pdf")
                && pdf_visuals.len() < 8
            {
                if let Ok(imgs) = adapters::extract_pdf_embedded_images(&bytes, 8 - pdf_visuals.len())
                {
                    for img in imgs {
                        // Skip tiny icon/logo images (< 120px)
                        if img.width < 120 || img.height < 80 {
                            continue;
                        }
                        let ref_id = format!("PDF_IMAGE_{}", pdf_visuals.len());
                        let b64 = adapters::encode_base64(&img.bytes);
                        let data_url = format!("data:{};base64,{}", img.mime_type, b64);
                        pdf_visuals.push(ExtractedPdfVisual {
                            ref_id,
                            page_number: img.page_hint,
                            data_url,
                            width: img.width,
                            height: img.height,
                        });
                    }
                }
            }
        }
    }

    if !note_ids.is_empty() {
        let note_filter = crate::productivity::models::NoteFilter::default();
        if let Ok(all_notes) = prod_repo::list_notes(&state.database, &note_filter) {
            for nid in note_ids {
                if let Some(note) = all_notes.iter().find(|n| &n.id == nid) {
                    if !note.content.trim().is_empty() {
                        combined_material.push_str(&format!("=== NOTE: {} ===\n", note.title));
                        combined_material.push_str(&note.content);
                        combined_material.push_str("\n\n");
                        source_labels.push(format!("Note: {}", note.title));
                    }
                }
            }
        }
    }

    let trimmed_material = combined_material.trim().to_string();
    if trimmed_material.len() < 30 {
        return Err(
            "Materi terlalu singkat atau kosong. Masukkan teks, pilih file, atau pilih catatan Notes terlebih dahulu."
                .to_string(),
        );
    }

    Ok((trimmed_material, source_labels, pdf_visuals))
}

fn extract_json_slice(raw: &str) -> &str {
    let trimmed = raw.trim();
    let stripped = if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let body_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let body = &after[body_start..];
        if let Some(end) = body.rfind("```") {
            body[..end].trim()
        } else {
            body.trim()
        }
    } else {
        trimmed
    };

    if stripped.starts_with('{') || stripped.starts_with('[') {
        stripped
    } else if let Some(obj_idx) = stripped.find('{') {
        if let Some(obj_end) = stripped.rfind('}') {
            &stripped[obj_idx..=obj_end]
        } else {
            stripped
        }
    } else if let Some(arr_idx) = stripped.find('[') {
        if let Some(arr_end) = stripped.rfind(']') {
            &stripped[arr_idx..=arr_end]
        } else {
            stripped
        }
    } else {
        stripped
    }
}

/// Sanitizes an AI-generated inline `<svg>` snippet to prevent XSS (`<script>`, `on*`, `javascript:`).
pub fn sanitize_inline_svg(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let start = trimmed.find("<svg")?;
    let end = trimmed.rfind("</svg>")?;
    let mut svg = trimmed[start..end + 6].to_string();
    let lower = svg.to_lowercase();
    if lower.contains("<script")
        || lower.contains("javascript:")
        || lower.contains("<foreignobject")
        || lower.contains("onload=")
        || lower.contains("onerror=")
        || lower.contains("onclick=")
        || lower.contains("onmouseover=")
    {
        return None;
    }
    if svg.len() > 40_000 {
        return None;
    }
    // Ensure responsive sizing if missing
    if !lower.contains("max-width") && !lower.contains("class=") {
        svg = svg.replacen("<svg", "<svg style=\"max-width:100%;height:auto;\"", 1);
    }
    Some(svg)
}

fn parse_blueprint_from_ai_response(
    raw: &str,
    fallback_title: &str,
    pdf_image_count: usize,
) -> Result<QuizBlueprint, String> {
    let json_slice = extract_json_slice(raw);
    let parsed: Value = serde_json::from_str(json_slice)
        .map_err(|e| format!("Gagal mem-parse JSON blueprint dari AI: {e}"))?;

    let suggested_title = parsed
        .get("suggested_title")
        .or_else(|| parsed.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_title)
        .to_string();

    let summary = parsed
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("Seluruh topik materi telah dipetakan agar 100% konsep terlatih.")
        .to_string();

    let arr = parsed
        .get("topics")
        .and_then(Value::as_array)
        .ok_or_else(|| "Respons AI tidak mengandung daftar 'topics'.".to_string())?;

    let mut topics = Vec::new();
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if title.is_empty() {
            continue;
        }
        let key_points = obj
            .get("key_points")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let question_count = obj
            .get("question_count")
            .or_else(|| obj.get("recommended_count"))
            .and_then(Value::as_u64)
            .unwrap_or(3)
            .clamp(1, 30) as usize;
        let suggest_visual = obj
            .get("suggest_visual")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        topics.push(QuizBlueprintTopic {
            id: Uuid::new_v4().to_string(),
            title,
            key_points,
            question_count,
            suggest_visual,
        });
    }

    if topics.is_empty() {
        return Err("AI tidak menemukan topik pada materi. Coba tambahkan materi lebih lengkap.".to_string());
    }

    let total_questions: usize = topics.iter().map(|t| t.question_count).sum();
    Ok(QuizBlueprint {
        suggested_title,
        total_questions,
        summary,
        topics,
        pdf_image_count,
    })
}

/// Balances answer positions across all MCQ questions in a quiz so A, B, C, D each occur
/// ~25% of the time (never clustering on A), while also shuffling distractor order cleanly.
fn balance_quiz_answer_positions(questions: &mut [QuizQuestion]) {
    let mcq_indices: Vec<usize> = questions
        .iter()
        .enumerate()
        .filter(|(_, q)| q.options.len() >= 3)
        .map(|(idx, _)| idx)
        .collect();
    if mcq_indices.is_empty() {
        return;
    }

    // Build a balanced pool of target slots [0, 1, 2, 3, 0, 1, 2, 3, ...] and shuffle the pool
    let mut target_slots: Vec<usize> = (0..mcq_indices.len()).map(|i| i % 4).collect();
    let pool_seed = Uuid::new_v4().into_bytes();
    for i in (1..target_slots.len()).rev() {
        let j = (pool_seed[i % pool_seed.len()] as usize) % (i + 1);
        target_slots.swap(i, j);
    }

    for (pos, &q_idx) in mcq_indices.iter().enumerate() {
        let q = &mut questions[q_idx];
        let n = q.options.len();
        let target = target_slots[pos] % n;
        let correct_text = match q.options.get(q.correct_index) {
            Some(t) => t.clone(),
            None => continue,
        };
        let mut distractors: Vec<String> = q
            .options
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != q.correct_index)
            .map(|(_, s)| s.clone())
            .collect();
        let d_seed = Uuid::new_v4().into_bytes();
        for i in (1..distractors.len()).rev() {
            let j = (d_seed[i % d_seed.len()] as usize) % (i + 1);
            distractors.swap(i, j);
        }
        let mut rebuilt = Vec::with_capacity(n);
        let mut d_iter = distractors.into_iter();
        for slot in 0..n {
            if slot == target {
                rebuilt.push(correct_text.clone());
            } else if let Some(d) = d_iter.next() {
                rebuilt.push(d);
            }
        }
        q.options = rebuilt;
        q.correct_index = target;
    }
}

fn parse_quiz_questions_from_ai_response(
    raw: &str,
    app_data_dir: Option<&std::path::Path>,
    pdf_map: &HashMap<String, String>,
) -> Result<Vec<QuizQuestion>, String> {
    let json_slice = extract_json_slice(raw);
    let parsed: Value = serde_json::from_str(json_slice)
        .map_err(|e| format!("Gagal mem-parse JSON soal dari AI: {e}"))?;

    let arr = if let Some(a) = parsed.as_array() {
        a.clone()
    } else if let Some(a) = parsed.get("questions").and_then(Value::as_array) {
        a.clone()
    } else {
        return Err("Format respons AI tidak mengandung daftar 'questions'.".to_string());
    };

    let mut out = Vec::new();
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let question = obj
            .get("question")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if question.is_empty() {
            continue;
        }
        let options: Vec<String> = obj
            .get("options")
            .and_then(Value::as_array)
            .map(|opts| {
                opts.iter()
                    .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if options.len() < 2 {
            continue;
        }
        let raw_correct = obj
            .get("correct_index")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let correct_index = raw_correct.min(options.len() - 1);
        let q_type = obj
            .get("question_type")
            .and_then(Value::as_str)
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| s == "mcq" || s == "true_false")
            .unwrap_or_else(|| {
                if options.len() == 2 {
                    "true_false".to_string()
                } else {
                    "mcq".to_string()
                }
            });
        let explanation = obj
            .get("explanation")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Jawaban ini sesuai dengan konsep pada materi.")
            .to_string();
        let source_excerpt = obj
            .get("source_excerpt")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        // Optional visual resolution (matplotlib -> PNG data URL, svg -> sanitized inline SVG, pdf_image -> mapped data URL)
        let raw_vkind = obj
            .get("visual_kind")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase());
        let visual_caption = obj
            .get("visual_caption")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut visual_kind: Option<String> = None;
        let mut visual_data_url: Option<String> = None;
        let mut visual_svg: Option<String> = None;

        match raw_vkind.as_deref() {
            Some("matplotlib") => {
                if let (Some(dir), Some(py_code)) = (
                    app_data_dir,
                    obj.get("matplotlib_code")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                ) {
                    if let Ok(data_url) =
                        python_reports::render_matplotlib_chart_to_data_url(dir, py_code)
                    {
                        visual_kind = Some("matplotlib".to_string());
                        visual_data_url = Some(data_url);
                    }
                }
            }
            Some("svg") => {
                if let Some(raw_svg) = obj.get("visual_svg").and_then(Value::as_str) {
                    if let Some(clean_svg) = sanitize_inline_svg(raw_svg) {
                        visual_kind = Some("svg".to_string());
                        visual_svg = Some(clean_svg);
                    }
                }
            }
            Some("pdf_image") => {
                if let Some(ref_id) = obj
                    .get("pdf_image_ref")
                    .and_then(Value::as_str)
                    .map(str::trim)
                {
                    if let Some(url) = pdf_map.get(ref_id) {
                        visual_kind = Some("pdf_image".to_string());
                        visual_data_url = Some(url.clone());
                    }
                }
            }
            _ => {}
        }

        let has_visual = visual_kind.is_some();
        out.push(QuizQuestion {
            id: Uuid::new_v4().to_string(),
            question,
            question_type: q_type,
            options,
            correct_index,
            explanation,
            source_excerpt,
            visual_kind,
            visual_data_url,
            visual_svg,
            visual_caption: if has_visual { visual_caption } else { None },
        });
    }

    if out.is_empty() {
        return Err("AI tidak menghasilkan soal kuis yang valid. Coba ulangi lagi.".to_string());
    }
    Ok(out)
}

#[tauri::command]
pub async fn plan_quiz_blueprint(
    input: PlanQuizBlueprintInput,
    state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<QuizBlueprint, String> {
    let (trimmed_material, source_labels, pdf_visuals) = collect_material_and_pdf_images(
        &state,
        input.raw_text.as_deref(),
        &input.file_ids,
        &input.note_ids,
        true,
    )?;

    let bounded_material: String = trimmed_material.chars().take(36_000).collect();
    let scope_note = if input.source_mode.eq_ignore_ascii_case("enriched") {
        "Mode Enriched: petakan seluruh sub-topik utama materi ditambah ruang untuk 1-2 soal pengayaan/studi kasus."
    } else {
        "Mode Strict: petakan 100% seluruh sub-topik/bab/konsep yang tertulis di materi tanpa melewatkan satu bagian pun."
    };

    let custom_clause = input
        .custom_instructions
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\nINSTRUKSI KHUSUS USER (WAJIB DIPRIORITASKAN): {s}\n"))
        .unwrap_or_default();

    let system_prompt = format!(
        "Kamu adalah perancang kurikulum & kuis ujian profesional di AERA.\n\
         Tugasmu adalah menganalisis SELURUH materi di bawah secara menyeluruh untuk membuat BLUEPRINT 100% CAKUPAN MATERI sebelum soal digenerate.\n\
         {scope_note}\n\
         Tingkat kesulitan target: {}.{custom_clause}\n\
         Pecah materi menjadi daftar sub-topik yang lengkap (dari awal sampai akhir materi, jangan ada bab/subbab yang terlewat!), lalu tentukan jumlah soal ideal (biasanya 2–6 soal per sub-topik tergantung kepadatan materi) agar seluruh konsep benar-benar terlatih.\n\
         Tandai `suggest_visual: true` jika sub-topik tersebut memiliki data angka, grafik, rumus fungsi, proses/alur, atau konsep yang cocok dibuatkan grafik matplotlib atau diagram SVG.\n\
         ATURAN OUTPUT: Balas HANYA dengan JSON valid:\n\
         {{\n\
           \"suggested_title\": \"Judul kuis lengkap\",\n\
           \"summary\": \"Ringkasan 1 kalimat cakupan materi & total estimasi soal\",\n\
           \"topics\": [\n\
             {{\n\
               \"title\": \"Nama Sub-Topik / Bab\",\n\
               \"key_points\": \"Poin-poin kunci spesifik yang wajib diuji\",\n\
               \"question_count\": 3,\n\
               \"suggest_visual\": false\n\
             }}\n\
           ]\n\
         }}",
        input.difficulty
    );

    let messages = vec![
        AIMessage {
            role: "system".to_string(),
            content: system_prompt,
        },
        AIMessage {
            role: "user".to_string(),
            content: format!("Analisis seluruh materi berikut:\n\n{bounded_material}"),
        },
    ];

    let override_target = input
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|p| (p.to_string(), input.variant_id.clone(), input.model.clone()));

    let raw_ai = generate_oneshot_text_for_mode(
        &state.app_data_dir,
        &state.database,
        gateway.as_ref(),
        AIResponseMode::Conversation,
        messages,
        override_target,
    )
    .await?;

    let fallback_title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            source_labels
                .first()
                .map(|s| format!("Quiz 100%: {s}"))
                .unwrap_or_else(|| "Quiz 100% Materi".to_string())
        });

    parse_blueprint_from_ai_response(&raw_ai, &fallback_title, pdf_visuals.len())
}

#[tauri::command]
pub async fn generate_quiz_set(
    input: GenerateQuizInput,
    state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<QuizSetRecord, String> {
    let visual_mode = input
        .visual_mode
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "none".to_string());
    let want_pdf_images = visual_mode == "auto" || visual_mode == "pdf_only";
    let want_charts_svg = visual_mode == "auto" || visual_mode == "charts_svg";

    let (trimmed_material, source_labels, pdf_visuals) = collect_material_and_pdf_images(
        &state,
        input.raw_text.as_deref(),
        &input.file_ids,
        &input.note_ids,
        want_pdf_images,
    )?;

    let pdf_map: HashMap<String, String> = pdf_visuals
        .iter()
        .map(|v| (v.ref_id.clone(), v.data_url.clone()))
        .collect();

    let bounded_material: String = trimmed_material.chars().take(32_000).collect();
    let source_mode = if input.source_mode.eq_ignore_ascii_case("enriched") {
        "enriched"
    } else {
        "strict"
    };
    let difficulty = match input.difficulty.to_ascii_lowercase().as_str() {
        "easy" | "medium" | "hard" | "mixed" => input.difficulty.to_ascii_lowercase(),
        _ => "medium".to_string(),
    };
    let question_type = match input.question_type.to_ascii_lowercase().as_str() {
        "mcq" | "true_false" | "mixed" => input.question_type.to_ascii_lowercase(),
        _ => "mcq".to_string(),
    };

    let scope_rule = if source_mode == "strict" {
        "STRICT SOURCE RULE (WAJIB DIPATUHI): Buat 100% soal, opsi jawaban, dan pembahasan HANYA dari fakta dan informasi yang tertulis secara eksplisit di dalam MATERI di bawah. DILARANG menambahkan fakta eksternal di luar materi! Wajib sertakan `source_excerpt` berupa kutipan singkat kalimat dari materi asli yang mendasari jawaban benar."
    } else {
        "ENRICHED SOURCE RULE: Gunakan MATERI di bawah sebagai dasar utama, namun kamu BOLEH memperkaya soal dengan studi kasus singkat, contoh aplikasi nyata, atau konsep pengayaan yang sangat relevan agar melatih pemahaman mendalam."
    };

    let type_rule = match question_type.as_str() {
        "true_false" => "Semua soal bertipe `true_false` dengan tepat 2 opsi: [\"Benar\", \"Salah\"].",
        "mixed" => "Campurkan soal `mcq` (tepat 4 opsi singkat & jelas) dan `true_false` (tepat 2 opsi [\"Benar\", \"Salah\"]).",
        _ => "Semua soal bertipe `mcq` (pilihan ganda ala Kahoot) dengan tepat 4 opsi jawaban yang masuk akal, ringkas, dan hanya 1 yang benar.",
    };

    let custom_clause = input
        .custom_instructions
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\nINSTRUKSI KHUSUS / IMPROVISASI USER (PRIORITAS TINGGI — WAJIB DIIKUTI): {s}\n"))
        .unwrap_or_default();

    let mut visual_rule = String::new();
    if want_charts_svg || (want_pdf_images && !pdf_visuals.is_empty()) {
        visual_rule.push_str("\nATURAN VISUAL SOAL (gunakan pada soal yang relevan, atau pada SEMUA soal jika diminta di instruksi khusus user):\n");
        if want_charts_svg {
            visual_rule.push_str(
                "- Untuk soal data, grafik fungsi, statistik, atau perbandingan angka: sertakan `\"visual_kind\": \"matplotlib\"`, `\"visual_caption\": \"...\"`, dan `\"matplotlib_code\": \"...\"` (script matplotlib Python singkat menggunakan `plt` & `OUTPUT_PATH` yang sudah terdefinisi; akhiri dengan `plt.tight_layout(); plt.savefig(OUTPUT_PATH, dpi=150, bbox_inches='tight')`). JANGAN tulis jawaban di grafik!\n\
                 - Untuk diagram skematik, geometri, struktur data, atau flowchart sederhana: sertakan `\"visual_kind\": \"svg\"`, `\"visual_caption\": \"...\"`, dan `\"visual_svg\": \"<svg viewBox='0 0 420 220' xmlns='http://www.w3.org/2000/svg'>...</svg>\"` (gunakan warna terang/kontras pada background gelap `#0f172a`, tanpa `<script>`).\n",
            );
        }
        if want_pdf_images && !pdf_visuals.is_empty() {
            let catalog_lines: Vec<String> = pdf_visuals
                .iter()
                .map(|v| {
                    format!(
                        "  - {} (halaman {}, {}x{}px)",
                        v.ref_id,
                        v.page_number
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "?".to_string()),
                        v.width,
                        v.height
                    )
                })
                .collect();
            visual_rule.push_str(&format!(
                "- Gambar asli dari PDF materi tersedia:\n{}\n  Untuk merujuk gambar PDF pada soal, sertakan `\"visual_kind\": \"pdf_image\"`, `\"pdf_image_ref\": \"PDF_IMAGE_0\"`, dan `\"visual_caption\": \"...\"`.\n",
                catalog_lines.join("\n")
            ));
        }
    }

    let override_target = input
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|p| (p.to_string(), input.variant_id.clone(), input.model.clone()));

    // Build generation batches: either per-topic blueprint batches (100% coverage!) or standard 20-question batches
    let mut batch_specs: Vec<(usize, String)> = Vec::new();
    if let Some(ref topics) = input.blueprint_topics {
        let active_topics: Vec<&QuizBlueprintTopic> =
            topics.iter().filter(|t| t.question_count > 0).collect();
        let mut cur_count = 0usize;
        let mut cur_lines: Vec<String> = Vec::new();
        for t in active_topics {
            if cur_count > 0 && cur_count + t.question_count > 15 {
                batch_specs.push((
                    cur_count,
                    format!(
                        "\nWAJIB CAKUP 100% SUB-TOPIK BERIKUT DENGAN KUOTA EKSAK:\n{}\n",
                        cur_lines.join("\n")
                    ),
                ));
                cur_count = 0;
                cur_lines.clear();
            }
            cur_count += t.question_count;
            cur_lines.push(format!(
                "- [{} soal] {}: {}{}",
                t.question_count,
                t.title,
                t.key_points,
                if t.suggest_visual {
                    " (utamakan visual grafik/diagram)"
                } else {
                    ""
                }
            ));
        }
        if cur_count > 0 {
            batch_specs.push((
                cur_count,
                format!(
                    "\nWAJIB CAKUP 100% SUB-TOPIK BERIKUT DENGAN KUOTA EKSAK:\n{}\n",
                    cur_lines.join("\n")
                ),
            ));
        }
    }

    if batch_specs.is_empty() {
        let total_requested = input.question_count.max(1);
        let mut rem = total_requested;
        while rem > 0 {
            let chunk = rem.min(20);
            batch_specs.push((chunk, String::new()));
            rem -= chunk;
        }
    }

    let mut all_questions: Vec<QuizQuestion> = Vec::new();
    let mut ai_title: Option<String> = None;

    for (batch_count, topic_directive) in batch_specs {
        let dedup_clause = if all_questions.is_empty() {
            String::new()
        } else {
            let prev_list: Vec<String> = all_questions
                .iter()
                .rev()
                .take(40)
                .map(|q| format!("- {}", q.question))
                .collect();
            format!(
                "\nJANGAN MENGULANG pertanyaan berikut yang sudah dibuat sebelumnya:\n{}\n",
                prev_list.join("\n")
            )
        };

        let system_prompt = format!(
            "Kamu adalah pembuat kuis interaktif ala Kahoot profesional di AERA.\n\
             Buat tepat {batch_count} soal kuis berkualitas tinggi dalam bahasa yang sama dengan materi (Indonesia jika materi bahasa Indonesia).\n\
             {scope_rule}\n\
             {type_rule}\n\
             Variasikan posisi `correct_index` secara merata antara 0, 1, 2, dan 3 (JANGAN selalu di indeks 0).\n\
             Tingkat kesulitan: {difficulty}.{custom_clause}{topic_directive}{visual_rule}{dedup_clause}\n\
             ATURAN OUTPUT: Balas HANYA dengan JSON valid tanpa teks pengantar atau penutup, mengikuti skema berikut:\n\
             {{\n\
               \"title\": \"Judul kuis yang singkat & menarik\",\n\
               \"questions\": [\n\
                 {{\n\
                   \"question\": \"Pertanyaan yang jelas dan padat (maks 2 kalimat)\",\n\
                   \"question_type\": \"mcq\",\n\
                   \"options\": [\"Opsi A\", \"Opsi B\", \"Opsi C\", \"Opsi D\"],\n\
                   \"correct_index\": 0,\n\
                   \"explanation\": \"Penjelasan singkat mengapa jawaban tersebut benar.\",\n\
                   \"source_excerpt\": \"Kutipan singkat dari materi (wajib jika mode strict)\",\n\
                   \"visual_kind\": null,\n\
                   \"visual_caption\": null,\n\
                   \"matplotlib_code\": null,\n\
                   \"visual_svg\": null,\n\
                   \"pdf_image_ref\": null\n\
                 }}\n\
               ]\n\
             }}"
        );

        let messages = vec![
            AIMessage {
                role: "system".to_string(),
                content: system_prompt,
            },
            AIMessage {
                role: "user".to_string(),
                content: format!("Berikut materinya:\n\n{bounded_material}"),
            },
        ];

        let raw_ai = generate_oneshot_text_for_mode(
            &state.app_data_dir,
            &state.database,
            gateway.as_ref(),
            AIResponseMode::Conversation,
            messages,
            override_target.clone(),
        )
        .await?;

        if ai_title.is_none() {
            ai_title = serde_json::from_str::<Value>(extract_json_slice(&raw_ai))
                .ok()
                .and_then(|v| v.get("title").and_then(Value::as_str).map(str::to_string));
        }

        let batch_qs = parse_quiz_questions_from_ai_response(
            &raw_ai,
            if want_charts_svg {
                Some(&state.app_data_dir)
            } else {
                None
            },
            &pdf_map,
        )?;
        all_questions.extend(batch_qs);
    }

    if all_questions.is_empty() {
        return Err("AI tidak menghasilkan soal kuis yang valid. Coba ulangi lagi.".to_string());
    }

    balance_quiz_answer_positions(&mut all_questions);

    let final_title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(ai_title)
        .unwrap_or_else(|| {
            source_labels
                .first()
                .map(|s| format!("Quiz: {s}"))
                .unwrap_or_else(|| "Quiz Arena".to_string())
        });

    let source_summary = source_labels.join(" · ");
    quiz_repo::create_quiz_set(
        &state.database,
        &final_title,
        source_mode,
        &source_summary,
        &difficulty,
        &question_type,
        &all_questions,
    )
}

#[tauri::command]
pub fn list_quiz_sets(state: State<'_, AppState>) -> Result<Vec<QuizSetRecord>, String> {
    quiz_repo::list_quiz_sets(&state.database)
}

#[tauri::command]
pub fn get_quiz_set(
    quiz_id: String,
    state: State<'_, AppState>,
) -> Result<Option<QuizSetRecord>, String> {
    quiz_repo::get_quiz_set(&state.database, &quiz_id)
}

#[tauri::command]
pub fn delete_quiz_set(quiz_id: String, state: State<'_, AppState>) -> Result<(), String> {
    quiz_repo::delete_quiz_set(&state.database, &quiz_id)
}

#[tauri::command]
pub fn record_quiz_attempt(
    quiz_id: String,
    score: i64,
    correct_count: i64,
    total_count: i64,
    max_streak: i64,
    answers_json: String,
    state: State<'_, AppState>,
) -> Result<QuizSetRecord, String> {
    quiz_repo::record_quiz_attempt(
        &state.database,
        &quiz_id,
        score,
        correct_count,
        total_count,
        max_streak,
        &answers_json,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_and_raw_quiz_json_and_clamps_index() {
        let fenced = "```json\n{\"title\":\"Tes\",\"questions\":[{\"question\":\"2+2?\",\"question_type\":\"mcq\",\"options\":[\"3\",\"4\",\"5\",\"6\"],\"correct_index\":1,\"explanation\":\"2+2=4\",\"source_excerpt\":\"2+2 adalah 4\",\"visual_kind\":\"svg\",\"visual_svg\":\"<svg viewBox='0 0 100 50'><rect width='100' height='50'/></svg>\",\"visual_caption\":\"Diagram\"}]}\n```";
        let qs = parse_quiz_questions_from_ai_response(fenced, None, &HashMap::new())
            .expect("parse fenced");
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].options[qs[0].correct_index], "4");
        assert_eq!(qs[0].visual_kind.as_deref(), Some("svg"));
        assert!(qs[0].visual_svg.as_deref().unwrap_or("").contains("<svg"));
    }

    #[test]
    fn sanitizes_unsafe_svg_and_parses_blueprint() {
        assert!(sanitize_inline_svg("<svg><script>alert(1)</script></svg>").is_none());
        assert!(sanitize_inline_svg("<svg onload='alert(1)'></svg>").is_none());
        assert!(sanitize_inline_svg("<svg viewBox='0 0 100 100'><circle cx='50' cy='50' r='40'/></svg>").is_some());

        let bp_json = r#"{"suggested_title":"AI Full","summary":"3 topik utama","topics":[{"title":"Bab 1","key_points":"Definisi AI","question_count":4,"suggest_visual":false},{"title":"Bab 2","key_points":"Grafik ROC-AUC","question_count":5,"suggest_visual":true}]}"#;
        let bp = parse_blueprint_from_ai_response(bp_json, "Fallback", 2).expect("parse blueprint");
        assert_eq!(bp.total_questions, 9);
        assert_eq!(bp.topics.len(), 2);
        assert_eq!(bp.pdf_image_count, 2);

        // Verify balanced A/B/C/D answer distribution across 8 MCQ questions
        let mut qs: Vec<QuizQuestion> = (0..8)
            .map(|i| QuizQuestion {
                id: format!("q{i}"),
                question: format!("Q{i}"),
                question_type: "mcq".to_string(),
                options: vec!["Benar".into(), "Salah1".into(), "Salah2".into(), "Salah3".into()],
                correct_index: 0,
                explanation: "exp".into(),
                source_excerpt: None,
                visual_kind: None,
                visual_data_url: None,
                visual_svg: None,
                visual_caption: None,
            })
            .collect();
        balance_quiz_answer_positions(&mut qs);
        let mut counts = [0usize; 4];
        for q in &qs {
            assert_eq!(q.options[q.correct_index], "Benar");
            counts[q.correct_index] += 1;
        }
        assert_eq!(counts, [2, 2, 2, 2]);
    }
}
