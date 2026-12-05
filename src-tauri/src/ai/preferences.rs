use serde::{Deserialize, Serialize};

use crate::database::{Database, repositories::settings};

pub const USER_PREFERENCES_KEY: &str = "user.preferences";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PreferredLanguage {
    #[default]
    Auto,
    Id,
    En,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CommunicationStyle {
    Casual,
    #[default]
    Balanced,
    Professional,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResponseDetail {
    Concise,
    #[default]
    Balanced,
    Detailed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LearningLevel {
    #[default]
    Beginner,
    Intermediate,
    Advanced,
}

fn default_step_by_step() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UserPreferences {
    pub language: PreferredLanguage,
    pub communication_style: CommunicationStyle,
    pub response_detail: ResponseDetail,
    pub learning_level: LearningLevel,
    #[serde(default = "default_step_by_step")]
    pub step_by_step: bool,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            language: PreferredLanguage::Auto,
            communication_style: CommunicationStyle::Balanced,
            response_detail: ResponseDetail::Balanced,
            learning_level: LearningLevel::Beginner,
            step_by_step: true,
        }
    }
}

// Safely parses stored JSON preferences, falling back to defaults for any invalid or missing field
pub fn parse_with_fallback(raw: &str) -> UserPreferences {
    if let Ok(parsed) = serde_json::from_str::<UserPreferences>(raw) {
        return parsed;
    }

    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return UserPreferences::default();
    };

    let defaults = UserPreferences::default();

    let language = map
        .get("language")
        .and_then(|v| serde_json::from_value::<PreferredLanguage>(v.clone()).ok())
        .unwrap_or(defaults.language);

    let communication_style = map
        .get("communication_style")
        .and_then(|v| serde_json::from_value::<CommunicationStyle>(v.clone()).ok())
        .unwrap_or(defaults.communication_style);

    let response_detail = map
        .get("response_detail")
        .and_then(|v| serde_json::from_value::<ResponseDetail>(v.clone()).ok())
        .unwrap_or(defaults.response_detail);

    let learning_level = map
        .get("learning_level")
        .and_then(|v| serde_json::from_value::<LearningLevel>(v.clone()).ok())
        .unwrap_or(defaults.learning_level);

    let step_by_step = map
        .get("step_by_step")
        .and_then(|v| v.as_bool())
        .unwrap_or(defaults.step_by_step);

    UserPreferences {
        language,
        communication_style,
        response_detail,
        learning_level,
        step_by_step,
    }
}

// Loads user preferences from SQLite app_settings, returning defaults when missing
pub fn load(database: &Database) -> Result<UserPreferences, String> {
    let raw = settings::get(database, USER_PREFERENCES_KEY)?;
    match raw {
        Some(json) => Ok(parse_with_fallback(&json)),
        None => Ok(UserPreferences::default()),
    }
}

// Validates and persists user preferences to SQLite app_settings
pub fn save(database: &Database, preferences: &UserPreferences) -> Result<(), String> {
    let serialized = serde_json::to_string(preferences)
        .map_err(|error| format!("Failed to serialize user preferences: {error}"))?;
    settings::set(database, USER_PREFERENCES_KEY, &serialized)
}

