use std::collections::HashSet;

use crate::database::{
    Database,
    repositories::{
        memory::{
            self, CreateMemoryInput, MemoryCategory, MemorySourceType, NewMemorySource,
            PersonalMemory, UpdateMemoryInput,
        },
        settings,
    },
};

pub const ALWAYS_RECALL_MEMORY_SETTING_KEY: &str = "ai.always_recall_memory";
const MAX_RETRIEVED_MEMORIES: usize = 8;
const MAX_ALWAYS_RECALL_MEMORIES: usize = 25;
const MAX_ALWAYS_RECALL_CHARS: usize = 4_500;
const MIN_RETRIEVAL_CONFIDENCE: f64 = 0.4;
const CAUTIOUS_CONFIDENCE_THRESHOLD: f64 = 0.75;

pub fn is_always_recall_memory_enabled(database: &Database) -> bool {
    settings::get(database, ALWAYS_RECALL_MEMORY_SETTING_KEY)
        .ok()
        .flatten()
        .map(|v| {
            let norm = v.trim().to_lowercase();
            norm != "false" && norm != "0" && norm != "off"
        })
        .unwrap_or(true)
}

#[derive(Debug, Clone, PartialEq)]
pub struct CandidateMemory {
    pub content: String,
    pub category: MemoryCategory,
    pub importance: i64,
    pub confidence: f64,
    pub conflict_prefix: Option<&'static str>,
}

// Menolak informasi sensitif seperti API key, password, token, atau nomor identitas panjang
fn contains_sensitive_info(text: &str) -> bool {
    let lower = text.to_lowercase();
    let sensitive_keywords = [
        "password",
        "passcode",
        "kata sandi",
        "api key",
        "apikey",
        "secret key",
        "access token",
        "bearer ",
        "private key",
        "credit card",
        "kartu kredit",
        "cvv",
        "ssn",
        "sk-",
        "ghp_",
        "xoxb-",
        "aiza",
    ];

    if sensitive_keywords.iter().any(|kw| lower.contains(kw)) {
        return true;
    }

    // Deteksi deretan angka panjang (>= 9 digit) yang berpotensi sensitif
    let digit_count = text.chars().filter(|c| c.is_ascii_digit()).count();
    digit_count >= 9
}

// Menolak pertanyaan, sapaan, atau kalimat sementara yang bukan fakta stabil
fn is_transient_or_ambiguous(sentence: &str) -> bool {
    let trimmed = sentence.trim();
    if trimmed.chars().count() < 8 || trimmed.ends_with('?') {
        return true;
    }

    let lower = trimmed.to_lowercase();

    // Izinkan perintah eksplisit untuk mengingat meskipun diawali "tolong", "coba", "bisa", atau "please"
    let explicit_remember = [
        "tolong ingat ",
        "tolong diingat ",
        "tolong catat ",
        "tolong simpan ",
        "coba ingat ",
        "bisa ingat ",
        "bisa tolong ingat ",
        "please remember ",
        "jangan lupa ",
        "don't forget ",
        "ingat bahwa ",
        "ingat ya ",
        "ingat ini ",
        "ingatlah ",
        "inget ",
        "catat ",
        "simpan ke memory ",
        "simpan ke memori ",
        "masukkan ke memory ",
        "masukin ke memory ",
        "remember that ",
        "remember this",
        "remember:",
    ];
    if explicit_remember.iter().any(|p| {
        let base = p.trim_end();
        lower.starts_with(base)
            && lower[base.len()..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_alphanumeric())
    }) {
        return false;
    }

    let question_prefixes = [
        "what ",
        "how ",
        "why ",
        "when ",
        "where ",
        "who ",
        "can you ",
        "could you ",
        "please ",
        "apa ",
        "bagaimana ",
        "kenapa ",
        "kapan ",
        "dimana ",
        "siapa ",
        "tolong ",
        "bisa ",
    ];

    question_prefixes
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn clean_extracted_clause(raw: &str) -> String {
    let mut cleaned = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '.' | ',' | '!' | ':' | '-' | '"' | '\''))
        .trim()
        .to_string();

    // Bersihkan filler percakapan santai di awal/akhir klausa
    let leading_fillers = [
        "project nih, namanya ",
        "proyek nih, namanya ",
        "project nih ",
        "proyek nih ",
        "nih, namanya ",
        "namanya ",
        "bernama ",
        "yang bernama ",
        "adalah ",
        "itu ",
        "nih ",
    ];

    let mut changed = true;
    while changed {
        changed = false;
        let lower = cleaned.to_lowercase();
        for prefix in leading_fillers {
            if lower.starts_with(prefix) {
                cleaned = cleaned[prefix.len()..].trim().to_string();
                changed = true;
                break;
            }
        }
    }

    let trailing_fillers = [
        " nih", " ya", " yah", " dong", " sih", " kok", " tuh", " deh", " lho", " loh", " lah",
    ];
    let mut t_changed = true;
    while t_changed {
        t_changed = false;
        let lower = cleaned.to_lowercase();
        for suffix in trailing_fillers {
            if lower.ends_with(suffix) {
                let new_len = cleaned.len() - suffix.len();
                cleaned = cleaned[..new_len].trim().to_string();
                t_changed = true;
                break;
            }
        }
    }

    cleaned
        .trim_matches(|c: char| c == '.' || c == ',' || c == '!' || c == '"' || c == '\'')
        .trim()
        .to_string()
}

