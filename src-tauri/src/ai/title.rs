use crate::ai::providers::AIMessage;

const MAX_TITLE_CHARS: usize = 52;
const MAX_TITLE_WORDS: usize = 6;

/// Menyusun prompt ringkas untuk menghasilkan judul percakapan 2–5 kata yang natural.
pub fn build_title_prompt(
    first_user_message: &str,
    assistant_preview: Option<&str>,
) -> Vec<AIMessage> {
    let user_snippet: String = first_user_message.trim().chars().take(500).collect();
    let assistant_snippet = assistant_preview
        .map(|text| text.trim().chars().take(250).collect::<String>())
        .filter(|text| !text.is_empty());

    let user_prompt = match assistant_snippet {
        Some(reply) => format!(
            "User message:\n{user_snippet}\n\nAssistant reply snippet:\n{reply}\n\nGenerate a 2-5 word Title Case summary title:"
        ),
        None => format!(
            "User message:\n{user_snippet}\n\nGenerate a 2-5 word Title Case summary title:"
        ),
    };

    vec![
        AIMessage {
            role: "system".to_string(),
            content: concat!(
                "You are a concise conversation title generator. ",
                "Summarize the conversation topic into a short, natural, pleasant title of 2 to 5 words in Title Case. ",
                "Match the language of the user's message (Indonesian or English). ",
                "Output ONLY the title text: no quotes, no periods, no emojis, no markdown, no prefixes.\n",
                "Examples:\n",
                "- 'kamu bisa bikin pertanyaan dengan format bubble option gitu gasii' -> Pertanyaan Format Bubble Chat\n",
                "- 'tolong ubah styling yang sekarang menggunakan css menjadi tailwindcss' -> Migrasi Styling ke Tailwind CSS\n",
                "- 'apa project yang sedang kukerjakan?' -> Cek Project Aktif\n",
                "- 'how do I fix macOS keychain prompt on startup' -> Fix macOS Keychain Prompt"
            )
            .to_string(),
        },
        AIMessage {
            role: "user".to_string(),
            content: user_prompt,
        },
    ]
}

/// Membersihkan output judul dari AI agar bebas tanda kutip, prefix, atau tanda baca berlebih.
pub fn sanitize_generated_title(raw: &str) -> Option<String> {
    let first_line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;

    let mut cleaned = first_line
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '*' | '#' | '-' | ' '))
        .to_string();

    for prefix in ["Title:", "title:", "Judul:", "judul:"] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest.trim().to_string();
        }
    }

    cleaned = cleaned
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '.' | '!' | '?' | ':' | ','))
        .trim()
        .to_string();

    if cleaned.chars().count() < 2 {
        return None;
    }

    let words: Vec<&str> = cleaned.split_whitespace().take(MAX_TITLE_WORDS).collect();
    let joined = words.join(" ");
    let truncated = truncate_at_word_boundary(&joined, MAX_TITLE_CHARS);

    if truncated.chars().count() < 2 {
        None
    } else {
        Some(truncated)
    }
}

/// Fallback lokal instan jika AI sedang offline atau belum dikonfigurasi.
pub fn fallback_summary_title(raw_message: &str) -> String {
    let normalized = raw_message.split_whitespace().collect::<Vec<_>>().join(" ");

    let trimmed = normalized
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '?' | '!' | '.' | ',' | ' '))
        .to_string();

    if trimmed.is_empty() {
        return "New Conversation".to_string();
    }

    let filler_words = [
        "tolong", "bisa", "kamu", "aku", "saya", "gw", "gue", "coba", "dong", "ya", "nih", "sih",
        "gasii", "gasi", "ga", "gak", "gitu", "yaa", "mau", "nanya", "please", "can", "could",
        "you", "help", "me", "how", "do", "i", "to", "yang", "untuk", "dengan", "dari", "di", "ke",
    ];

    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let meaningful: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| {
            let lower = w
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            !lower.is_empty() && !filler_words.contains(&lower.as_str())
        })
        .collect();

    let chosen = if meaningful.len() >= 2 {
        &meaningful[..]
    } else {
        &words[..]
    };

    let titled = chosen
        .iter()
        .take(5)
        .map(|word| to_title_word(word))
        .collect::<Vec<_>>()
        .join(" ");

    let result = truncate_at_word_boundary(&titled, MAX_TITLE_CHARS);
    if result.is_empty() {
        "New Conversation".to_string()
    } else {
        result
    }
}

