import { invoke } from "@tauri-apps/api/core";

export type PreferredLanguage = "auto" | "id" | "en";
export type CommunicationStyle = "casual" | "balanced" | "professional";
export type ResponseDetail = "concise" | "balanced" | "detailed";
export type LearningLevel = "beginner" | "intermediate" | "advanced";

export interface UserPreferences {
  language: PreferredLanguage;
  communication_style: CommunicationStyle;
  response_detail: ResponseDetail;
  learning_level: LearningLevel;
  step_by_step: boolean;
}

export const defaultUserPreferences: UserPreferences = {
  language: "auto",
  communication_style: "balanced",
  response_detail: "balanced",
  learning_level: "beginner",
  step_by_step: true,
};

export function getUserPreferences(): Promise<UserPreferences> {
  return invoke<UserPreferences>("get_user_preferences");
}

export function updateUserPreferences(
  preferences: UserPreferences,
): Promise<UserPreferences> {
  return invoke<UserPreferences>("update_user_preferences", {
    preferences,
  });
}
