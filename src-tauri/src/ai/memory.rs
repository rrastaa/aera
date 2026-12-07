use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
use crate::productivity::tools::{ToolCallRequest, ToolExecutionResult, ToolRiskLevel};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryUpdateSummary {
    pub action: String, // "saved" | "updated" | "deleted"
    pub id: String,
    pub content: String,
    pub category: String,
}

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
        // Preferensi, hobi, suka/tidak suka kasual (ID & EN)
        (
            "gw suka ",
            "Suka ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "gue suka ",
            "Suka ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "aku lagi suka ",
            "Sedang suka ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "aku seneng ",
            "Suka ",
            MemoryCategory::Preferences,
            3,
            0.8,
            None,
        ),
        (
            "aku senang ",
            "Suka ",
            MemoryCategory::Preferences,
            3,
            0.8,
            None,
        ),
        (
            "aku gemar ",
            "Gemar ",
            MemoryCategory::Preferences,
            3,
            0.84,
            None,
        ),
        (
            "hobi aku ",
            "Hobi: ",
            MemoryCategory::Preferences,
            4,
            0.88,
            None,
        ),
        (
            "hobiku ",
            "Hobi: ",
            MemoryCategory::Preferences,
            4,
            0.88,
            None,
        ),
        (
            "hobi saya ",
            "Hobi: ",
            MemoryCategory::Preferences,
            4,
            0.88,
            None,
        ),
        (
            "favoritku ",
            "Favorit: ",
            MemoryCategory::Preferences,
            3,
            0.86,
            None,
        ),
        (
            "favorit saya ",
            "Favorit: ",
            MemoryCategory::Preferences,
            3,
            0.86,
            None,
        ),
        (
            "aku ga suka ",
            "Tidak suka ",
            MemoryCategory::Preferences,
            3,
            0.85,
            None,
        ),
        (
            "aku gak suka ",
            "Tidak suka ",
            MemoryCategory::Preferences,
            3,
            0.85,
            None,
        ),
        (
            "aku tidak suka ",
            "Tidak suka ",
            MemoryCategory::Preferences,
            3,
            0.85,
            None,
        ),
        (
            "saya tidak suka ",
            "Tidak suka ",
            MemoryCategory::Preferences,
            3,
            0.85,
            None,
        ),
        (
            "gw ga suka ",
            "Tidak suka ",
            MemoryCategory::Preferences,
            3,
            0.85,
            None,
        ),
        (
            "gue ga suka ",
            "Tidak suka ",
            MemoryCategory::Preferences,
            3,
            0.85,
            None,
        ),
        (
            "aku alergi ",
            "Alergi ",
            MemoryCategory::Personal,
            5,
            0.92,
            None,
        ),
        (
            "saya alergi ",
            "Alergi ",
            MemoryCategory::Personal,
            5,
            0.92,
            None,
        ),
        (
            "my hobby is ",
            "Hobby: ",
            MemoryCategory::Preferences,
            4,
            0.88,
            None,
        ),
        (
            "my favorite is ",
            "Favorite: ",
            MemoryCategory::Preferences,
            3,
            0.85,
            None,
        ),
        (
            "i love ",
            "User loves ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "i enjoy ",
            "User enjoys ",
            MemoryCategory::Preferences,
            3,
            0.82,
            None,
        ),
        (
            "i dislike ",
            "User dislikes ",
            MemoryCategory::Preferences,
            3,
            0.84,
            None,
        ),
        (
            "i'm allergic to ",
            "User is allergic to ",
            MemoryCategory::Personal,
            5,
            0.92,
            None,
        ),
        // Rencana & keinginan personal (ID & EN)
        (
            "aku mau ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "aku pengen ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "aku ingin ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "saya ingin ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "saya mau ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "gw mau ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "gue mau ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "gw pengen ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "gue pengen ",
            "Berencana / ingin ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        (
            "aku berencana ",
            "Berencana ",
            MemoryCategory::Goals,
            3,
            0.84,
            None,
        ),
        (
            "rencanaku ",
            "Rencana: ",
            MemoryCategory::Goals,
            3,
            0.84,
            None,
        ),
        (
            "i want to ",
            "User wants to ",
            MemoryCategory::Goals,
            3,
            0.8,
            None,
        ),
        // Kebiasaan / rutinitas personal
        (
            "aku rutin ",
            "Rutin ",
            MemoryCategory::Personal,
            3,
            0.84,
            None,
        ),
        (
            "aku lagi rutin ",
            "Sedang rutin ",
            MemoryCategory::Personal,
            3,
            0.84,
            None,
        ),
        (
            "saya rutin ",
            "Rutin ",
            MemoryCategory::Personal,
            3,
            0.84,
            None,
        ),
    ];

    let mut candidates = Vec::new();
    let mut seen_contents = HashSet::new();

    for raw_sentence in user_content.split(['.', '!', '\n', ';']) {
        let sentence = raw_sentence.trim();
        if contains_sensitive_info(sentence) {
            continue;
        }
        let lower = sentence.to_lowercase();

        // Deteksi rutinitas/minat implisit dari permintaan jadwal (mis. "buatkan aku jadwal gym")
        let implicit_routine_triggers: &[(&str, &str)] = &[
            ("jadwal gym", "Tertarik / rutin berolahraga gym"),
            ("workout schedule", "Follows or wants a gym/workout routine"),
            ("gym schedule", "Follows or wants a gym/workout routine"),
            ("jadwal workout", "Tertarik / rutin workout"),
            ("jadwal olahraga", "Tertarik / rutin berolahraga"),
            ("jadwal lari", "Tertarik / rutin berlari"),
        ];
        for (phrase, formatted) in implicit_routine_triggers {
            if lower.contains(phrase) {
                let key = formatted.to_lowercase();
                if seen_contents.insert(key) {
                    candidates.push(CandidateMemory {
                        content: (*formatted).to_string(),
                        category: MemoryCategory::Personal,
                        importance: 3,
                        confidence: 0.8,
                        conflict_prefix: None,
                    });
                }
            }
        }

        if is_transient_or_ambiguous(sentence) {
            continue;
        }

        for (trigger, out_prefix, category, importance, confidence, conflict_prefix) in rules {
            if let Some(after) = find_trigger_remainder(sentence, &lower, trigger) {
                let clause = clean_extracted_clause(after);
                if clause.chars().count() < 2 || clause.chars().count() > 400 {
                    continue;
                }
                // Hindari menyimpan permintaan chat meta seperti "aku mau tanya ..." atau "aku mau kamu bantu ..."
                if matches!(
                    *trigger,
                    "aku mau "
                        | "saya mau "
                        | "gw mau "
                        | "gue mau "
                        | "aku pengen "
                        | "gw pengen "
                        | "gue pengen "
                        | "aku ingin "
                        | "saya ingin "
                        | "i want to "
                ) {
                    let clause_lower = clause.to_lowercase();
                    let meta_chat_starts = [
                        "tanya ",
                        "bertanya ",
                        "minta ",
                        "kamu ",
                        "anda ",
                        "aera ",
                        "ask ",
                        "know ",
                        "check ",
                        "test ",
                        "coba ",
                    ];
                    if meta_chat_starts.iter().any(|p| clause_lower.starts_with(p)) {
                        continue;
                    }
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

fn normalize_for_dedup(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_near_duplicate_memory<'a>(
    existing: &'a [PersonalMemory],
    new_content: &str,
) -> Option<&'a PersonalMemory> {
    let norm_new = normalize_for_dedup(new_content);
    if norm_new.is_empty() {
        return None;
    }
    let new_tokens: HashSet<&str> = norm_new
        .split_whitespace()
        .filter(|t| t.len() >= 3)
        .collect();

    for mem in existing {
        let norm_old = normalize_for_dedup(&mem.content);
        if norm_old == norm_new {
            return Some(mem);
        }
        if !new_tokens.is_empty() {
            let old_tokens: HashSet<&str> = norm_old
                .split_whitespace()
                .filter(|t| t.len() >= 3)
                .collect();
            if !old_tokens.is_empty() {
                let intersection = new_tokens.intersection(&old_tokens).count();
                let union = new_tokens.union(&old_tokens).count();
                if union > 0 && (intersection as f64 / union as f64) >= 0.75 {
                    return Some(mem);
                }
            }
        }
    }
    None
}

pub fn is_memory_tool_name(name: &str) -> bool {
    matches!(name, "save_memory" | "update_memory" | "delete_memory")
}

fn parse_memory_category(raw: Option<&str>) -> MemoryCategory {
    match raw.map(|s| s.trim().to_lowercase()).as_deref() {
        Some("personal") => MemoryCategory::Personal,
        Some("preferences") | Some("preference") => MemoryCategory::Preferences,
        Some("projects") | Some("project") => MemoryCategory::Projects,
        Some("goals") | Some("goal") => MemoryCategory::Goals,
        Some("learning") => MemoryCategory::Learning,
        _ => MemoryCategory::General,
    }
}

/// Executes an AI-directed memory tool (`save_memory`, `update_memory`, `delete_memory`)
/// safely with sensitive-data filtering and smart near-duplicate prevention.
pub fn execute_memory_tool(
    database: &Database,
    conversation_id: &str,
    call: &ToolCallRequest,
) -> (ToolExecutionResult, Option<MemoryUpdateSummary>) {
    match call.tool_name.as_str() {
        "save_memory" => {
            let Some(raw_content) = call.arguments.get("content").and_then(Value::as_str) else {
                return (
                    ToolExecutionResult {
                        tool_name: "save_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "save_memory failed".into(),
                        data: Value::Null,
                        error: Some("Missing 'content' argument.".into()),
                        affected_domains: Vec::new(),
                    },
                    None,
                );
            };
            let content = raw_content.trim();
            if content.chars().count() < 3 || content.chars().count() > 400 {
                return (
                    ToolExecutionResult {
                        tool_name: "save_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "save_memory skipped (invalid length)".into(),
                        data: Value::Null,
                        error: Some("Memory content must be between 3 and 400 characters.".into()),
                        affected_domains: Vec::new(),
                    },
                    None,
                );
            }
            if contains_sensitive_info(content) {
                return (
                    ToolExecutionResult {
                        tool_name: "save_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "save_memory blocked (sensitive data)".into(),
                        data: Value::Null,
                        error: Some(
                            "Sensitive credentials or long numeric identifiers are never stored in memory."
                                .into(),
                        ),
                        affected_domains: Vec::new(),
                    },
                    None,
                );
            }

            let category =
                parse_memory_category(call.arguments.get("category").and_then(Value::as_str));
            let importance = call
                .arguments
                .get("importance")
                .and_then(Value::as_i64)
                .unwrap_or(3)
                .clamp(1, 5);

            // Prevent duplicates across all existing memories
            if let Ok(existing_all) = memory::list(database, None, Some(200)) {
                if let Some(dup) = find_near_duplicate_memory(&existing_all, content) {
                    return (
                        ToolExecutionResult {
                            tool_name: "save_memory".into(),
                            ok: true,
                            risk_level: ToolRiskLevel::LowRiskMutation,
                            summary: format!("Already remembered: '{}'", dup.content),
                            data: json!({ "id": dup.id, "deduplicated": true }),
                            error: None,
                            affected_domains: Vec::new(),
                        },
                        None,
                    );
                }
            }

            match memory::create(
                database,
                CreateMemoryInput {
                    content: content.to_string(),
                    category,
                    importance,
                    confidence: 0.9,
                    source_conversation_id: Some(conversation_id.to_string()),
                    sources: vec![NewMemorySource {
                        source_type: MemorySourceType::Conversation,
                        source_id: conversation_id.to_string(),
                    }],
                },
            ) {
                Ok(saved) => {
                    let update = MemoryUpdateSummary {
                        action: "saved".to_string(),
                        id: saved.id.clone(),
                        content: saved.content.clone(),
                        category: saved.category.clone(),
                    };
                    (
                        ToolExecutionResult {
                            tool_name: "save_memory".into(),
                            ok: true,
                            risk_level: ToolRiskLevel::LowRiskMutation,
                            summary: format!("Saved memory '{}'", saved.content),
                            data: json!({ "id": saved.id, "content": saved.content, "category": saved.category }),
                            error: None,
                            affected_domains: vec!["memory".into()],
                        },
                        Some(update),
                    )
                }
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "save_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "save_memory failed".into(),
                        data: Value::Null,
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    None,
                ),
            }
        }
        "update_memory" => {
            let Some(memory_id) = call.arguments.get("memory_id").and_then(Value::as_str) else {
                return (
                    ToolExecutionResult {
                        tool_name: "update_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "update_memory failed".into(),
                        data: Value::Null,
                        error: Some("Missing 'memory_id' argument.".into()),
                        affected_domains: Vec::new(),
                    },
                    None,
                );
            };
            let Some(raw_content) = call.arguments.get("content").and_then(Value::as_str) else {
                return (
                    ToolExecutionResult {
                        tool_name: "update_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "update_memory failed".into(),
                        data: Value::Null,
                        error: Some("Missing 'content' argument.".into()),
                        affected_domains: Vec::new(),
                    },
                    None,
                );
            };
            let content = raw_content.trim();
            if contains_sensitive_info(content) {
                return (
                    ToolExecutionResult {
                        tool_name: "update_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "update_memory blocked (sensitive data)".into(),
                        data: Value::Null,
                        error: Some("Sensitive data cannot be saved to memory.".into()),
                        affected_domains: Vec::new(),
                    },
                    None,
                );
            }

            let existing = memory::get_by_id(database, memory_id).ok().flatten();
            let category = match call.arguments.get("category").and_then(Value::as_str) {
                Some(raw_cat) => parse_memory_category(Some(raw_cat)),
                None => parse_memory_category(existing.as_ref().map(|m| m.category.as_str())),
            };
            let importance = call
                .arguments
                .get("importance")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| existing.as_ref().map(|m| m.importance).unwrap_or(3))
                .clamp(1, 5);

            match memory::update(
                database,
                memory_id,
                UpdateMemoryInput {
                    content: content.to_string(),
                    category,
                    importance,
                    confidence: 0.92,
                },
            ) {
                Ok(updated) => {
                    let update = MemoryUpdateSummary {
                        action: "updated".to_string(),
                        id: updated.id.clone(),
                        content: updated.content.clone(),
                        category: updated.category.clone(),
                    };
                    (
                        ToolExecutionResult {
                            tool_name: "update_memory".into(),
                            ok: true,
                            risk_level: ToolRiskLevel::LowRiskMutation,
                            summary: format!("Updated memory '{}'", updated.content),
                            data: json!({ "id": updated.id, "content": updated.content }),
                            error: None,
                            affected_domains: vec!["memory".into()],
                        },
                        Some(update),
                    )
                }
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "update_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "update_memory failed".into(),
                        data: Value::Null,
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    None,
                ),
            }
        }
        "delete_memory" => {
            let Some(memory_id) = call.arguments.get("memory_id").and_then(Value::as_str) else {
                return (
                    ToolExecutionResult {
                        tool_name: "delete_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "delete_memory failed".into(),
                        data: Value::Null,
                        error: Some("Missing 'memory_id' argument.".into()),
                        affected_domains: Vec::new(),
                    },
                    None,
                );
            };
            let existing = memory::get_by_id(database, memory_id).ok().flatten();
            match memory::delete(database, memory_id) {
                Ok(_) => {
                    let update = existing.map(|m| MemoryUpdateSummary {
                        action: "deleted".to_string(),
                        id: m.id,
                        content: m.content,
                        category: m.category,
                    });
                    (
                        ToolExecutionResult {
                            tool_name: "delete_memory".into(),
                            ok: true,
                            risk_level: ToolRiskLevel::LowRiskMutation,
                            summary: format!("Deleted memory '{memory_id}'"),
                            data: json!({ "id": memory_id, "deleted": true }),
                            error: None,
                            affected_domains: vec!["memory".into()],
                        },
                        update,
                    )
                }
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "delete_memory".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "delete_memory failed".into(),
                        data: Value::Null,
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    None,
                ),
            }
        }
        other => (
            ToolExecutionResult {
                tool_name: other.into(),
                ok: false,
                risk_level: ToolRiskLevel::LowRiskMutation,
                summary: format!("Unknown memory tool '{other}'"),
                data: Value::Null,
                error: Some(format!("Unknown memory tool '{other}'.")),
                affected_domains: Vec::new(),
            },
            None,
        ),
    }
}