/// Menentukan apakah judul percakapan lama masih berupa kalimat mentah dan perlu diringkas.
pub fn should_summarize_existing_title(title: &str, first_user_message: &str) -> bool {
    let t = title.trim();
    let msg = first_user_message.trim();
    if msg.is_empty() {
        return false;
    }

    if t == "New Conversation" || t.ends_with("...") || t.chars().count() > 35 {
        return true;
    }

    let t_lower = t.to_lowercase();
    let msg_lower = msg.to_lowercase();
    if t_lower == msg_lower || (t.chars().count() >= 15 && msg_lower.starts_with(&t_lower)) {
        return true;
    }

    if t.contains('?') || t.split_whitespace().count() > 5 {
        return true;
    }

    let casual_markers = [
        "tolong ",
        "kamu ",
        "aku ",
        "bisa ",
        "bagaimana ",
        "kenapa ",
        "mengapa ",
        "gimana ",
        "dong",
        "gasii",
        "gasi",
        "lohh",
        "kokk",
    ];
    casual_markers.iter().any(|marker| t_lower.contains(marker))
}

fn to_title_word(word: &str) -> String {
    let clean = word.trim_matches(|c: char| matches!(c, ',' | '.' | '?' | '!' | ':' | ';'));
    if clean.is_empty() {
        return String::new();
    }

    let upper = clean.to_uppercase();
    if matches!(
        upper.as_str(),
        "AI" | "UI" | "UX" | "API" | "CSS" | "HTML" | "SQL" | "FTS5" | "DB" | "ID" | "EN" | "PDF"
    ) {
        return upper;
    }

    let mut chars = clean.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().to_string();
            out.push_str(&chars.as_str().to_lowercase());
            out
        }
        None => String::new(),
    }
}

fn truncate_at_word_boundary(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }

    let mut result = String::new();
    for word in text.split_whitespace() {
        let next_len = if result.is_empty() {
            word.chars().count()
        } else {
            result.chars().count() + 1 + word.chars().count()
        };
        if next_len > max_chars {
            break;
        }
        if !result.is_empty() {
            result.push(' ');
        }
        result.push_str(word);
    }

    if result.is_empty() {
        text.chars().take(max_chars).collect()
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_ai_title_and_strips_quotes() {
        assert_eq!(
            sanitize_generated_title("  \"Pertanyaan Format Bubble Chat.\"  "),
            Some("Pertanyaan Format Bubble Chat".to_string())
        );
        assert_eq!(
            sanitize_generated_title("Title: Migrasi Styling ke Tailwind CSS"),
            Some("Migrasi Styling ke Tailwind CSS".to_string())
        );
    }

    #[test]
    fn fallback_summarizes_casual_indonesian_prompt() {
        let out = fallback_summary_title(
            "kamu bisa bikin pertanyaan dengan format bubble option gitu gasii",
        );
        assert_eq!(out, "Bikin Pertanyaan Format Bubble Option");
    }

    #[test]
    fn detects_raw_titles_for_backfill() {
        assert!(should_summarize_existing_title(
            "kamu bisa bikin pertanyaan dengan format bubble option gitu gasii",
            "kamu bisa bikin pertanyaan dengan format bubble option gitu gasii"
        ));
        assert!(should_summarize_existing_title(
            "New Conversation",
            "Halo Aera"
        ));
        assert!(!should_summarize_existing_title(
            "Pertanyaan Format Bubble Chat",
            "kamu bisa bikin pertanyaan dengan format bubble option gitu gasii"
        ));
    }
}