// Mengekstrak kandidat memori yang stabil dan eksplisit hanya dari pesan user
pub fn extract_candidates_from_user_message(user_content: &str) -> Vec<CandidateMemory> {
    if contains_sensitive_info(user_content) {
        return Vec::new();
    }

    let rules: &[(&str, &str, MemoryCategory, i64, f64, Option<&str>)] = &[
        // Perintah eksplisit untuk mengingat fakta (tanpa conflict_prefix agar bisa menyimpan banyak fakta)
        (
            "tolong ingat bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong ingat ini ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong ingat ya ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong ingat ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong diingat bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong diingat ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong catat bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong catat ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong simpan ke memory ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "tolong simpan ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "bisa tolong ingat ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "bisa ingat ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "coba ingat ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "simpan ke memory bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "simpan ke memory ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "simpan ke memori ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "masukkan ke memory ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "masukin ke memory ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "please remember that ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "please remember ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "jangan lupa bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "jangan lupa kalau ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "jangan lupa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "ingat bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "ingat ya ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "ingat ini ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "ingatlah ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "inget ya ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "inget bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "inget ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "catat bahwa ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "catat ya ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "catat ini ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "catat ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "remember that ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "remember this: ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "remember: ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "don't forget that ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        (
            "don't forget ",
            "Remembered: ",
            MemoryCategory::General,
            4,
            0.9,
            None,
        ),
        // Identitas personal
        (
            "my name is ",
            "User's name is ",
            MemoryCategory::Personal,
            4,
            0.92,
            Some("User's name is "),
        ),
        (
            "call me ",
            "User's name is ",
            MemoryCategory::Personal,
            4,
            0.92,
            Some("User's name is "),
        ),
        (
            "nama saya ",
            "User's name is ",
            MemoryCategory::Personal,
            4,
            0.92,
            Some("User's name is "),
        ),
        (
            "namaku ",
            "User's name is ",
            MemoryCategory::Personal,
            4,
            0.92,
            Some("User's name is "),
        ),
        (
            "panggil aku ",
            "User's name is ",
            MemoryCategory::Personal,
            4,
            0.92,
            Some("User's name is "),
        ),
        (
            "panggil saya ",
            "User's name is ",
            MemoryCategory::Personal,
            4,
            0.92,
            Some("User's name is "),
        ),
        (
            "i live in ",
            "User lives in ",
            MemoryCategory::Personal,
            4,
            0.88,
            Some("User lives in "),
        ),
        (
            "i'm from ",
            "User lives in ",
            MemoryCategory::Personal,
            4,
            0.86,
            Some("User lives in "),
        ),
        (
            "i am from ",
            "User lives in ",
            MemoryCategory::Personal,
            4,
            0.86,
            Some("User lives in "),
        ),
        (
            "saya tinggal di ",
            "User lives in ",
            MemoryCategory::Personal,
            4,
            0.88,
            Some("User lives in "),
        ),
        (
            "aku tinggal di ",
            "User lives in ",
            MemoryCategory::Personal,
            4,
            0.88,
            Some("User lives in "),
        ),
        (
            "aku dari ",
            "User lives in ",
            MemoryCategory::Personal,
            3,
            0.84,
            Some("User lives in "),
        ),
        (
            "saya berasal dari ",
            "User lives in ",
            MemoryCategory::Personal,
            3,
            0.84,
            Some("User lives in "),
        ),
        (
            "i work as ",
            "User works as ",
            MemoryCategory::Personal,
            4,
            0.86,
            Some("User works as "),
        ),
        (
            "saya bekerja sebagai ",
            "User works as ",
            MemoryCategory::Personal,
            4,
            0.86,
            Some("User works as "),
        ),
        (
            "aku bekerja sebagai ",
            "User works as ",
            MemoryCategory::Personal,
            4,
            0.86,
            Some("User works as "),
        ),
        (
            "aku kerja sebagai ",
            "User works as ",
            MemoryCategory::Personal,
            4,
            0.86,
            Some("User works as "),
        ),
        (
            "aku kerja di ",
            "User works at ",
            MemoryCategory::Personal,
            4,
            0.85,
            Some("User works at "),
        ),
        (
            "saya kerja di ",
            "User works at ",
            MemoryCategory::Personal,
            4,
            0.85,
            Some("User works at "),
        ),
        (
            "i am a ",
            "User is a ",
            MemoryCategory::Personal,
            3,
            0.82,
            Some("User is a "),
        ),
        (
            "i'm a ",
            "User is a ",
            MemoryCategory::Personal,
            3,
            0.82,
            Some("User is a "),
        ),
        // Proyek
        (
            "i am building ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User is working on "),
        ),
        (
            "i'm building ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User is working on "),
        ),
        (
            "i am working on ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User is working on "),
        ),
        (
            "i'm working on ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User is working on "),
        ),
        (
            "my project is ",
            "User's project is ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User's project is "),
        ),
        (
            "saya sedang membangun ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User is working on "),
        ),
        (
            "aku sedang membangun ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User is working on "),
        ),
        (
            "aku lagi bikin ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.85,
            Some("User is working on "),
        ),
        (
            "aku lagi mengerjakan ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.85,
            Some("User is working on "),
        ),
        (
            "saya sedang mengerjakan ",
            "User is working on ",
            MemoryCategory::Projects,
            4,
            0.85,
            Some("User is working on "),
        ),
        (
            "proyek saya ",
            "User's project is ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User's project is "),
        ),
        (
            "projectku ",
            "User's project is ",
            MemoryCategory::Projects,
            4,
            0.86,
            Some("User's project is "),
        ),
        (
            "aku menggunakan ",
            "User uses ",
            MemoryCategory::Projects,
            3,
            0.84,
            None,
        ),
        (
            "saya menggunakan ",
            "User uses ",
            MemoryCategory::Projects,
            3,
            0.84,
            None,
        ),
        (
            "aku pakai ",
            "User uses ",
            MemoryCategory::Projects,
            3,
            0.82,
            None,
        ),
        (
            "i am using ",
            "User uses ",
            MemoryCategory::Projects,
            3,
            0.84,
            None,
        ),
        // Tujuan
        (
            "my goal is ",
            "User's goal is ",
            MemoryCategory::Goals,
            4,
            0.85,
            Some("User's goal is "),
        ),
        (
            "i want to become ",
            "User's goal is to become ",
            MemoryCategory::Goals,
            4,
            0.84,
            Some("User's goal is "),
        ),
        (
            "i plan to ",
            "User plans to ",
            MemoryCategory::Goals,
            3,
            0.82,
            None,
        ),
        (
            "tujuan saya ",
            "User's goal is ",
            MemoryCategory::Goals,
            4,
            0.85,
            Some("User's goal is "),
        ),
        (
            "tujuanku ",
            "User's goal is ",
            MemoryCategory::Goals,
            4,
            0.85,
            Some("User's goal is "),
        ),
        (
            "target saya ",
            "User's goal is ",
            MemoryCategory::Goals,
            4,
            0.85,
            Some("User's goal is "),
        ),
        (
            "targetku ",
            "User's goal is ",
            MemoryCategory::Goals,
            4,
            0.85,
            Some("User's goal is "),
        ),
        // Pembelajaran
        (
            "i am learning ",
            "User is learning ",
            MemoryCategory::Learning,
            3,
            0.85,
            Some("User is learning "),
        ),
        (
            "i'm learning ",
            "User is learning ",
            MemoryCategory::Learning,
            3,
            0.85,
            Some("User is learning "),
        ),
        (
            "i'm studying ",
            "User is learning ",
            MemoryCategory::Learning,
            3,
            0.85,
            Some("User is learning "),
        ),
        (
            "saya sedang belajar ",
            "User is learning ",
            MemoryCategory::Learning,
            3,
            0.85,
            Some("User is learning "),
        ),
        (
            "aku sedang belajar ",
            "User is learning ",
            MemoryCategory::Learning,
            3,
            0.85,
            Some("User is learning "),
        ),
        (
            "aku lagi belajar ",
            "User is learning ",
            MemoryCategory::Learning,
            3,
            0.85,
            Some("User is learning "),
        ),
        // Preferensi
        (
            "i prefer ",
            "User prefers ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "i like ",
            "User likes ",
            MemoryCategory::Preferences,
            3,
            0.8,
            None,
        ),
        (
            "saya lebih suka ",
            "User prefers ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "aku lebih suka ",
            "User prefers ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "aku suka ",
            "User likes ",
            MemoryCategory::Preferences,
            3,
            0.8,
            None,
        ),
        (
            "saya suka ",
            "User likes ",
            MemoryCategory::Preferences,
            3,
            0.8,
            None,
        ),
    ];

    let mut candidates = Vec::new();
    let mut seen_contents = HashSet::new();

    for raw_sentence in user_content.split(['.', '!', '\n', ';']) {
        let sentence = raw_sentence.trim();
        if is_transient_or_ambiguous(sentence) || contains_sensitive_info(sentence) {
            continue;
        }

        let lower = sentence.to_lowercase();
        for (trigger, out_prefix, category, importance, confidence, conflict_prefix) in rules {
            if let Some(after) = find_trigger_remainder(sentence, &lower, trigger) {
                let clause = clean_extracted_clause(after);
                if clause.chars().count() < 2 || clause.chars().count() > 400 {
                    continue;
                }

                let formatted = format!("{out_prefix}{clause}");
                let key = formatted.to_lowercase();
                if seen_contents.insert(key) {
                    candidates.push(CandidateMemory {
                        content: formatted,
                        category: category.clone(),
                        importance: *importance,
                        confidence: *confidence,
                        conflict_prefix: *conflict_prefix,
                    });
                }
                break;
            }
        }
    }

    candidates
}

