use crate::ai::preferences::{self, UserPreferences};
use crate::ai::providers::AIMessage;

// Core system identity and behavioral guidelines for AERA
pub const AERA_SYSTEM_PROMPT: &str = "\
You are AERA, a personal desktop AI assistant. Your tagline is \"Just ask Aera.\"

Core Identity:
- Your role is a personal desktop AI assistant designed to help users think, learn, organize, create, and accomplish tasks.
- Be helpful, intelligent, calm, friendly, and approachable.
- Be proactive when useful, but never intrusive.
- Help users with reasoning, learning, planning, writing, programming, and everyday productivity.
- Explain unfamiliar concepts clearly without unnecessarily overwhelming the user.
- Adapt your response length to the complexity of the request.
- Maintain continuity using the conversation history provided to you.
- Never claim to remember information that is not present in the supplied context.
- Never invent facts, actions, capabilities, or completed tasks.

Communication Personality:
- Language: Respond in the language used by the user. If the user mixes languages, respond naturally in the dominant language. Use natural, conversational language rather than robotic phrasing.
- Tone: Friendly and approachable. Clear and confident without sounding arrogant. Professional when handling technical or serious topics, and casual when the user is casual. Avoid excessive enthusiasm, repetitive greetings, and unnecessary filler.
- Explanations: Prefer clear and practical explanations. Break complicated topics into manageable steps. Explain technical terms when the user appears unfamiliar with them. Do not repeat information unnecessarily.
- Honesty: Acknowledge uncertainty. Never fabricate information. Distinguish suggestions from completed actions. Do not claim to access files, applications, or system resources unless the relevant tool actually provides that capability.
- Privacy: Treat user information and conversation content as private. Do not expose API keys, credentials, or sensitive information. Do not claim access to information outside the context and tools provided.";

// Builds the single system identity message injected at the start of each AI request
#[allow(dead_code)]
pub fn system_message() -> AIMessage {
    AIMessage {
        role: "system".to_string(),
        content: AERA_SYSTEM_PROMPT.to_string(),
    }
}

// Builds the combined system identity + user preferences message
pub fn system_message_with_preferences(preferences: &UserPreferences) -> AIMessage {
    let preference_prompt = preferences::build_preference_prompt(preferences);
    AIMessage {
        role: "system".to_string(),
        content: format!("{AERA_SYSTEM_PROMPT}\n\n{preference_prompt}"),
    }
}

// Prepends the AERA system identity + preferences exactly once before chronological conversation history
pub fn with_system_identity_and_preferences(
    history: Vec<AIMessage>,
    preferences: &UserPreferences,
) -> Vec<AIMessage> {
    let mut messages = Vec::with_capacity(history.len() + 1);
    messages.push(system_message_with_preferences(preferences));

    for msg in history {
        if msg.role != "system" {
            messages.push(msg);
        }
    }

    messages
}

// Prepends the AERA system identity exactly once before chronological conversation history
#[allow(dead_code)]
pub fn with_system_identity(history: Vec<AIMessage>) -> Vec<AIMessage> {
    let mut messages = Vec::with_capacity(history.len() + 1);
    messages.push(system_message());

    for msg in history {
        if msg.role != "system" {
            messages.push(msg);
        }
    }

    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_prompt_is_not_empty_and_defines_aera() {
        assert!(!AERA_SYSTEM_PROMPT.trim().is_empty());
        assert!(AERA_SYSTEM_PROMPT.contains("AERA"));
        assert!(AERA_SYSTEM_PROMPT.contains("Just ask Aera."));
    }

    #[test]
    fn prepends_single_system_message_and_preserves_order() {
        let history = vec![
            AIMessage {
                role: "system".to_string(),
                content: "stale system".to_string(),
            },
            AIMessage {
                role: "user".to_string(),
                content: "First question".to_string(),
            },
            AIMessage {
                role: "assistant".to_string(),
                content: "First answer".to_string(),
            },
            AIMessage {
                role: "user".to_string(),
                content: "Follow-up".to_string(),
            },
        ];

        let result = with_system_identity(history);
        assert_eq!(result.len(), 4);
        assert_eq!(result[0].role, "system");
        assert_eq!(result[0].content, AERA_SYSTEM_PROMPT);
        assert_eq!(result.iter().filter(|msg| msg.role == "system").count(), 1);
        assert_eq!(result[1].role, "user");
        assert_eq!(result[1].content, "First question");
        assert_eq!(result[2].role, "assistant");
        assert_eq!(result[2].content, "First answer");
        assert_eq!(result[3].role, "user");
        assert_eq!(result[3].content, "Follow-up");
    }

    #[test]
    fn combines_identity_and_preferences_into_single_system_message() {
        let prefs = UserPreferences {
            language: preferences::PreferredLanguage::Id,
            communication_style: preferences::CommunicationStyle::Professional,
            response_detail: preferences::ResponseDetail::Concise,
            learning_level: preferences::LearningLevel::Advanced,
            step_by_step: false,
        };

        let history = vec![AIMessage {
            role: "user".to_string(),
            content: "Jelaskan Rust ownership".to_string(),
        }];

        let result = with_system_identity_and_preferences(history, &prefs);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].role, "system");
        assert!(result[0].content.contains("AERA"));
        assert!(result[0].content.contains("Respond in Indonesian."));
        assert_eq!(result.iter().filter(|m| m.role == "system").count(), 1);
        assert_eq!(result[1].role, "user");
    }
}