pub fn build_memory_tools_system_prompt() -> String {
    "AERA Proactive Personal Memory Tools (ENABLED):\n\
     Whenever the user reveals or implies something personally meaningful about themselves, proactively store or update it in Memory alongside your normal helpful response using:\n\
     <aera_tool_call>{\"tool_name\": \"save_memory\", \"arguments\": {\"content\": \"...\", \"category\": \"preferences|personal|goals|projects|learning|general\", \"importance\": 3}}</aera_tool_call>\n\n\
     Available memory tools:\n\
     - save_memory: {\"content\": \"concise fact in user's language\", \"category\": \"preferences|personal|goals|projects|learning|general\", \"importance\": 1..5}\n\
     - update_memory: {\"memory_id\": \"<id from Retrieved Personal Memories>\", \"content\": \"updated concise fact\", \"category\": \"...\"}\n\
     - delete_memory: {\"memory_id\": \"<id from Retrieved Personal Memories>\"}\n\n\
     Proactive & Balanced Guidelines:\n\
     - DO save: preferences, hobbies, likes/dislikes (e.g. 'aku suka bermain rubik' -> 'Suka bermain rubik'), personal habits & routines — including implicit ones from requests (e.g. 'buatkan aku jadwal gym' -> 'Rutin / tertarik berolahraga gym'), personal plans & wishes (e.g. 'aku mau membeli bunga' -> 'Ingin membeli bunga'), active projects, learning topics, goals, and personal facts.\n\
     - DO update or delete an existing memory (using its id from Retrieved Personal Memories) if the user shares an update that supersedes it (e.g. 'aku sudah beli bunganya', 'sekarang pindah ke Bandung', 'lupakan tentang X').\n\
     - DO NOT save: throwaway general requests without personal info (e.g. 'terjemahkan ini', 'berapa 5*7'), duplicate facts already listed in Retrieved Personal Memories, or sensitive secrets (passwords, PINs, API keys, card/ID numbers).\n\
     - Write memory content concisely in the SAME language the user used (e.g. Indonesian when the user speaks Indonesian).\n\
     - Emit the raw <aera_tool_call>...</aera_tool_call> block silently together with your normal reply (never wrap it in markdown code fences and never mention the XML tag)."
        .to_string()
}