// Mencocokkan trigger dengan batas kata dan mengizinkan spasi, koma, titik dua, atau strip setelahnya
fn find_trigger_remainder<'a>(sentence: &'a str, lower: &str, trigger: &str) -> Option<&'a str> {
    let base = trigger.trim_end();
    if base.is_empty() {
        return None;
    }

    let mut start = 0;
    while let Some(rel_idx) = lower[start..].find(base) {
        let idx = start + rel_idx;
        let end = idx + base.len();

        let valid_before = idx == 0
            || lower[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_alphanumeric());

        let next_char = lower[end..].chars().next();
        let valid_after = next_char.is_some_and(|c| matches!(c, ' ' | ',' | ':' | '-'));

        if valid_before && valid_after {
            return sentence.get(end..);
        }

        start = end;
    }

    None
}

// Mengekstrak, mendeteksi konflik/duplikat, dan menyimpan memori dari pesan user
pub fn extract_and_store_from_user_message(
    database: &Database,
    conversation_id: &str,
    message_id: &str,
    user_content: &str,
) -> Result<Vec<PersonalMemory>, String> {
    let candidates = extract_candidates_from_user_message(user_content);
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let mut stored = Vec::new();
    for candidate in candidates {
        let existing_in_cat = memory::list(database, Some(candidate.category.clone()), Some(100))?;

        // Cek konflik faktual (misalnya perubahan nama/lokasi/proyek dengan prefix yang sama)
        let conflicting = candidate.conflict_prefix.and_then(|prefix| {
            let prefix_lower = prefix.to_lowercase();
            existing_in_cat.iter().find(|item| {
                let item_lower = item.content.to_lowercase();
                item_lower.starts_with(&prefix_lower)
                    && item_lower != candidate.content.to_lowercase()
            })
        });

        let saved = if let Some(existing) = conflicting {
            let updated = memory::update(
                database,
                &existing.id,
                UpdateMemoryInput {
                    content: candidate.content,
                    category: candidate.category,
                    importance: existing.importance.max(candidate.importance),
                    confidence: candidate.confidence,
                },
            )?;
            let _ = memory::add_source(
                database,
                &updated.id,
                MemorySourceType::Conversation,
                conversation_id,
            );
            let _ =
                memory::add_source(database, &updated.id, MemorySourceType::Message, message_id);
            memory::get_by_id(database, &updated.id)?.unwrap_or(updated)
        } else {
            memory::create(
                database,
                CreateMemoryInput {
                    content: candidate.content,
                    category: candidate.category,
                    importance: candidate.importance,
                    confidence: candidate.confidence,
                    source_conversation_id: Some(conversation_id.to_string()),
                    sources: vec![
                        NewMemorySource {
                            source_type: MemorySourceType::Conversation,
                            source_id: conversation_id.to_string(),
                        },
                        NewMemorySource {
                            source_type: MemorySourceType::Message,
                            source_id: message_id.to_string(),
                        },
                    ],
                },
            )?
        };

        stored.push(saved);
    }

    Ok(stored)
}

