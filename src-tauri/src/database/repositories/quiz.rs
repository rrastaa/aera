use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Database;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizQuestion {
    pub id: String,
    pub question: String,
    pub question_type: String, // "mcq" | "true_false"
    pub options: Vec<String>,
    pub correct_index: usize,
    pub explanation: String,
    #[serde(default)]
    pub source_excerpt: Option<String>,
    #[serde(default)]
    pub visual_kind: Option<String>, // "matplotlib" | "svg" | "pdf_image"
    #[serde(default)]
    pub visual_data_url: Option<String>,
    #[serde(default)]
    pub visual_svg: Option<String>,
    #[serde(default)]
    pub visual_caption: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizSetRecord {
    pub id: String,
    pub title: String,
    pub source_mode: String, // "strict" | "enriched"
    pub source_summary: String,
    pub difficulty: String,
    pub question_type: String,
    pub questions: Vec<QuizQuestion>,
    pub best_score: i64,
    pub best_accuracy: f64,
    pub play_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizAttemptRecord {
    pub id: String,
    pub quiz_id: String,
    pub score: i64,
    pub correct_count: i64,
    pub total_count: i64,
    pub max_streak: i64,
    pub answers_json: String,
    pub completed_at: String,
}

fn map_quiz_set_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuizSetRecord> {
    let q_json: String = row.get(6)?;
    let questions: Vec<QuizQuestion> = serde_json::from_str(&q_json).unwrap_or_default();
    Ok(QuizSetRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        source_mode: row.get(2)?,
        source_summary: row.get(3)?,
        difficulty: row.get(4)?,
        question_type: row.get(5)?,
        questions,
        best_score: row.get(7)?,
        best_accuracy: row.get(8)?,
        play_count: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

pub fn create_quiz_set(
    db: &Database,
    title: &str,
    source_mode: &str,
    source_summary: &str,
    difficulty: &str,
    question_type: &str,
    questions: &[QuizQuestion],
) -> Result<QuizSetRecord, String> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let q_json =
        serde_json::to_string(questions).map_err(|e| format!("Failed serializing questions: {e}"))?;

    let conn = db
        .connection()
        .map_err(|e| format!("DB lock error: {e}"))?;
    conn.execute(
        "INSERT INTO quiz_sets (
            id, title, source_mode, source_summary, difficulty, question_type,
            questions_json, best_score, best_accuracy, play_count, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0.0, 0, ?8, ?9)",
        params![
            id,
            title.trim(),
            source_mode,
            source_summary.trim(),
            difficulty,
            question_type,
            q_json,
            now,
            now
        ],
    )
    .map_err(|e| format!("Failed saving quiz set: {e}"))?;

    Ok(QuizSetRecord {
        id,
        title: title.trim().to_string(),
        source_mode: source_mode.to_string(),
        source_summary: source_summary.trim().to_string(),
        difficulty: difficulty.to_string(),
        question_type: question_type.to_string(),
        questions: questions.to_vec(),
        best_score: 0,
        best_accuracy: 0.0,
        play_count: 0,
        created_at: now.clone(),
        updated_at: now,
    })
}

pub fn list_quiz_sets(db: &Database) -> Result<Vec<QuizSetRecord>, String> {
    let conn = db
        .connection()
        .map_err(|e| format!("DB lock error: {e}"))?;
    let mut stmt = conn
        .prepare(
            "SELECT id, title, source_mode, source_summary, difficulty, question_type,
                    questions_json, best_score, best_accuracy, play_count, created_at, updated_at
             FROM quiz_sets
             ORDER BY updated_at DESC
             LIMIT 100",
        )
        .map_err(|e| format!("Failed querying quiz sets: {e}"))?;
    let rows = stmt
        .query_map([], map_quiz_set_row)
        .map_err(|e| format!("Failed reading quiz sets: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("Quiz set row error: {e}"))?);
    }
    Ok(out)
}

pub fn get_quiz_set(db: &Database, quiz_id: &str) -> Result<Option<QuizSetRecord>, String> {
    let conn = db
        .connection()
        .map_err(|e| format!("DB lock error: {e}"))?;
    conn.query_row(
        "SELECT id, title, source_mode, source_summary, difficulty, question_type,
                questions_json, best_score, best_accuracy, play_count, created_at, updated_at
         FROM quiz_sets WHERE id = ?1",
        params![quiz_id],
        map_quiz_set_row,
    )
    .optional()
    .map_err(|e| format!("Failed getting quiz set: {e}"))
}

pub fn delete_quiz_set(db: &Database, quiz_id: &str) -> Result<(), String> {
    let conn = db
        .connection()
        .map_err(|e| format!("DB lock error: {e}"))?;
    conn.execute("DELETE FROM quiz_sets WHERE id = ?1", params![quiz_id])
        .map_err(|e| format!("Failed deleting quiz set: {e}"))?;
    Ok(())
}

pub fn record_quiz_attempt(
    db: &Database,
    quiz_id: &str,
    score: i64,
    correct_count: i64,
    total_count: i64,
    max_streak: i64,
    answers_json: &str,
) -> Result<QuizSetRecord, String> {
    let attempt_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let accuracy = if total_count > 0 {
        (correct_count as f64 / total_count as f64) * 100.0
    } else {
        0.0
    };

    {
        let conn = db
        .connection()
        .map_err(|e| format!("DB lock error: {e}"))?;
        conn.execute(
            "INSERT INTO quiz_attempts (id, quiz_id, score, correct_count, total_count, max_streak, answers_json, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                attempt_id,
                quiz_id,
                score,
                correct_count,
                total_count,
                max_streak,
                answers_json,
                now
            ],
        )
        .map_err(|e| format!("Failed saving quiz attempt: {e}"))?;

        conn.execute(
            "UPDATE quiz_sets
             SET play_count = play_count + 1,
                 best_score = CASE WHEN ?2 > best_score THEN ?2 ELSE best_score END,
                 best_accuracy = CASE WHEN ?3 > best_accuracy THEN ?3 ELSE best_accuracy END,
                 updated_at = ?4
             WHERE id = ?1",
            params![quiz_id, score, accuracy, now],
        )
        .map_err(|e| format!("Failed updating quiz set stats: {e}"))?;
    }

    get_quiz_set(db, quiz_id)?
        .ok_or_else(|| format!("Quiz set '{quiz_id}' not found after recording attempt."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiz_set_crud_and_attempt_stats_roundtrip() {
        let tmp_db = std::env::temp_dir().join(format!("aera-quiz-test-{}.db", Uuid::new_v4()));
        let db = Database::new(&tmp_db).expect("temp db");
        let qs = vec![QuizQuestion {
            id: "q1".to_string(),
            question: "Apa kepanjangan AI?".to_string(),
            question_type: "mcq".to_string(),
            options: vec![
                "Artificial Intelligence".to_string(),
                "Automated Input".to_string(),
                "Active Interface".to_string(),
                "Applied Index".to_string(),
            ],
            correct_index: 0,
            explanation: "AI adalah Artificial Intelligence.".to_string(),
            source_excerpt: Some("Artificial Intelligence (AI) atau kecerdasan buatan".to_string()),
            visual_kind: None,
            visual_data_url: None,
            visual_svg: None,
            visual_caption: None,
        }];

        let created = create_quiz_set(
            &db,
            "Kuis AI Dasar",
            "strict",
            "Materi teks (120 kata)",
            "medium",
            "mcq",
            &qs,
        )
        .expect("create quiz");
        assert_eq!(created.play_count, 0);

        let updated = record_quiz_attempt(&db, &created.id, 950, 1, 1, 1, "[]").expect("attempt");
        assert_eq!(updated.play_count, 1);
        assert_eq!(updated.best_score, 950);
        assert!((updated.best_accuracy - 100.0).abs() < 0.01);

        let listed = list_quiz_sets(&db).expect("list");
        assert_eq!(listed.len(), 1);

        delete_quiz_set(&db, &created.id).expect("delete");
        assert!(list_quiz_sets(&db).expect("list after delete").is_empty());
    }
}