/// Extracts and stores rule-based memories, returning ONLY memories that were newly created or updated.
pub fn extract_and_store_with_updates(
    database: &Database,
    conversation_id: &str,
    message_id: &str,
    user_content: &str,
) -> Result<Vec<MemoryUpdateSummary>, String> {
    let candidates = extract_candidates_from_user_message(user_content);
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let existing_all = memory::list(database, None, Some(200))?;
    let mut updates = Vec::new();

    for candidate in candidates {
        let existing_in_cat: Vec<&PersonalMemory> = existing_all
            .iter()
            .filter(|m| m.category == candidate.category.as_str())
            .collect();

        let conflicting = candidate.conflict_prefix.and_then(|prefix| {
            let prefix_lower = prefix.to_lowercase();
            existing_in_cat.iter().copied().find(|item| {
                let item_lower = item.content.to_lowercase();
                item_lower.starts_with(&prefix_lower)
                    && item_lower != candidate.content.to_lowercase()
            })
        });

        if let Some(existing) = conflicting {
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
            updates.push(MemoryUpdateSummary {
                action: "updated".to_string(),
                id: updated.id,
                content: updated.content,
                category: updated.category,
            });
            continue;
        }

        if find_near_duplicate_memory(&existing_all, &candidate.content).is_some() {
            continue;
        }

        let created = memory::create(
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
        )?;
        updates.push(MemoryUpdateSummary {
            action: "saved".to_string(),
            id: created.id,
            content: created.content,
            category: created.category,
        });
    }

    Ok(updates)
}

