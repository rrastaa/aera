import { invoke } from "@tauri-apps/api/core";

export type QuizSourceMode = "strict" | "enriched";
export type QuizDifficulty = "easy" | "medium" | "hard" | "mixed";
export type QuizQuestionType = "mcq" | "true_false" | "mixed";
export type QuizVisualMode = "none" | "auto" | "charts_svg" | "pdf_only";

export interface QuizQuestion {
  id: string;
  question: string;
  question_type: "mcq" | "true_false";
  options: string[];
  correct_index: number;
  explanation: string;
  source_excerpt?: string | null;
  visual_kind?: "matplotlib" | "svg" | "pdf_image" | null;
  visual_data_url?: string | null;
  visual_svg?: string | null;
  visual_caption?: string | null;
}

export interface QuizBlueprintTopic {
  id: string;
  title: string;
  key_points: string;
  question_count: number;
  suggest_visual: boolean;
}

export interface QuizBlueprint {
  suggested_title: string;
  total_questions: number;
  summary: string;
  topics: QuizBlueprintTopic[];
  pdf_image_count: number;
}

export interface PlanQuizBlueprintInput {
  title?: string;
  raw_text?: string;
  file_ids: string[];
  note_ids: string[];
  source_mode: QuizSourceMode;
  difficulty: QuizDifficulty;
  custom_instructions?: string;
  provider?: string;
  variant_id?: string | null;
  model?: string;
}

export interface QuizSetRecord {
  id: string;
  title: string;
  source_mode: QuizSourceMode;
  source_summary: string;
  difficulty: QuizDifficulty;
  question_type: QuizQuestionType;
  questions: QuizQuestion[];
  best_score: number;
  best_accuracy: number;
  play_count: number;
  created_at: string;
  updated_at: string;
}

export interface GenerateQuizInput {
  title?: string;
  raw_text?: string;
  file_ids: string[];
  note_ids: string[];
  source_mode: QuizSourceMode;
  question_count: number;
  difficulty: QuizDifficulty;
  question_type: QuizQuestionType;
  visual_mode?: QuizVisualMode;
  blueprint_topics?: QuizBlueprintTopic[];
  custom_instructions?: string;
  provider?: string;
  variant_id?: string | null;
  model?: string;
}

export async function planQuizBlueprint(
  input: PlanQuizBlueprintInput,
): Promise<QuizBlueprint> {
  return invoke<QuizBlueprint>("plan_quiz_blueprint", { input });
}

export async function generateQuizSet(input: GenerateQuizInput): Promise<QuizSetRecord> {
  return invoke<QuizSetRecord>("generate_quiz_set", { input });
}

/** Balances A/B/C/D correct answer positions evenly (~25% each) across a quiz on every play/replay. */
export function shuffleAndBalanceQuizQuestions(questions: QuizQuestion[]): QuizQuestion[] {
  const mcqIndices: number[] = [];
  questions.forEach((q, idx) => {
    if (q.options.length >= 3) mcqIndices.push(idx);
  });

  const targetSlots = mcqIndices.map((_, i) => i % 4);
  for (let i = targetSlots.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [targetSlots[i], targetSlots[j]] = [targetSlots[j], targetSlots[i]];
  }

  let mcqPos = 0;
  return questions.map((q) => {
    if (q.options.length < 3) return q;
    const n = q.options.length;
    const target = targetSlots[mcqPos++] % n;
    const correctText = q.options[q.correct_index];
    const distractors = q.options.filter((_, idx) => idx !== q.correct_index);
    for (let i = distractors.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [distractors[i], distractors[j]] = [distractors[j], distractors[i]];
    }
    const rebuilt: string[] = [];
    let dIdx = 0;
    for (let slot = 0; slot < n; slot++) {
      if (slot === target) {
        rebuilt.push(correctText);
      } else {
        rebuilt.push(distractors[dIdx++]);
      }
    }
    return {
      ...q,
      options: rebuilt,
      correct_index: target,
    };
  });
}

export async function listQuizSets(): Promise<QuizSetRecord[]> {
  return invoke<QuizSetRecord[]>("list_quiz_sets");
}

export async function getQuizSet(quizId: string): Promise<QuizSetRecord | null> {
  return invoke<QuizSetRecord | null>("get_quiz_set", { quizId });
}

export async function deleteQuizSet(quizId: string): Promise<void> {
  await invoke("delete_quiz_set", { quizId });
}

export async function recordQuizAttempt(params: {
  quizId: string;
  score: number;
  correctCount: number;
  totalCount: number;
  maxStreak: number;
  answersJson: string;
}): Promise<QuizSetRecord> {
  return invoke<QuizSetRecord>("record_quiz_attempt", params);
}

// Lightweight Web Audio API sound effects (zero external audio files needed)
let sharedAudioCtx: AudioContext | null = null;

function getAudioCtx(): AudioContext | null {
  try {
    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return null;
    if (!sharedAudioCtx) sharedAudioCtx = new AudioCtx();
    if (sharedAudioCtx.state === "suspended") {
      void sharedAudioCtx.resume();
    }
    return sharedAudioCtx;
  } catch {
    return null;
  }
}

export function playQuizSound(kind: "correct" | "wrong" | "finish" | "tick"): void {
  const ctx = getAudioCtx();
  if (!ctx) return;
  const now = ctx.currentTime;

  const playTone = (
    freq: number,
    startOffset: number,
    duration: number,
    type: OscillatorType,
    gainVal: number,
  ) => {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(freq, now + startOffset);
    gain.gain.setValueAtTime(0.001, now + startOffset);
    gain.gain.exponentialRampToValueAtTime(gainVal, now + startOffset + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.001, now + startOffset + duration);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now + startOffset);
    osc.stop(now + startOffset + duration + 0.02);
  };

  if (kind === "correct") {
    playTone(587.33, 0, 0.14, "sine", 0.14); // D5
    playTone(880.0, 0.09, 0.22, "sine", 0.16); // A5
  } else if (kind === "wrong") {
    playTone(240, 0, 0.16, "triangle", 0.14);
    playTone(185, 0.12, 0.24, "triangle", 0.14);
  } else if (kind === "tick") {
    playTone(720, 0, 0.05, "sine", 0.05);
  } else if (kind === "finish") {
    playTone(523.25, 0, 0.14, "sine", 0.13); // C5
    playTone(659.25, 0.1, 0.14, "sine", 0.13); // E5
    playTone(783.99, 0.2, 0.16, "sine", 0.14); // G5
    playTone(1046.5, 0.32, 0.34, "sine", 0.16); // C6
  }
}