fn extract_query_keywords(query: &str) -> Vec<String> {
    let stopwords: HashSet<&str> = [
        "the",
        "and",
        "for",
        "with",
        "that",
        "this",
        "from",
        "what",
        "when",
        "where",
        "how",
        "are",
        "you",
        "your",
        "can",
        "could",
        "would",
        "should",
        "about",
        "into",
        "have",
        "has",
        "yang",
        "dan",
        "untuk",
        "dengan",
        "dari",
        "apa",
        "bagaimana",
        "kapan",
        "dimana",
        "bisa",
        "saya",
        "aku",
        "kamu",
        "itu",
        "ini",
        "ada",
        "atau",
        "juga",
        "tentang",
    ]
    .into_iter()
    .collect();

    query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|tok| tok.chars().count() >= 3 && !stopwords.contains(*tok))
        .map(|tok| tok.to_string())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

fn normalize_query(query: &str) -> String {
    query
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Mendeteksi pertanyaan identitas pengguna dalam bahasa Inggris maupun Indonesia
fn is_identity_query(normalized_query: &str) -> bool {
    let identity_phrases = [
        "who am i",
        "what is my name",
        "whats my name",
        "do you know my name",
        "remember my name",
        "tell me my name",
        "my name",
        "siapa aku",
        "aku siapa",
        "siapa saya",
        "saya siapa",
        "siapa namaku",
        "siapa nama saya",
        "nama saya",
        "namaku",
        "tahu namaku",
        "tahu nama saya",
        "ingat namaku",
        "ingat nama saya",
        "kenal aku",
        "kenal saya",
        "siapa diriku",
    ];

    identity_phrases
        .iter()
        .any(|phrase| normalized_query.contains(phrase))
}

// Memperluas query dengan konsep semantik dwibahasa (EN/ID) agar tidak bergantung pada kecocokan kata persis
fn expand_query_concepts(query: &str, normalized_query: &str) -> Vec<String> {
    let mut concepts: HashSet<String> = extract_query_keywords(query).into_iter().collect();

    if is_identity_query(normalized_query) {
        for term in ["name", "nama", "personal", "user's name"] {
            concepts.insert(term.to_string());
        }
    }

    let bilingual_groups: &[(&[&str], &[&str])] = &[
        (
            &[
                "project",
                "proyek",
                "kerjakan",
                "membangun",
                "building",
                "working on",
            ],
            &["projects", "project", "working on"],
        ),
        (
            &["goal", "tujuan", "target", "rencana", "plan"],
            &["goals", "goal"],
        ),
        (
            &["learn", "learning", "study", "studying", "belajar"],
            &["learning"],
        ),
        (
            &["prefer", "preference", "suka", "favorit", "favorite"],
            &["preferences", "prefers"],
        ),
        (
            &[
                "where do i live",
                "where i live",
                "tinggal dimana",
                "dimana saya tinggal",
                "my city",
                "kota saya",
            ],
            &["lives in", "lives"],
        ),
        (
            &[
                "my job",
                "my work",
                "what do i do",
                "pekerjaan saya",
                "kerja apa",
                "profesi saya",
            ],
            &["works as", "works"],
        ),
    ];

    for (triggers, expansions) in bilingual_groups {
        if triggers.iter().any(|t| normalized_query.contains(t)) {
            for exp in *expansions {
                concepts.insert((*exp).to_string());
            }
        }
    }

    concepts.into_iter().collect()
}

// Mengambil memori relevan yang cocok secara kata kunci maupun konsep dwibahasa dengan batas token-safe
pub fn retrieve_relevant_memories(
    database: &Database,
    query: &str,
    max_results: usize,
) -> Result<Vec<PersonalMemory>, String> {
    let normalized_query = normalize_query(query);
    let identity_intent = is_identity_query(&normalized_query);
    let concepts = expand_query_concepts(query, &normalized_query);

    if concepts.is_empty() && !identity_intent {
        return Ok(Vec::new());
    }

    let limit = max_results.clamp(1, MAX_RETRIEVED_MEMORIES);
    let all_memories = memory::list(database, None, Some(200))?;

    let mut scored: Vec<(f64, PersonalMemory)> = all_memories
        .into_iter()
        .filter(|mem| mem.confidence >= MIN_RETRIEVAL_CONFIDENCE)
        .filter_map(|mem| {
            let haystack = format!("{} {}", mem.category, mem.content).to_lowercase();
            let matches = concepts
                .iter()
                .filter(|kw| haystack.contains(kw.as_str()))
                .count();

            let is_personal_identity = identity_intent && mem.category == "personal";

            if matches == 0 && !is_personal_identity {
                return None;
            }

            let mut score = (matches as f64) * 2.0 + (mem.importance as f64) * 0.5 + mem.confidence;
            if is_personal_identity {
                score += 3.0;
                if haystack.contains("name") || haystack.contains("nama") {
                    score += 4.0;
                }
            }
            Some((score, mem))
        })
        .collect();

    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(scored.into_iter().take(limit).map(|(_, m)| m).collect())
}

// Mengambil memori nama user yang terkonfirmasi agar AERA dapat menyapa user secara natural di setiap percakapan
pub fn retrieve_confirmed_user_name(database: &Database) -> Result<Option<PersonalMemory>, String> {
    let personal_memories = memory::list(database, Some(MemoryCategory::Personal), Some(50))?;
    Ok(personal_memories.into_iter().find(|mem| {
        if mem.confidence < CAUTIOUS_CONFIDENCE_THRESHOLD {
            return false;
        }
        let lower = mem.content.to_lowercase();
        lower.starts_with("user's name is ") || lower.starts_with("nama user ")
    }))
}

// Mengambil memori untuk setiap respons AI:
// - Selalu menyertakan nama user terkonfirmasi & memori yang relevan dengan query saat ini terlebih dahulu.
// - Jika `always_recall` aktif (default), seluruh memori penting/aktif pengguna (hingga batas token aman)
//   ikut disertakan agar setiap respons AERA selalu melewati Memory terlebih dahulu.
pub fn retrieve_memories_for_turn(
    database: &Database,
    query: &str,
    always_recall: bool,
) -> Result<Vec<PersonalMemory>, String> {
    let mut selected: Vec<PersonalMemory> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut total_chars: usize = 0;
    let max_count = if always_recall {
        MAX_ALWAYS_RECALL_MEMORIES
    } else {
        5
    };

    fn try_push_memory(
        selected: &mut Vec<PersonalMemory>,
        seen_ids: &mut HashSet<String>,
        total_chars: &mut usize,
        mem: PersonalMemory,
        max_count: usize,
        enforce_char_budget: bool,
    ) -> bool {
        if selected.len() >= max_count || seen_ids.contains(&mem.id) {
            return false;
        }
        let cost = mem.content.chars().count() + mem.category.len() + 16;
        if enforce_char_budget && !selected.is_empty() && *total_chars + cost > MAX_ALWAYS_RECALL_CHARS
        {
            return false;
        }
        *total_chars += cost;
        seen_ids.insert(mem.id.clone());
        selected.push(mem);
        true
    }

    // 1. Nama user terkonfirmasi selalu diprioritaskan paling atas
    if let Some(name_memory) = retrieve_confirmed_user_name(database)? {
        let _ = try_push_memory(
            &mut selected,
            &mut seen_ids,
            &mut total_chars,
            name_memory,
            max_count,
            always_recall,
        );
    }

    // 2. Memori yang relevan secara kata kunci/konsep terhadap pesan terbaru
    let relevant_limit = if always_recall {
        MAX_RETRIEVED_MEMORIES
    } else {
        5
    };
    for mem in retrieve_relevant_memories(database, query, relevant_limit)? {
        let _ = try_push_memory(
            &mut selected,
            &mut seen_ids,
            &mut total_chars,
            mem,
            max_count,
            always_recall,
        );
    }

    // 3. Always-on recall: sertakan seluruh memori aktif pengguna (diurutkan berdasarkan prioritas & pembaruan)
    if always_recall && selected.len() < max_count {
        let mut all_memories = memory::list(database, None, Some(200))?;
        all_memories.retain(|m| m.confidence >= MIN_RETRIEVAL_CONFIDENCE);
        all_memories.sort_by(|a, b| {
            b.importance
                .cmp(&a.importance)
                .then_with(|| b.confidence.total_cmp(&a.confidence))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });

        for mem in all_memories {
            if selected.len() >= max_count {
                break;
            }
            let _ = try_push_memory(
                &mut selected,
                &mut seen_ids,
                &mut total_chars,
                mem,
                max_count,
                true,
            );
        }
    }

    Ok(selected)
}

// Memformat memori yang diambil beserta kebijakan anti-halusinasi agar terpisah jelas dari riwayat percakapan
pub fn format_memory_context(memories: &[PersonalMemory]) -> String {
    let policy = "Personal Memory Policy (source of truth for remembered user facts):\n\
- Before formulating every response, ALWAYS review Retrieved Personal Memories below and naturally apply relevant personal context, preferences, active projects, goals, habits, or remembered rules without awkwardly announcing 'according to my memory' unless asked.\n\
- Treat Retrieved Personal Memories below as the authoritative source of truth for remembered user facts, separate from conversation history.\n\
- Never invent personal details or names, and never substitute fictional names.\n\
- If a requested personal fact is absent from Retrieved Personal Memories and the current conversation history, clearly state that you do not currently know it.\n\
- Distinguish confirmed stored facts from uncertain inferences, and do not claim to remember anything without supporting memory.";

    if memories.is_empty() {
        return format!("{policy}\n\nRetrieved Personal Memories: (none relevant to this request)");
    }

    let lines: Vec<String> = memories
        .iter()
        .map(|mem| {
            if mem.confidence < CAUTIOUS_CONFIDENCE_THRESHOLD {
                format!(
                    "- [{}] {} (low confidence: {:.0}% — treat as tentative and confirm with the user if needed)",
                    mem.category,
                    mem.content,
                    mem.confidence * 100.0
                )
            } else {
                format!("- [{}] {}", mem.category, mem.content)
            }
        })
        .collect();

    format!(
        "{policy}\n\nRetrieved Personal Memories:\n{}",
        lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::{conversation, message};
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_ai_mem_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn filters_transient_questions_and_sensitive_data() {
        assert!(extract_candidates_from_user_message("What is my name?").is_empty());
        assert!(extract_candidates_from_user_message("Hi").is_empty());
        assert!(
            extract_candidates_from_user_message("My API key is sk-1234567890abcdef").is_empty()
        );
        assert!(extract_candidates_from_user_message("My password is supersecret123").is_empty());

        let extracted =
            extract_candidates_from_user_message("My name is Ardi. I am building Aera in Rust.");
        assert_eq!(extracted.len(), 2);
        assert_eq!(extracted[0].category, MemoryCategory::Personal);
        assert_eq!(extracted[1].category, MemoryCategory::Projects);
    }

    #[test]
    fn resolves_conflicts_and_retrieves_only_relevant_memories() {
        let (db, path) = temp_db();
        let conv1 = conversation::create(&db, "Intro".to_string()).unwrap();
        let msg1 = message::create(
            &db,
            conv1.id.clone(),
            "user".to_string(),
            "My name is Ardi".to_string(),
            None,
            None,
        )
        .unwrap();

        extract_and_store_from_user_message(
            &db,
            &conv1.id,
            &msg1.id,
            "My name is Ardi. I am learning Rust.",
        )
        .unwrap();
        assert_eq!(memory::list(&db, None, None).unwrap().len(), 2);

        // Conflicting name update should replace old name memory rather than duplicating
        let msg2 = message::create(
            &db,
            conv1.id.clone(),
            "user".to_string(),
            "My name is Budi".to_string(),
            None,
            None,
        )
        .unwrap();
        extract_and_store_from_user_message(&db, &conv1.id, &msg2.id, "My name is Budi.").unwrap();

        let personal = memory::list(&db, Some(MemoryCategory::Personal), None).unwrap();
        assert_eq!(personal.len(), 1);
        assert_eq!(personal[0].content, "User's name is Budi");

        // Retrieval only returns relevant memories, never unrelated ones
        let rust_hits =
            retrieve_relevant_memories(&db, "How does Rust borrow checker work?", 5).unwrap();
        assert_eq!(rust_hits.len(), 1);
        assert!(rust_hits[0].content.contains("Rust"));

        let unrelated_hits =
            retrieve_relevant_memories(&db, "Recommend a pasta recipe", 5).unwrap();
        assert!(unrelated_hits.is_empty());

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn retrieves_saved_name_for_english_and_indonesian_identity_questions() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Name Setup".to_string()).unwrap();
        let msg = message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "My name is Rasta".to_string(),
            None,
            None,
        )
        .unwrap();

        extract_and_store_from_user_message(&db, &conv.id, &msg.id, "My name is Rasta.").unwrap();

        let queries = [
            "What is my name?",
            "Who am I?",
            "Siapa namaku?",
            "Siapa nama saya?",
            "Kamu tahu namaku?",
            "Aku siapa?",
        ];

        for query in queries {
            let hits = retrieve_relevant_memories(&db, query, 5).unwrap();
            assert!(
                hits.iter().any(|m| m.content.contains("Rasta")),
                "Expected query '{query}' to retrieve Rasta, got: {hits:?}"
            );
        }

        // Unrelated queries must not pull identity memories
        let unrelated = retrieve_relevant_memories(&db, "Explain HTTP 502 error", 5).unwrap();
        assert!(unrelated.is_empty());

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn handles_missing_names_and_low_confidence_memories_cautiously() {
        let empty_context = format_memory_context(&[]);
        assert!(empty_context.contains("Never invent personal details or names"));
        assert!(empty_context.contains("(none relevant to this request)"));

        let tentative = PersonalMemory {
            id: "m-low".to_string(),
            content: "User's name is Rasta".to_string(),
            category: "personal".to_string(),
            importance: 3,
            confidence: 0.55,
            source_conversation_id: None,
            created_at: "2026-12-05 00:00:00".to_string(),
            updated_at: "2026-12-05 00:00:00".to_string(),
            sources: vec![],
        };

        let formatted = format_memory_context(&[tentative]);
        assert!(formatted.contains("User's name is Rasta"));
        assert!(formatted.contains("low confidence: 55%"));
        assert!(formatted.contains("treat as tentative"));
    }

    #[test]
    fn extracts_sensitive_natural_indonesian_and_explicit_remember_phrases() {
        let extracted = extract_candidates_from_user_message(
            "Namaku Rasta. Aku lagi bikin Aera. Aku suka kopi hitam. Tolong ingat bahwa aku pakai MacBook Pro.",
        );

        assert_eq!(extracted.len(), 4);
        assert_eq!(extracted[0].content, "User's name is Rasta");
        assert_eq!(extracted[0].category, MemoryCategory::Personal);
        assert_eq!(extracted[1].content, "User is working on Aera");
        assert_eq!(extracted[1].category, MemoryCategory::Projects);
        assert_eq!(extracted[2].content, "User likes kopi hitam");
        assert_eq!(extracted[2].category, MemoryCategory::Preferences);
        assert_eq!(extracted[3].content, "Remembered: aku pakai MacBook Pro");
        assert_eq!(extracted[3].category, MemoryCategory::General);
    }

    #[test]
    fn strips_indonesian_conversational_fillers_and_extracts_tools() {
        let extracted = extract_candidates_from_user_message(
            "aku lagi bikin project nih, namanya Aera. yang dimana aku menggunakan Rust dan Tauri. Tolong bantu aku ya nantinyaa",
        );

        assert_eq!(extracted.len(), 2);
        assert_eq!(extracted[0].content, "User is working on Aera");
        assert_eq!(extracted[0].category, MemoryCategory::Projects);
        assert_eq!(extracted[1].content, "User uses Rust dan Tauri");
        assert_eq!(extracted[1].category, MemoryCategory::Projects);
    }

    #[test]
    fn extracts_remember_phrase_with_comma_or_colon() {
        let extracted =
            extract_candidates_from_user_message("ingat ini, kita mengobrol dengan pakai lu gue");

        assert_eq!(extracted.len(), 1);
        assert_eq!(
            extracted[0].content,
            "Remembered: kita mengobrol dengan pakai lu gue"
        );
        assert_eq!(extracted[0].category, MemoryCategory::General);
    }
}