// Mengekstrak, mendeteksi konflik/duplikat, dan menyimpan memori dari pesan user
#[cfg_attr(not(test), allow(dead_code))]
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
        if enforce_char_budget
            && !selected.is_empty()
            && *total_chars + cost > MAX_ALWAYS_RECALL_CHARS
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
                    "- [id:{}] [{}] {} (low confidence: {:.0}% — treat as tentative and confirm with the user if needed)",
                    mem.id,
                    mem.category,
                    mem.content,
                    mem.confidence * 100.0
                )
            } else {
                format!("- [id:{}] [{}] {}", mem.id, mem.category, mem.content)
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

    #[test]
    fn extracts_casual_indonesian_hobbies_plans_and_implicit_gym_routine() {
        let rubik = extract_candidates_from_user_message("aku suka bermain rubik");
        assert_eq!(rubik.len(), 1);
        assert_eq!(rubik[0].category, MemoryCategory::Preferences);
        assert!(rubik[0].content.contains("bermain rubik"));

        let bunga = extract_candidates_from_user_message("aku mau membeli bunga");
        assert_eq!(bunga.len(), 1);
        assert_eq!(bunga[0].category, MemoryCategory::Goals);
        assert!(bunga[0].content.contains("membeli bunga"));

        let gym = extract_candidates_from_user_message("buatkan aku jadwal gym");
        assert_eq!(gym.len(), 1);
        assert_eq!(gym[0].category, MemoryCategory::Personal);
        assert!(gym[0].content.to_lowercase().contains("gym"));

        // Meta-chat phrases like "aku mau tanya ..." should not be saved as personal plans
        let meta = extract_candidates_from_user_message("aku mau tanya soal algoritma sorting");
        assert!(meta.is_empty());
    }

    #[test]
    fn ai_memory_tools_save_deduplicate_update_delete_and_block_secrets() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Chat".to_string()).unwrap();

        // Save memory via AI tool
        let save_call = ToolCallRequest {
            tool_name: "save_memory".into(),
            arguments: json!({
                "content": "Suka bermain rubik",
                "category": "preferences",
                "importance": 3
            }),
        };
        let (res, upd) = execute_memory_tool(&db, &conv.id, &save_call);
        assert!(res.ok);
        let saved = upd.expect("should report saved memory");
        assert_eq!(saved.action, "saved");
        assert_eq!(saved.content, "Suka bermain rubik");

        // Near-duplicate save should not duplicate
        let dup_call = ToolCallRequest {
            tool_name: "save_memory".into(),
            arguments: json!({
                "content": "suka bermain rubik!",
                "category": "preferences"
            }),
        };
        let (dup_res, dup_upd) = execute_memory_tool(&db, &conv.id, &dup_call);
        assert!(dup_res.ok);
        assert!(dup_upd.is_none());

        // Sensitive secret should be blocked
        let secret_call = ToolCallRequest {
            tool_name: "save_memory".into(),
            arguments: json!({
                "content": "My API key is sk-secret1234567890",
                "category": "personal"
            }),
        };
        let (sec_res, sec_upd) = execute_memory_tool(&db, &conv.id, &secret_call);
        assert!(!sec_res.ok);
        assert!(sec_upd.is_none());

        // Update existing memory by id
        let upd_call = ToolCallRequest {
            tool_name: "update_memory".into(),
            arguments: json!({
                "memory_id": saved.id,
                "content": "Suka bermain rubik 3x3 dan speedcubing"
            }),
        };
        let (u_res, u_upd) = execute_memory_tool(&db, &conv.id, &upd_call);
        assert!(u_res.ok);
        let updated = u_upd.expect("should report updated memory");
        assert_eq!(updated.action, "updated");
        assert!(updated.content.contains("speedcubing"));

        // Delete existing memory by id
        let del_call = ToolCallRequest {
            tool_name: "delete_memory".into(),
            arguments: json!({ "memory_id": saved.id }),
        };
        let (d_res, d_upd) = execute_memory_tool(&db, &conv.id, &del_call);
        assert!(d_res.ok);
        assert_eq!(d_upd.unwrap().action, "deleted");
        assert!(memory::list(&db, None, None).unwrap().is_empty());

        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
