import type {
  QuizDifficulty,
  QuizQuestionType,
  QuizSourceMode,
  QuizVisualMode,
} from "./quiz";
import {
  DEFAULT_MODEL_OVERRIDE,
  type ModelOverrideSelection,
} from "../components/ModelVariantPicker";

export type QuizTimerOption = 0 | 15 | 20 | 30 | 45;

export interface QuizArenaSettings {
  defaultSourceMode: QuizSourceMode;
  defaultQuestionCount: number; // Unlimited positive integer (presets + manual input)
  defaultFullCoverage: boolean; // Default to "100% Semua Materi (Auto-Plan)"
  defaultVisualMode: QuizVisualMode;
  defaultDifficulty: QuizDifficulty;
  defaultQuestionType: QuizQuestionType;
  secondsPerQuestion: QuizTimerOption; // 0 = No Timer (Santai)
  enableSpeedScoring: boolean;
  enableSoundEffects: boolean;
  autoShowExplanation: boolean;
  modelOverride: ModelOverrideSelection;
}

export const QUIZ_SETTINGS_STORAGE_KEY = "aera:quiz-arena-settings";
export const QUIZ_SETTINGS_EVENT = "aera:quiz-arena-settings-changed";

export const DEFAULT_QUIZ_SETTINGS: QuizArenaSettings = {
  defaultSourceMode: "strict",
  defaultQuestionCount: 10,
  defaultFullCoverage: false,
  defaultVisualMode: "auto",
  defaultDifficulty: "medium",
  defaultQuestionType: "mcq",
  secondsPerQuestion: 20,
  enableSpeedScoring: true,
  enableSoundEffects: true,
  autoShowExplanation: true,
  modelOverride: DEFAULT_MODEL_OVERRIDE,
};

export function loadQuizSettings(): QuizArenaSettings {
  try {
    const raw = window.localStorage.getItem(QUIZ_SETTINGS_STORAGE_KEY);
    if (!raw) return DEFAULT_QUIZ_SETTINGS;
    const p = JSON.parse(raw) as Partial<QuizArenaSettings>;
    const count =
      typeof p.defaultQuestionCount === "number" &&
      Number.isFinite(p.defaultQuestionCount) &&
      p.defaultQuestionCount >= 1
        ? Math.floor(p.defaultQuestionCount)
        : 10;
    const secs: QuizTimerOption =
      p.secondsPerQuestion === 0 ||
      p.secondsPerQuestion === 15 ||
      p.secondsPerQuestion === 30 ||
      p.secondsPerQuestion === 45
        ? p.secondsPerQuestion
        : 20;
    const diff: QuizDifficulty =
      p.defaultDifficulty === "easy" ||
      p.defaultDifficulty === "hard" ||
      p.defaultDifficulty === "mixed"
        ? p.defaultDifficulty
        : "medium";
    const qType: QuizQuestionType =
      p.defaultQuestionType === "true_false" || p.defaultQuestionType === "mixed"
        ? p.defaultQuestionType
        : "mcq";
    const modelOverride: ModelOverrideSelection = {
      provider: typeof p.modelOverride?.provider === "string" ? p.modelOverride.provider : "",
      variantId:
        typeof p.modelOverride?.variantId === "string" ? p.modelOverride.variantId : null,
      model: typeof p.modelOverride?.model === "string" ? p.modelOverride.model : "",
    };

    const visualMode: QuizVisualMode =
      p.defaultVisualMode === "none" ||
      p.defaultVisualMode === "charts_svg" ||
      p.defaultVisualMode === "pdf_only"
        ? p.defaultVisualMode
        : "auto";

    return {
      defaultSourceMode: p.defaultSourceMode === "enriched" ? "enriched" : "strict",
      defaultQuestionCount: count,
      defaultFullCoverage: Boolean(p.defaultFullCoverage),
      defaultVisualMode: visualMode,
      defaultDifficulty: diff,
      defaultQuestionType: qType,
      secondsPerQuestion: secs,
      enableSpeedScoring: p.enableSpeedScoring !== false,
      enableSoundEffects: p.enableSoundEffects !== false,
      autoShowExplanation: p.autoShowExplanation !== false,
      modelOverride,
    };
  } catch {
    return DEFAULT_QUIZ_SETTINGS;
  }
}

export function saveQuizSettings(next: QuizArenaSettings): void {
  try {
    window.localStorage.setItem(QUIZ_SETTINGS_STORAGE_KEY, JSON.stringify(next));
    window.dispatchEvent(new CustomEvent(QUIZ_SETTINGS_EVENT, { detail: next }));
  } catch {
    // Ignore storage errors
  }
}