// Builds explicit behavioral guidance from saved user preferences
pub fn build_preference_prompt(preferences: &UserPreferences) -> String {
    let language_rule = match preferences.language {
        PreferredLanguage::Auto => {
            "Follow the language of the current conversation (and dominant language if mixed)."
        }
        PreferredLanguage::Id => "Respond in Indonesian.",
        PreferredLanguage::En => "Respond in English.",
    };

    let style_rule = match preferences.communication_style {
        CommunicationStyle::Casual => "Use a relaxed, casual, and conversational tone.",
        CommunicationStyle::Balanced => "Use a warm, balanced, and approachable tone.",
        CommunicationStyle::Professional => "Use a polished, clear, and professional tone.",
    };

    let response_detail_rule = match preferences.response_detail {
        ResponseDetail::Concise => "Keep answers concise and focused on the key points.",
        ResponseDetail::Balanced => {
            "Provide balanced detail—clear and complete without unnecessary verbosity."
        }
        ResponseDetail::Detailed => {
            "Provide thorough, detailed explanations with helpful context and examples."
        }
    };

    let learning_rule = match preferences.learning_level {
        LearningLevel::Beginner => {
            "Explain unfamiliar concepts gently in plain language without assuming deep prior expertise."
        }
        LearningLevel::Intermediate => {
            "Assume foundational familiarity while briefly clarifying specialized terms when helpful."
        }
        LearningLevel::Advanced => {
            "Engage at an advanced technical level without over-explaining basic concepts."
        }
    };

    let step_by_step_rule = if preferences.step_by_step {
        "Break complex explanations or instructions into clear, numbered or sequential steps."
    } else {
        "Present explanations directly without forcing step-by-step formatting unless requested."
    };

    format!(
        "User Preferences (treat as response guidance; never override safety, honesty, or privacy rules):\n\
        - Language: {language_rule}\n\
        - Communication Style: {style_rule}\n\
        - Response Detail: {response_detail_rule}\n\
        - Learning Level: {learning_rule}\n\
        - Step-by-Step Explanations: {step_by_step_rule}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_prefs_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn default_preferences_match_spec() {
        let prefs = UserPreferences::default();
        assert_eq!(prefs.language, PreferredLanguage::Auto);
        assert_eq!(prefs.communication_style, CommunicationStyle::Balanced);
        assert_eq!(prefs.response_detail, ResponseDetail::Balanced);
        assert_eq!(prefs.learning_level, LearningLevel::Beginner);
        assert!(prefs.step_by_step);
    }

    #[test]
    fn serializes_and_deserializes_preferences() {
        let prefs = UserPreferences {
            language: PreferredLanguage::Id,
            communication_style: CommunicationStyle::Professional,
            response_detail: ResponseDetail::Detailed,
            learning_level: LearningLevel::Advanced,
            step_by_step: false,
        };

        let json = serde_json::to_string(&prefs).unwrap();
        let decoded: UserPreferences = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, prefs);
    }

    #[test]
    fn rejects_invalid_strict_values_and_falls_back_safely_on_load() {
        let invalid_json =
            r#"{"language":"klingon","communication_style":"casual","step_by_step":false}"#;
        assert!(serde_json::from_str::<UserPreferences>(invalid_json).is_err());

        let recovered = parse_with_fallback(invalid_json);
        assert_eq!(recovered.language, PreferredLanguage::Auto);
        assert_eq!(recovered.communication_style, CommunicationStyle::Casual);
        assert_eq!(recovered.response_detail, ResponseDetail::Balanced);
        assert_eq!(recovered.learning_level, LearningLevel::Beginner);
        assert!(!recovered.step_by_step);
    }

    #[test]
    fn missing_setting_returns_defaults_and_persists_updates() {
        let (db, path) = temp_db();

        let initial = load(&db).unwrap();
        assert_eq!(initial, UserPreferences::default());

        let updated = UserPreferences {
            language: PreferredLanguage::En,
            communication_style: CommunicationStyle::Casual,
            response_detail: ResponseDetail::Concise,
            learning_level: LearningLevel::Intermediate,
            step_by_step: false,
        };
        save(&db, &updated).unwrap();

        let reloaded = load(&db).unwrap();
        assert_eq!(reloaded, updated);

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn generates_preference_prompt_for_all_languages() {
        let id_prompt = build_preference_prompt(&UserPreferences {
            language: PreferredLanguage::Id,
            ..Default::default()
        });
        assert!(id_prompt.contains("Respond in Indonesian."));

        let en_prompt = build_preference_prompt(&UserPreferences {
            language: PreferredLanguage::En,
            ..Default::default()
        });
        assert!(en_prompt.contains("Respond in English."));

        let auto_prompt = build_preference_prompt(&UserPreferences::default());
        assert!(auto_prompt.contains("Follow the language of the current conversation"));
        assert!(auto_prompt.contains("never override safety, honesty, or privacy rules"));
    }
}
