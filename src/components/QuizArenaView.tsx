import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  BookOpen,
  CheckCircle2,
  Clock,
  Eye,
  EyeOff,
  FileText,
  Flame,
  Gamepad2,
  Image as ImageIcon,
  Layers,
  Loader2,
  Maximize2,
  NotebookPen,
  Play,
  RotateCcw,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
  Trophy,
  Upload,
  Volume2,
  VolumeX,
  X,
  XCircle,
} from "lucide-react";

import {
  deleteQuizSet,
  generateQuizSet,
  listQuizSets,
  planQuizBlueprint,
  playQuizSound,
  recordQuizAttempt,
  shuffleAndBalanceQuizQuestions,
  type QuizBlueprint,
  type QuizBlueprintTopic,
  type QuizDifficulty,
  type QuizQuestion,
  type QuizQuestionType,
  type QuizSetRecord,
  type QuizSourceMode,
  type QuizVisualMode,
} from "../services/quiz";
import {
  QUIZ_SETTINGS_EVENT,
  QUIZ_SETTINGS_STORAGE_KEY,
  loadQuizSettings,
  type QuizArenaSettings,
  type QuizTimerOption,
} from "../services/quizSettings";
import { listFiles, uploadBrowserFile, type FileRecord } from "../services/files";
import { createNote, listNotes, type TaskNote } from "../services/productivity";
import { emitToast } from "./ToastNotice";
import MathText from "./MathText";

interface AnswerRecord {
  questionId: string;
  selectedIndex: number | null; // null = timed out
  correctIndex: number;
  isCorrect: boolean;
  pointsEarned: number;
}

const OPTION_STYLES = [
  {
    shape: "▲",
    idle: "border-rose-500/45 bg-rose-600/85 hover:bg-rose-500 text-white",
    badge: "bg-black/25 text-white",
  },
  {
    shape: "◆",
    idle: "border-blue-500/45 bg-blue-600/85 hover:bg-blue-500 text-white",
    badge: "bg-black/25 text-white",
  },
  {
    shape: "●",
    idle: "border-amber-500/45 bg-amber-500/90 hover:bg-amber-400 text-slate-950",
    badge: "bg-black/15 text-slate-950",
  },
  {
    shape: "■",
    idle: "border-emerald-500/45 bg-emerald-600/85 hover:bg-emerald-500 text-white",
    badge: "bg-black/25 text-white",
  },
] as const;

export default function QuizArenaView() {
  const [settings, setSettings] = useState<QuizArenaSettings>(() => loadQuizSettings());
  const [quizSets, setQuizSets] = useState<QuizSetRecord[]>([]);
  const [files, setFiles] = useState<FileRecord[]>([]);
  const [notes, setNotes] = useState<TaskNote[]>([]);
  const [isLoadingLibrary, setIsLoadingLibrary] = useState(true);

  // Setup form state (initialized from QuizArenaSettings)
  const [setupTab, setSetupTab] = useState<"create" | "library">("create");
  const [title, setTitle] = useState("");
  const [rawText, setRawText] = useState("");
  const [selectedFileIds, setSelectedFileIds] = useState<string[]>([]);
  const [selectedNoteIds, setSelectedNoteIds] = useState<string[]>([]);
  const [sourceMode, setSourceMode] = useState<QuizSourceMode>(settings.defaultSourceMode);
  const [questionCount, setQuestionCount] = useState<number>(settings.defaultQuestionCount);
  const [questionCountInput, setQuestionCountInput] = useState<string>(
    String(settings.defaultQuestionCount),
  );
  const [fullCoverageMode, setFullCoverageMode] = useState<boolean>(
    settings.defaultFullCoverage,
  );
  const [visualMode, setVisualMode] = useState<QuizVisualMode>(settings.defaultVisualMode);
  const [customInstructions, setCustomInstructions] = useState("");
  const [blueprint, setBlueprint] = useState<QuizBlueprint | null>(null);
  const [blueprintTopics, setBlueprintTopics] = useState<
    (QuizBlueprintTopic & { enabled: boolean })[]
  >([]);
  const [isPlanningBlueprint, setIsPlanningBlueprint] = useState(false);
  const [lightboxVisual, setLightboxVisual] = useState<{
    dataUrl?: string | null;
    svg?: string | null;
    caption?: string | null;
  } | null>(null);
  const [difficulty, setDifficulty] = useState<QuizDifficulty>(settings.defaultDifficulty);
  const [questionType, setQuestionType] = useState<QuizQuestionType>(
    settings.defaultQuestionType,
  );
  const [timerSeconds, setTimerSeconds] = useState<number>(settings.secondsPerQuestion);
  const [speedScoringEnabled, setSpeedScoringEnabled] = useState<boolean>(
    settings.enableSpeedScoring,
  );
  const [soundEnabled, setSoundEnabled] = useState<boolean>(settings.enableSoundEffects);
  const [isGenerating, setIsGenerating] = useState(false);
  const [isUploadingFile, setIsUploadingFile] = useState(false);
  const [genError, setGenError] = useState<string | null>(null);
  const fileUploadRef = useRef<HTMLInputElement | null>(null);

  // Gameplay & Inspect state
  const [screen, setScreen] = useState<"setup" | "playing" | "results" | "inspect">("setup");
  const [activeQuiz, setActiveQuiz] = useState<QuizSetRecord | null>(null);
  const [inspectSearch, setInspectSearch] = useState("");
  const [showAnswersInInspect, setShowAnswersInInspect] = useState(true);
  const [playQuestions, setPlayQuestions] = useState<QuizQuestion[]>([]);
  const [isRetryWrongRun, setIsRetryWrongRun] = useState(false);
  const [currentIndex, setCurrentIndex] = useState(0);
  const [selectedOption, setSelectedOption] = useState<number | null>(null);
  const [isAnswered, setIsAnswered] = useState(false);
  const [timeLeft, setTimeLeft] = useState<number>(settings.secondsPerQuestion);
  const [score, setScore] = useState(0);
  const [streak, setStreak] = useState(0);
  const [maxStreak, setMaxStreak] = useState(0);
  const [lastPointsEarned, setLastPointsEarned] = useState(0);
  const [answers, setAnswers] = useState<AnswerRecord[]>([]);

  // Sync settings changes live
  useEffect(() => {
    const sync = () => {
      const next = loadQuizSettings();
      setSettings(next);
      setSourceMode(next.defaultSourceMode);
      setQuestionCount(next.defaultQuestionCount);
      setQuestionCountInput(String(next.defaultQuestionCount));
      setFullCoverageMode(next.defaultFullCoverage);
      setVisualMode(next.defaultVisualMode);
      setDifficulty(next.defaultDifficulty);
      setQuestionType(next.defaultQuestionType);
      setTimerSeconds(next.secondsPerQuestion);
      setSpeedScoringEnabled(next.enableSpeedScoring);
      setSoundEnabled(next.enableSoundEffects);
    };
    const onStorage = (e: StorageEvent) => {
      if (e.key === QUIZ_SETTINGS_STORAGE_KEY) sync();
    };
    window.addEventListener(QUIZ_SETTINGS_EVENT, sync);
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener(QUIZ_SETTINGS_EVENT, sync);
      window.removeEventListener("storage", onStorage);
    };
  }, []);

  const refreshData = useCallback(async () => {
    setIsLoadingLibrary(true);
    try {
      const [sets, allFiles, allNotes] = await Promise.all([
        listQuizSets(),
        listFiles({}),
        listNotes(),
      ]);
      setQuizSets(sets);
      setFiles(
        allFiles.filter((f) =>
          ["pdf", "docx", "pptx", "txt", "md", "csv"].includes(f.extension.toLowerCase()),
        ),
      );
      setNotes(allNotes);
    } catch {
      // Ignore partial load failures
    } finally {
      setIsLoadingLibrary(false);
    }
  }, []);

  useEffect(() => {
    void refreshData();
  }, [refreshData]);

  const startQuiz = useCallback(
    (quiz: QuizSetRecord, subset?: QuizQuestion[], retryWrong = false) => {
      const baseQs = subset && subset.length > 0 ? subset : quiz.questions;
      if (baseQs.length === 0) return;
      const qs = shuffleAndBalanceQuizQuestions(baseQs);
      setActiveQuiz(quiz);
      setPlayQuestions(qs);
      setIsRetryWrongRun(retryWrong);
      setCurrentIndex(0);
      setSelectedOption(null);
      setIsAnswered(false);
      setTimeLeft(timerSeconds);
      setScore(0);
      setStreak(0);
      setMaxStreak(0);
      setLastPointsEarned(0);
      setAnswers([]);
      setScreen("playing");
    },
    [timerSeconds],
  );

  const currentQuestion = playQuestions[currentIndex] ?? null;

  const submitAnswer = useCallback(
    (optionIdx: number | null) => {
      if (!currentQuestion || isAnswered) return;
      setSelectedOption(optionIdx);
      setIsAnswered(true);

      const isCorrect = optionIdx !== null && optionIdx === currentQuestion.correct_index;
      let earned = 0;
      if (isCorrect) {
        const nextStreak = streak + 1;
        setStreak(nextStreak);
        setMaxStreak((prev) => Math.max(prev, nextStreak));

        if (speedScoringEnabled) {
          const timeFactor =
            timerSeconds > 0 ? Math.max(0.25, timeLeft / timerSeconds) : 0.85;
          const basePoints = Math.round(500 + 500 * timeFactor);
          const streakBonus = Math.min(300, (nextStreak - 1) * 100);
          earned = basePoints + streakBonus;
        } else {
          earned = 100;
        }
        setScore((prev) => prev + earned);
        if (soundEnabled) playQuizSound("correct");
      } else {
        setStreak(0);
        if (soundEnabled) playQuizSound("wrong");
      }

      setLastPointsEarned(earned);
      setAnswers((prev) => [
        ...prev,
        {
          questionId: currentQuestion.id,
          selectedIndex: optionIdx,
          correctIndex: currentQuestion.correct_index,
          isCorrect,
          pointsEarned: earned,
        },
      ]);
    },
    [
      currentQuestion,
      isAnswered,
      streak,
      speedScoringEnabled,
      timerSeconds,
      timeLeft,
      soundEnabled,
    ],
  );

  // Countdown timer effect during gameplay
  useEffect(() => {
    if (screen !== "playing" || isAnswered || timerSeconds === 0) return;
    if (timeLeft <= 0) {
      submitAnswer(null);
      return;
    }
    const id = window.setTimeout(() => {
      if (timeLeft <= 4 && timeLeft > 1 && soundEnabled) {
        playQuizSound("tick");
      }
      setTimeLeft((t) => Math.max(0, t - 1));
    }, 1000);
    return () => window.clearTimeout(id);
  }, [screen, isAnswered, timerSeconds, timeLeft, submitAnswer, soundEnabled]);

  const handleNextQuestion = useCallback(async () => {
    if (currentIndex + 1 < playQuestions.length) {
      setCurrentIndex((i) => i + 1);
      setSelectedOption(null);
      setIsAnswered(false);
      setTimeLeft(timerSeconds);
      setLastPointsEarned(0);
      return;
    }

    // Quiz finished!
    setScreen("results");
    if (soundEnabled) playQuizSound("finish");

    if (activeQuiz && !isRetryWrongRun) {
      const correctCount = answers.filter((a) => a.isCorrect).length;
      try {
        const updated = await recordQuizAttempt({
          quizId: activeQuiz.id,
          score,
          correctCount,
          totalCount: playQuestions.length,
          maxStreak,
          answersJson: JSON.stringify(answers),
        });
        setActiveQuiz(updated);
        setQuizSets((prev) => prev.map((q) => (q.id === updated.id ? updated : q)));
      } catch {
        // Non-blocking
      }
    }
  }, [
    currentIndex,
    playQuestions.length,
    timerSeconds,
    soundEnabled,
    activeQuiz,
    isRetryWrongRun,
    answers,
    score,
    maxStreak,
  ]);

  // Keyboard shortcuts during gameplay: 1-4 to answer, Enter/Space to advance
  useEffect(() => {
    if (screen !== "playing") return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement
      ) {
        return;
      }
      if (!isAnswered && currentQuestion) {
        const num = Number(e.key);
        if (num >= 1 && num <= currentQuestion.options.length) {
          e.preventDefault();
          submitAnswer(num - 1);
        }
      } else if (isAnswered && (e.key === "Enter" || e.key === " ")) {
        e.preventDefault();
        void handleNextQuestion();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [screen, isAnswered, currentQuestion, submitAnswer, handleNextQuestion]);

  const handleUploadMaterialFile = async (fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return;
    setIsUploadingFile(true);
    try {
      const uploadedIds: string[] = [];
      for (const f of Array.from(fileList)) {
        const stored = await uploadBrowserFile(f);
        uploadedIds.push(stored.file.id);
      }
      await refreshData();
      setSelectedFileIds((prev) => Array.from(new Set([...prev, ...uploadedIds])));
      emitToast("File materi ditambahkan ke Quiz Arena.", "success");
    } catch (err) {
      emitToast(`Gagal upload file: ${String(err)}`, "error");
    } finally {
      setIsUploadingFile(false);
    }
  };

  const handlePlanBlueprint = async () => {
    if (
      !rawText.trim() &&
      selectedFileIds.length === 0 &&
      selectedNoteIds.length === 0
    ) {
      setGenError("Masukkan teks materi, pilih file, atau pilih catatan Notes terlebih dahulu.");
      return;
    }
    setGenError(null);
    setIsPlanningBlueprint(true);
    try {
      const bp = await planQuizBlueprint({
        title: title.trim() || undefined,
        raw_text: rawText.trim() || undefined,
        file_ids: selectedFileIds,
        note_ids: selectedNoteIds,
        source_mode: sourceMode,
        difficulty,
        custom_instructions: customInstructions.trim() || undefined,
        provider: settings.modelOverride.provider || undefined,
        variant_id: settings.modelOverride.variantId,
        model: settings.modelOverride.model || undefined,
      });
      setBlueprint(bp);
      setBlueprintTopics(bp.topics.map((t) => ({ ...t, enabled: true })));
      if (!title.trim() && bp.suggested_title) {
        setTitle(bp.suggested_title);
      }
    } catch (err) {
      setGenError(String(err));
    } finally {
      setIsPlanningBlueprint(false);
    }
  };

  const handleGenerateAndStart = async (approvedTopics?: QuizBlueprintTopic[]) => {
    if (
      !rawText.trim() &&
      selectedFileIds.length === 0 &&
      selectedNoteIds.length === 0
    ) {
      setGenError("Masukkan teks materi, pilih file, atau pilih catatan Notes terlebih dahulu.");
      return;
    }
    const effectiveCount =
      approvedTopics && approvedTopics.length > 0
        ? approvedTopics.reduce((sum, t) => sum + t.question_count, 0)
        : Math.max(1, Math.floor(Number(questionCount) || 10));
    setGenError(null);
    setIsGenerating(true);
    try {
      const created = await generateQuizSet({
        title: title.trim() || undefined,
        raw_text: rawText.trim() || undefined,
        file_ids: selectedFileIds,
        note_ids: selectedNoteIds,
        source_mode: sourceMode,
        question_count: effectiveCount,
        difficulty,
        question_type: questionType,
        visual_mode: visualMode,
        blueprint_topics: approvedTopics,
        custom_instructions: customInstructions.trim() || undefined,
        provider: settings.modelOverride.provider || undefined,
        variant_id: settings.modelOverride.variantId,
        model: settings.modelOverride.model || undefined,
      });
      setBlueprint(null);
      setBlueprintTopics([]);
      setQuizSets((prev) => [created, ...prev]);
      startQuiz(created);
    } catch (err) {
      setGenError(String(err));
    } finally {
      setIsGenerating(false);
    }
  };

  const handleDeleteQuiz = async (quizId: string) => {
    try {
      await deleteQuizSet(quizId);
      setQuizSets((prev) => prev.filter((q) => q.id !== quizId));
      emitToast("Kuis dihapus.", "info");
    } catch (err) {
      emitToast(`Gagal menghapus kuis: ${String(err)}`, "error");
    }
  };

  const wrongQuestions = useMemo(() => {
    const wrongIds = new Set(answers.filter((a) => !a.isCorrect).map((a) => a.questionId));
    return playQuestions.filter((q) => wrongIds.has(q.id));
  }, [answers, playQuestions]);

  const handleSaveResultsToNotes = async () => {
    if (!activeQuiz) return;
    const correctCount = answers.filter((a) => a.isCorrect).length;
    const acc =
      playQuestions.length > 0 ? Math.round((correctCount / playQuestions.length) * 100) : 0;
    const lines = [
      `# Ringkasan Kuis: ${activeQuiz.title}`,
      `- Mode Sumber: ${activeQuiz.source_mode === "strict" ? "Khusus Materi (Strict)" : "Materi + Pengayaan (Enriched)"}`,
      `- Skor: ${score} · Akurasi: ${acc}% (${correctCount}/${playQuestions.length}) · Max Streak: ${maxStreak}x`,
      "",
      ...playQuestions.map((q, idx) => {
        const ans = answers[idx];
        const status = ans?.isCorrect ? "✅ Benar" : "❌ Salah";
        const correctOpt = q.options[q.correct_index] ?? "";
        return `### ${idx + 1}. ${q.question}\n- Status: ${status}\n- Kunci Jawaban: **${correctOpt}**\n- Pembahasan: ${q.explanation}${q.source_excerpt ? `\n- Kutipan Materi: _"${q.source_excerpt}"_` : ""}\n`;
      }),
    ];
    try {
      await createNote({
        title: `Quiz Review: ${activeQuiz.title}`,
        content: lines.join("\n"),
      });
      emitToast("Ringkasan & pembahasan kuis tersimpan di Notes!", "success");
    } catch (err) {
      emitToast(`Gagal menyimpan ke Notes: ${String(err)}`, "error");
    }
  };

  const openQuizInspect = (quiz: QuizSetRecord) => {
    setActiveQuiz(quiz);
    setInspectSearch("");
    setShowAnswersInInspect(true);
    setScreen("inspect");
  };

  const handleSaveStudySheetToNotes = async (quiz: QuizSetRecord) => {
    const letters = ["A", "B", "C", "D", "E", "F"];
    const lines = [
      `# Bank Soal & Pembahasan: ${quiz.title}`,
      `- Mode: ${quiz.source_mode === "strict" ? "Khusus Materi (Strict)" : "Materi + Pengayaan (Enriched)"} · ${quiz.questions.length} Soal · Kesulitan: ${quiz.difficulty}`,
      quiz.source_summary ? `- Sumber: ${quiz.source_summary}` : "",
      "",
      ...quiz.questions.map((q, idx) => {
        const opts = q.options
          .map((o, i) => `  - ${letters[i] || i + 1}. ${o}${i === q.correct_index ? " **(Benar)**" : ""}`)
          .join("\n");
        return `### ${idx + 1}. ${q.question}\n${opts}\n- **Pembahasan:** ${q.explanation}${q.source_excerpt ? `\n- **Kutipan Materi:** _"${q.source_excerpt}"_` : ""}\n`;
      }),
    ].filter(Boolean);
    try {
      await createNote({
        title: `Soal & Pembahasan: ${quiz.title}`,
        content: lines.join("\n"),
      });
      emitToast("Bank soal & pembahasan tersimpan di Notes!", "success");
    } catch (err) {
      emitToast(`Gagal menyimpan ke Notes: ${String(err)}`, "error");
    }
  };

  const renderReplaySettingsBar = () => (
    <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-border bg-elevated/60 px-3.5 py-2.5">
      <div className="flex items-center gap-1.5 text-[11.5px] font-semibold text-text-secondary">
        <Clock size={13} className="text-accent" />
        <span>Pengaturan Main Ulang:</span>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <label className="inline-flex items-center gap-1.5 text-[11.5px] text-text-muted">
          <span>Timer:</span>
          <select
            value={timerSeconds}
            onChange={(e) => setTimerSeconds(Number(e.target.value))}
            className="rounded-lg border border-border bg-surface px-2 py-1 text-[11.5px] font-medium text-text outline-none focus:border-accent"
          >
            <option value={0}>Tanpa Timer</option>
            <option value={15}>15 detik</option>
            <option value={20}>20 detik</option>
            <option value={30}>30 detik</option>
            <option value={45}>45 detik</option>
            <option value={60}>60 detik</option>
            <option value={90}>90 detik</option>
          </select>
        </label>
        <button
          type="button"
          onClick={() => setSpeedScoringEnabled((v) => !v)}
          className={`cursor-pointer rounded-lg border px-2.5 py-1 text-[11px] font-semibold transition ${
            speedScoringEnabled
              ? "border-accent/45 bg-accent/15 text-accent"
              : "border-border bg-white/[0.04] text-text-muted hover:text-text"
          }`}
        >
          Skor Kecepatan: {speedScoringEnabled ? "ON" : "OFF"}
        </button>
        <button
          type="button"
          onClick={() => setSoundEnabled((v) => !v)}
          className={`inline-flex cursor-pointer items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-semibold transition ${
            soundEnabled
              ? "border-accent/45 bg-accent/15 text-accent"
              : "border-border bg-white/[0.04] text-text-muted hover:text-text"
          }`}
        >
          {soundEnabled ? <Volume2 size={12} /> : <VolumeX size={12} />}
          <span>SFX: {soundEnabled ? "ON" : "OFF"}</span>
        </button>
      </div>
    </div>
  );

  // --- VIEW 4: QUIZ LIBRARY STUDY SHEET VIEWER (LIHAT SOAL & PEMBAHASAN) ---
  if (screen === "inspect" && activeQuiz) {
    const letters = ["A", "B", "C", "D", "E", "F"];
    const qLower = inspectSearch.trim().toLowerCase();
    const filteredQuestions = activeQuiz.questions
      .map((q, origIdx) => ({ q, origIdx }))
      .filter(({ q }) => {
        if (!qLower) return true;
        return (
          q.question.toLowerCase().includes(qLower) ||
          q.explanation.toLowerCase().includes(qLower) ||
          q.options.some((o) => o.toLowerCase().includes(qLower)) ||
          (q.source_excerpt || "").toLowerCase().includes(qLower)
        );
      });

    return (
      <div className="mx-auto flex max-w-[960px] flex-col gap-4 py-1">
        {/* Top Action Bar */}
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border bg-card/90 p-4 shadow-sm">
          <div className="flex min-w-0 items-center gap-3">
            <button
              type="button"
              onClick={() => {
                setSetupTab("library");
                setScreen("setup");
              }}
              className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-white/[0.04] px-3 py-1.5 text-[12px] font-medium text-text-secondary hover:text-text"
            >
              <ArrowLeft size={14} />
              <span>Kembali ke Library</span>
            </button>
            <div className="min-w-0">
              <h2 className="m-0 truncate text-[16px] font-bold text-text">{activeQuiz.title}</h2>
              <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px] text-text-muted">
                <span
                  className={`rounded-full px-2 py-0.5 font-semibold ${
                    activeQuiz.source_mode === "strict"
                      ? "bg-emerald-500/15 text-emerald-300"
                      : "bg-indigo-500/15 text-indigo-300"
                  }`}
                >
                  {activeQuiz.source_mode === "strict" ? "Strict Materi" : "Enriched"}
                </span>
                <span>{activeQuiz.questions.length} soal</span>
                <span className="capitalize">· {activeQuiz.difficulty}</span>
                {activeQuiz.source_summary && (
                  <span className="truncate">· {activeQuiz.source_summary}</span>
                )}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => setShowAnswersInInspect((v) => !v)}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-xl border px-3 py-1.5 text-[12px] font-semibold transition ${
                showAnswersInInspect
                  ? "border-emerald-400/50 bg-emerald-500/15 text-emerald-300"
                  : "border-border bg-white/[0.04] text-text-secondary hover:text-text"
              }`}
            >
              {showAnswersInInspect ? <EyeOff size={13} /> : <Eye size={13} />}
              <span>{showAnswersInInspect ? "Sembunyikan Kunci" : "Tampilkan Kunci & Pembahasan"}</span>
            </button>
            <button
              type="button"
              onClick={() => void handleSaveStudySheetToNotes(activeQuiz)}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-white/[0.05] px-3 py-1.5 text-[12px] font-medium text-text hover:bg-white/[0.1]"
            >
              <NotebookPen size={13} />
              <span>Simpan ke Notes</span>
            </button>
            <button
              type="button"
              onClick={() => startQuiz(activeQuiz)}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl bg-accent px-3.5 py-1.5 text-[12.5px] font-semibold text-white hover:brightness-110"
            >
              <Play size={13} />
              <span>Mainkan Kuis</span>
            </button>
          </div>
        </div>

        {/* Replay Settings Bar inside Study Sheet Viewer */}
        {renderReplaySettingsBar()}

        {/* Search Input */}
        <div className="relative">
          <Search
            size={14}
            className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-text-muted"
          />
          <input
            type="text"
            value={inspectSearch}
            onChange={(e) => setInspectSearch(e.target.value)}
            placeholder="Cari soal, opsi jawaban, atau pembahasan..."
            className="w-full rounded-xl border border-border bg-elevated py-2 pr-3 pl-9 text-[12.5px] text-text placeholder:text-text-muted outline-none focus:border-accent"
          />
        </div>

        {/* Questions List */}
        {filteredQuestions.length === 0 ? (
          <div className="rounded-xl border border-dashed border-border bg-elevated/30 py-10 text-center text-[13px] text-text-muted">
            Tidak ada soal yang cocok dengan pencarian &ldquo;{inspectSearch}&rdquo;.
          </div>
        ) : (
          <div className="space-y-3.5">
            {filteredQuestions.map(({ q, origIdx }) => (
              <div
                key={q.id}
                className="rounded-2xl border border-border bg-card/90 p-5 shadow-sm"
              >
                <div className="mb-3 flex items-start justify-between gap-2">
                  <div className="text-[14.5px] leading-relaxed font-semibold text-text">
                    <span className="mr-2 inline-flex h-6 w-6 items-center justify-center rounded-lg bg-accent/20 text-[12px] font-bold text-accent">
                      {origIdx + 1}
                    </span>
                    <MathText text={q.question} />
                  </div>
                  <span className="shrink-0 rounded-md bg-white/[0.06] px-2 py-0.5 text-[10px] font-semibold text-text-muted uppercase">
                    {q.question_type === "true_false" ? "Benar/Salah" : "Pilihan Ganda"}
                  </span>
                </div>

                {/* Visual (matplotlib / SVG / PDF image) */}
                {(q.visual_data_url || q.visual_svg) && (
                  <div className="mb-3.5 flex flex-col items-start">
                    <button
                      type="button"
                      onClick={() =>
                        setLightboxVisual({
                          dataUrl: q.visual_data_url,
                          svg: q.visual_svg,
                          caption: q.visual_caption,
                        })
                      }
                      className="group relative max-w-[460px] cursor-zoom-in overflow-hidden rounded-xl border border-white/10 bg-[#0f172a] p-2 transition hover:border-accent/60"
                      title="Klik untuk memperbesar"
                    >
                      {q.visual_data_url ? (
                        <img
                          src={q.visual_data_url}
                          alt={q.visual_caption || "Visual soal"}
                          className="max-h-[210px] w-auto rounded-lg object-contain"
                        />
                      ) : (
                        <div
                          className="max-h-[210px] overflow-hidden"
                          dangerouslySetInnerHTML={{ __html: q.visual_svg || "" }}
                        />
                      )}
                      <span className="absolute right-2 bottom-2 inline-flex items-center gap-1 rounded bg-black/65 px-2 py-0.5 text-[10px] text-white opacity-0 transition group-hover:opacity-100">
                        <Maximize2 size={10} />
                        <span>Perbesar</span>
                      </span>
                    </button>
                    {q.visual_caption && (
                      <span className="mt-1 text-[11px] text-text-muted italic">
                        {q.visual_caption}
                      </span>
                    )}
                  </div>
                )}

                {/* Answer Options */}
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  {q.options.map((opt, oIdx) => {
                    const isCorrect = oIdx === q.correct_index;
                    return (
                      <div
                        key={oIdx}
                        className={`flex items-center justify-between gap-2 rounded-xl border px-3.5 py-2 text-[13px] ${
                          showAnswersInInspect && isCorrect
                            ? "border-emerald-400/60 bg-emerald-500/15 font-semibold text-emerald-200"
                            : "border-border bg-elevated/60 text-text-secondary"
                        }`}
                      >
                        <div className="flex items-center gap-2">
                          <span className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-white/10 text-[11px] font-bold">
                            {letters[oIdx] || oIdx + 1}
                          </span>
                          <MathText text={opt} />
                        </div>
                        {showAnswersInInspect && isCorrect && (
                          <CheckCircle2 size={15} className="shrink-0 text-emerald-400" />
                        )}
                      </div>
                    );
                  })}
                </div>

                {/* Explanation & Source Excerpt */}
                {showAnswersInInspect && (
                  <div className="mt-3 rounded-xl border border-white/[0.08] bg-white/[0.03] px-3.5 py-2.5 text-[12.5px] leading-relaxed">
                    <div className="font-semibold text-emerald-300">Pembahasan:</div>
                    <p className="mt-0.5 mb-0 text-text">
                      <MathText text={q.explanation} />
                    </p>
                    {q.source_excerpt && (
                      <p className="mt-1.5 mb-0 text-[11.5px] text-text-muted italic">
                        Kutipan Materi: &ldquo;<MathText text={q.source_excerpt} />&rdquo;
                      </p>
                    )}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}

        {/* Lightbox Zoom Modal */}
        {lightboxVisual && (
          <div
            className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-6 backdrop-blur-sm"
            onClick={() => setLightboxVisual(null)}
          >
            <div
              className="relative max-h-[90vh] max-w-[90vw] overflow-auto rounded-2xl border border-white/15 bg-[#0f172a] p-4 shadow-2xl"
              onClick={(e) => e.stopPropagation()}
            >
              <button
                type="button"
                onClick={() => setLightboxVisual(null)}
                className="absolute top-3 right-3 grid h-8 w-8 cursor-pointer place-items-center rounded-full bg-white/10 text-white hover:bg-white/20"
              >
                <X size={16} />
              </button>
              {lightboxVisual.dataUrl ? (
                <img
                  src={lightboxVisual.dataUrl}
                  alt={lightboxVisual.caption || "Visual soal"}
                  className="max-h-[78vh] w-auto rounded-xl object-contain"
                />
              ) : (
                <div
                  className="min-w-[420px] p-4"
                  dangerouslySetInnerHTML={{ __html: lightboxVisual.svg || "" }}
                />
              )}
              {lightboxVisual.caption && (
                <p className="mt-2.5 mb-0 text-center text-[12.5px] text-text-secondary">
                  {lightboxVisual.caption}
                </p>
              )}
            </div>
          </div>
        )}
      </div>
    );
  }

  // --- VIEW 2: KAHOOT ARENA GAMEPLAY ---
  if (screen === "playing" && activeQuiz && currentQuestion) {
    const timerPct =
      timerSeconds > 0 ? Math.max(0, Math.min(100, (timeLeft / timerSeconds) * 100)) : 100;

    return (
      <div className="mx-auto flex max-w-[920px] flex-col gap-5 py-2">
        {/* Top Arena HUD */}
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border bg-surface/90 px-4 py-3">
          <div className="flex items-center gap-2.5">
            <button
              type="button"
              onClick={() => setScreen("setup")}
              className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-white/[0.04] px-2.5 py-1 text-[11.5px] text-text-secondary hover:text-text"
            >
              <ArrowLeft size={13} />
              <span>Keluar</span>
            </button>
            <span className="text-[12.5px] font-semibold text-text">
              Soal {currentIndex + 1} / {playQuestions.length}
            </span>
            <span
              className={`rounded-full px-2 py-0.5 text-[10.5px] font-semibold ${
                activeQuiz.source_mode === "strict"
                  ? "bg-emerald-500/15 text-emerald-300"
                  : "bg-indigo-500/15 text-indigo-300"
              }`}
            >
              {activeQuiz.source_mode === "strict" ? "Strict Materi" : "Enriched"}
            </span>
          </div>

          <div className="flex items-center gap-3">
            {streak >= 2 && (
              <div className="inline-flex items-center gap-1 rounded-full bg-amber-500/20 px-2.5 py-1 text-[11.5px] font-bold text-amber-300">
                <Flame size={13} />
                <span>{streak}x Streak!</span>
              </div>
            )}
            <div className="rounded-xl border border-accent/35 bg-accent/15 px-3 py-1 text-[13px] font-bold text-text">
              {score.toLocaleString()} pts
            </div>
            <button
              type="button"
              onClick={() => setSoundEnabled((v) => !v)}
              className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.04] text-text-secondary hover:text-text"
              title={soundEnabled ? "Matikan efek suara" : "Aktifkan efek suara"}
            >
              {soundEnabled ? <Volume2 size={14} /> : <VolumeX size={14} />}
            </button>
          </div>
        </div>

        {/* Countdown Progress Bar */}
        <div className="flex items-center gap-3">
          <div className="h-2.5 flex-1 overflow-hidden rounded-full bg-white/10">
            <div
              className={`h-full rounded-full transition-all duration-700 ${
                timerSeconds === 0
                  ? "bg-accent"
                  : timeLeft <= 5
                    ? "bg-rose-500"
                    : timeLeft <= 10
                      ? "bg-amber-400"
                      : "bg-emerald-400"
              }`}
              style={{ width: `${timerPct}%` }}
            />
          </div>
          <div className="inline-flex min-w-[74px] items-center justify-end gap-1 text-[12px] font-semibold text-text-secondary">
            <Clock size={13} />
            <span>{timerSeconds === 0 ? "Santai" : `${timeLeft}s`}</span>
          </div>
        </div>

        {/* Question Card — automatic 2-column layout (Text Left + Visual Right) when visual is present so long text never hides the image */}
        <div className="rounded-2xl border border-border-strong bg-card/95 px-6 py-5 shadow-lg">
          {currentQuestion.visual_data_url || currentQuestion.visual_svg ? (
            <div className="grid grid-cols-1 items-center gap-5 md:grid-cols-[1.15fr_0.85fr]">
              <div className="max-h-[280px] overflow-y-auto pr-1 text-left">
                <p className="m-0 text-[17.5px] leading-relaxed font-semibold text-text">
                  <MathText text={currentQuestion.question} />
                </p>
              </div>
              <div className="flex flex-col items-center justify-center">
                <button
                  type="button"
                  onClick={() =>
                    setLightboxVisual({
                      dataUrl: currentQuestion.visual_data_url,
                      svg: currentQuestion.visual_svg,
                      caption: currentQuestion.visual_caption,
                    })
                  }
                  className="group relative flex w-full cursor-zoom-in items-center justify-center rounded-xl border border-white/10 bg-[#0f172a] p-2.5 transition hover:border-accent/60"
                  title="Klik untuk memperbesar gambar/grafik"
                >
                  {currentQuestion.visual_data_url ? (
                    <img
                      src={currentQuestion.visual_data_url}
                      alt={currentQuestion.visual_caption || "Visual soal"}
                      className="max-h-[250px] w-full rounded-lg object-contain"
                    />
                  ) : (
                    <div
                      className="flex max-h-[250px] w-full items-center justify-center [&>svg]:max-h-[240px] [&>svg]:w-auto [&>svg]:max-w-full"
                      dangerouslySetInnerHTML={{ __html: currentQuestion.visual_svg || "" }}
                    />
                  )}
                  <span className="absolute right-2 bottom-2 inline-flex items-center gap-1 rounded-md bg-black/70 px-2 py-0.5 text-[10px] font-medium text-white opacity-0 transition group-hover:opacity-100">
                    <Maximize2 size={10} />
                    <span>Perbesar</span>
                  </span>
                </button>
                {currentQuestion.visual_caption && (
                  <span className="mt-1.5 text-center text-[11px] text-text-muted italic">
                    {currentQuestion.visual_caption}
                  </span>
                )}
              </div>
            </div>
          ) : (
            <p className="m-0 text-center text-[19px] leading-relaxed font-semibold text-text">
              <MathText text={currentQuestion.question} />
            </p>
          )}
        </div>

        {/* Lightbox Zoom Modal */}
        {lightboxVisual && (
          <div
            className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-6 backdrop-blur-sm"
            onClick={() => setLightboxVisual(null)}
          >
            <div
              className="relative max-h-[90vh] max-w-[90vw] overflow-auto rounded-2xl border border-white/15 bg-[#0f172a] p-4 shadow-2xl"
              onClick={(e) => e.stopPropagation()}
            >
              <button
                type="button"
                onClick={() => setLightboxVisual(null)}
                className="absolute top-3 right-3 grid h-8 w-8 cursor-pointer place-items-center rounded-full bg-white/10 text-white hover:bg-white/20"
              >
                <X size={16} />
              </button>
              {lightboxVisual.dataUrl ? (
                <img
                  src={lightboxVisual.dataUrl}
                  alt={lightboxVisual.caption || "Visual soal"}
                  className="max-h-[78vh] w-auto rounded-xl object-contain"
                />
              ) : (
                <div
                  className="min-w-[420px] p-4"
                  dangerouslySetInnerHTML={{ __html: lightboxVisual.svg || "" }}
                />
              )}
              {lightboxVisual.caption && (
                <p className="mt-2.5 mb-0 text-center text-[12.5px] text-text-secondary">
                  {lightboxVisual.caption}
                </p>
              )}
            </div>
          </div>
        )}

        {/* Kahoot-style Colored Answer Grid */}
        <div
          className={`grid gap-3 ${
            currentQuestion.options.length === 2 ? "grid-cols-1 sm:grid-cols-2" : "grid-cols-1 sm:grid-cols-2"
          }`}
        >
          {currentQuestion.options.map((opt, idx) => {
            const palette = OPTION_STYLES[idx % OPTION_STYLES.length];
            const isCorrectOpt = idx === currentQuestion.correct_index;
            const isPicked = selectedOption === idx;

            let stateClass: string = palette.idle;
            if (isAnswered) {
              if (isCorrectOpt) {
                stateClass =
                  "border-emerald-400 bg-emerald-600 text-white ring-2 ring-emerald-300/70";
              } else if (isPicked && !isCorrectOpt) {
                stateClass =
                  "border-rose-400 bg-rose-700/80 text-white opacity-95 ring-2 ring-rose-300/60";
              } else {
                stateClass = "border-white/10 bg-white/[0.04] text-text-muted opacity-45";
              }
            }

            return (
              <button
                key={idx}
                type="button"
                disabled={isAnswered}
                onClick={() => submitAnswer(idx)}
                className={`group flex min-h-[76px] cursor-pointer items-center justify-between gap-3 rounded-2xl border px-4 py-3.5 text-left transition-all duration-150 disabled:cursor-default ${stateClass}`}
              >
                <div className="flex items-center gap-3">
                  <span
                    className={`grid h-8 w-8 shrink-0 place-items-center rounded-xl text-[13px] font-bold ${palette.badge}`}
                  >
                    {palette.shape}
                  </span>
                  <MathText text={opt} className="text-[14.5px] leading-snug font-semibold" />
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {isAnswered && isCorrectOpt && <CheckCircle2 size={20} />}
                  {isAnswered && isPicked && !isCorrectOpt && <XCircle size={20} />}
                  {!isAnswered && (
                    <span className="rounded-md bg-black/20 px-1.5 py-0.5 text-[10.5px] font-bold opacity-80">
                      {idx + 1}
                    </span>
                  )}
                </div>
              </button>
            );
          })}
        </div>

        {/* Instant Explanation & Next Button */}
        {isAnswered && (
          <div
            className={`rounded-2xl border p-4 shadow-md ${
              selectedOption === currentQuestion.correct_index
                ? "border-emerald-500/40 bg-emerald-500/10"
                : "border-rose-500/40 bg-rose-500/10"
            }`}
          >
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                {selectedOption === currentQuestion.correct_index ? (
                  <>
                    <CheckCircle2 size={18} className="text-emerald-400" />
                    <span className="text-[14px] font-bold text-emerald-300">
                      Benar! +{lastPointsEarned} poin
                    </span>
                  </>
                ) : (
                  <>
                    <XCircle size={18} className="text-rose-400" />
                    <span className="text-[14px] font-bold text-rose-300">
                      {selectedOption === null ? "Waktu habis!" : "Kurang tepat"}
                    </span>
                  </>
                )}
              </div>

              <button
                type="button"
                onClick={() => void handleNextQuestion()}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-[13px] font-semibold text-white hover:brightness-110"
              >
                <span>
                  {currentIndex + 1 < playQuestions.length ? "Soal Berikutnya" : "Lihat Hasil"}
                </span>
                <ArrowRight size={14} />
              </button>
            </div>

            {settings.autoShowExplanation && (
              <div className="mt-2.5 space-y-1.5 text-[13px] leading-relaxed text-text">
                <p className="m-0">
                  <MathText text={currentQuestion.explanation} />
                </p>
                {currentQuestion.source_excerpt && (
                  <p className="m-0 rounded-lg border border-white/10 bg-black/20 px-3 py-1.5 text-[11.5px] text-text-secondary italic">
                    Rujukan materi: &ldquo;<MathText text={currentQuestion.source_excerpt} />&rdquo;
                  </p>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    );
  }

  // --- VIEW 3: RESULTS & REVIEW ---
  if (screen === "results" && activeQuiz) {
    const correctCount = answers.filter((a) => a.isCorrect).length;
    const accuracy =
      playQuestions.length > 0 ? Math.round((correctCount / playQuestions.length) * 100) : 0;

    return (
      <div className="mx-auto flex max-w-[920px] flex-col gap-5 py-2">
        <div className="rounded-2xl border border-accent/35 bg-card/95 p-6 text-center shadow-lg">
          <div className="mx-auto mb-3 grid h-14 w-14 place-items-center rounded-2xl bg-amber-500/20 text-amber-300">
            <Trophy size={28} />
          </div>
          <h2 className="m-0 text-[20px] font-bold text-text">{activeQuiz.title}</h2>
          <p className="mt-1 text-[12.5px] text-text-muted">
            {isRetryWrongRun ? "Sesi Latihan Ulang Soal yang Salah" : "Sesi Kuis Selesai!"}
          </p>

          <div className="mx-auto mt-5 grid max-w-[540px] grid-cols-3 gap-3">
            <div className="rounded-xl border border-border bg-elevated/70 p-3">
              <div className="text-[11px] text-text-muted">Total Skor</div>
              <div className="mt-0.5 text-[20px] font-bold text-accent">
                {score.toLocaleString()}
              </div>
            </div>
            <div className="rounded-xl border border-border bg-elevated/70 p-3">
              <div className="text-[11px] text-text-muted">Akurasi</div>
              <div className="mt-0.5 text-[20px] font-bold text-emerald-400">
                {accuracy}% ({correctCount}/{playQuestions.length})
              </div>
            </div>
            <div className="rounded-xl border border-border bg-elevated/70 p-3">
              <div className="text-[11px] text-text-muted">Max Streak</div>
              <div className="mt-0.5 text-[20px] font-bold text-amber-300">{maxStreak}x</div>
            </div>
          </div>

          <div className="mt-5 flex flex-wrap items-center justify-center gap-2.5">
            {wrongQuestions.length > 0 && (
              <button
                type="button"
                onClick={() => startQuiz(activeQuiz, wrongQuestions, true)}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl bg-amber-500 px-4 py-2 text-[13px] font-semibold text-slate-950 hover:bg-amber-400"
              >
                <RotateCcw size={14} />
                <span>Ulangi yang Salah Saja ({wrongQuestions.length})</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => startQuiz(activeQuiz)}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-[13px] font-semibold text-white hover:brightness-110"
            >
              <Play size={14} />
              <span>Main Ulang Semua</span>
            </button>
            <button
              type="button"
              onClick={() => void handleSaveResultsToNotes()}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-white/[0.05] px-4 py-2 text-[13px] font-medium text-text hover:bg-white/[0.1]"
            >
              <NotebookPen size={14} />
              <span>Simpan ke Notes</span>
            </button>
            <button
              type="button"
              onClick={() => setScreen("setup")}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-transparent px-4 py-2 text-[13px] text-text-secondary hover:text-text"
            >
              <ArrowLeft size={14} />
              <span>Kembali ke Library</span>
            </button>
          </div>
        </div>

        {/* Review List */}
        <div className="space-y-2.5">
          <h3 className="m-0 text-[14px] font-semibold text-text">Review & Pembahasan</h3>
          {playQuestions.map((q, idx) => {
            const ans = answers[idx];
            return (
              <div
                key={q.id}
                className={`rounded-xl border p-4 ${
                  ans?.isCorrect
                    ? "border-emerald-500/25 bg-emerald-500/[0.04]"
                    : "border-rose-500/30 bg-rose-500/[0.05]"
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="text-[13.5px] font-semibold text-text">
                    {idx + 1}. <MathText text={q.question} />
                  </div>
                  {ans?.isCorrect ? (
                    <span className="shrink-0 rounded-full bg-emerald-500/20 px-2 py-0.5 text-[10.5px] font-semibold text-emerald-300">
                      Benar
                    </span>
                  ) : (
                    <span className="shrink-0 rounded-full bg-rose-500/20 px-2 py-0.5 text-[10.5px] font-semibold text-rose-300">
                      Salah
                    </span>
                  )}
                </div>
                <div className="mt-2 text-[12px] text-text-secondary">
                  <div>
                    Jawaban Benar:{" "}
                    <strong className="text-emerald-300">
                      <MathText text={q.options[q.correct_index] ?? ""} />
                    </strong>
                  </div>
                  {ans && !ans.isCorrect && (
                    <div>
                      Jawabanmu:{" "}
                      <span className="text-rose-300">
                        {ans.selectedIndex !== null ? (
                          <MathText text={q.options[ans.selectedIndex] ?? ""} />
                        ) : (
                          "Waktu habis"
                        )}
                      </span>
                    </div>
                  )}
                  <p className="mt-1.5 mb-0 text-text">
                    <MathText text={q.explanation} />
                  </p>
                  {q.source_excerpt && (
                    <p className="mt-1 mb-0 text-[11px] text-text-muted italic">
                      Rujukan: &ldquo;<MathText text={q.source_excerpt} />&rdquo;
                    </p>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    );
  }

  // --- VIEW 1: DEDICATED TABS (BUAT KUIS BARU | QUIZ LIBRARY) ---
  return (
    <div className="space-y-4">
      {/* Quiz Arena Sub-Tabs */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="inline-flex rounded-xl border border-border bg-surface p-1">
          <button
            type="button"
            onClick={() => setSetupTab("create")}
            className={`inline-flex cursor-pointer items-center gap-2 rounded-lg px-4 py-1.5 text-[12.5px] font-semibold transition ${
              setupTab === "create"
                ? "bg-accent text-white shadow-sm"
                : "text-text-secondary hover:text-text"
            }`}
          >
            <Gamepad2 size={14} />
            <span>Buat Kuis Baru</span>
          </button>
          <button
            type="button"
            onClick={() => setSetupTab("library")}
            className={`inline-flex cursor-pointer items-center gap-2 rounded-lg px-4 py-1.5 text-[12.5px] font-semibold transition ${
              setupTab === "library"
                ? "bg-accent text-white shadow-sm"
                : "text-text-secondary hover:text-text"
            }`}
          >
            <BookOpen size={14} />
            <span>Quiz Library ({quizSets.length})</span>
          </button>
        </div>

        {settings.modelOverride.provider && (
          <span className="rounded-full border border-accent/30 bg-accent/10 px-2.5 py-1 text-[11px] font-medium text-accent">
            Model: {settings.modelOverride.model || settings.modelOverride.provider}
          </span>
        )}
      </div>

      {setupTab === "create" ? (
        <section className="rounded-2xl border border-border bg-card/90 p-6 shadow-sm">
          {/* Title */}
          <div className="mb-3.5">
            <label className="mb-1 block text-[12px] font-semibold text-text-secondary">
              Judul Kuis (opsional)
            </label>
            <input
              type="text"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder="Misal: Latihan UTS Kecerdasan Buatan Bab 1-3..."
              className="w-full rounded-xl border border-border bg-elevated px-3.5 py-2.5 text-[13px] text-text placeholder:text-text-muted outline-none focus:border-accent"
            />
          </div>

          {/* Paste Text Material */}
          <div className="mb-4">
            <label className="mb-1 block text-[12px] font-semibold text-text-secondary">
              Materi Teks (Paste langsung)
            </label>
            <textarea
              value={rawText}
              onChange={(e) => setRawText(e.target.value)}
              rows={6}
              placeholder="Tempelkan ringkasan materi, catatan kuliah, atau bab buku di sini..."
              className="w-full resize-y rounded-xl border border-border bg-elevated px-3.5 py-2.5 text-[13px] leading-relaxed text-text placeholder:text-text-muted outline-none focus:border-accent"
            />
          </div>

          {/* File Library & Notes Pickers */}
          <div className="mb-4 grid grid-cols-1 gap-3.5 md:grid-cols-2">
            <div className="rounded-xl border border-border bg-elevated/55 p-3.5">
              <div className="mb-2 flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-[12px] font-semibold text-text-secondary">
                  <FileText size={13} className="text-accent" />
                  <span>File Materi ({selectedFileIds.length})</span>
                </span>
                <button
                  type="button"
                  disabled={isUploadingFile}
                  onClick={() => fileUploadRef.current?.click()}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-md bg-accent/15 px-2.5 py-0.5 text-[11px] font-semibold text-accent hover:bg-accent/25"
                >
                  <Upload size={11} />
                  <span>{isUploadingFile ? "..." : "Upload"}</span>
                </button>
                <input
                  ref={fileUploadRef}
                  type="file"
                  accept=".pdf,.docx,.pptx,.txt,.md,.csv"
                  className="hidden"
                  onChange={(e) => {
                    void handleUploadMaterialFile(e.target.files);
                    e.target.value = "";
                  }}
                />
              </div>
              <div className="max-h-[130px] space-y-1 overflow-y-auto pr-1">
                {files.length === 0 ? (
                  <div className="text-[11.5px] text-text-muted">Belum ada file dokumen.</div>
                ) : (
                  files.slice(0, 20).map((f) => {
                    const checked = selectedFileIds.includes(f.id);
                    return (
                      <label
                        key={f.id}
                        className="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1 text-[12px] text-text-secondary hover:bg-white/[0.04]"
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() =>
                            setSelectedFileIds((prev) =>
                              checked ? prev.filter((id) => id !== f.id) : [...prev, f.id],
                            )
                          }
                          className="accent-accent"
                        />
                        <span className="truncate">{f.display_name}</span>
                      </label>
                    );
                  })
                )}
              </div>
            </div>

            <div className="rounded-xl border border-border bg-elevated/55 p-3.5">
              <div className="mb-2 flex items-center gap-1.5 text-[12px] font-semibold text-text-secondary">
                <BookOpen size={13} className="text-accent" />
                <span>Catatan Notes ({selectedNoteIds.length})</span>
              </div>
              <div className="max-h-[130px] space-y-1 overflow-y-auto pr-1">
                {notes.length === 0 ? (
                  <div className="text-[11.5px] text-text-muted">Belum ada catatan di Notes.</div>
                ) : (
                  notes.slice(0, 20).map((n) => {
                    const checked = selectedNoteIds.includes(n.id);
                    return (
                      <label
                        key={n.id}
                        className="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1 text-[12px] text-text-secondary hover:bg-white/[0.04]"
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() =>
                            setSelectedNoteIds((prev) =>
                              checked ? prev.filter((id) => id !== n.id) : [...prev, n.id],
                            )
                          }
                          className="accent-accent"
                        />
                        <span className="truncate">{n.title || "Untitled Note"}</span>
                      </label>
                    );
                  })
                )}
              </div>
            </div>
          </div>

          {/* Strict vs Enriched Selector */}
          <div className="mb-4">
            <label className="mb-1.5 block text-[12px] font-semibold text-text-secondary">
              Boleh Tambah Materi atau Hanya dari Materi Ini?
            </label>
            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <button
                type="button"
                onClick={() => setSourceMode("strict")}
                className={`flex cursor-pointer items-start gap-2.5 rounded-xl border p-3.5 text-left transition ${
                  sourceMode === "strict"
                    ? "border-emerald-400/70 bg-emerald-500/15 text-text"
                    : "border-border bg-elevated/60 text-text-secondary hover:border-border-strong"
                }`}
              >
                <ShieldCheck
                  size={17}
                  className={
                    sourceMode === "strict"
                      ? "mt-0.5 shrink-0 text-emerald-400"
                      : "mt-0.5 shrink-0"
                  }
                />
                <div>
                  <div className="text-[13px] font-semibold">Khusus Materi Ini Saja (Strict)</div>
                  <div className="mt-0.5 text-[11.5px] text-text-muted">
                    100% ketat dari materi yang kamu kasih + kutipan sumber di pembahasan.
                  </div>
                </div>
              </button>

              <button
                type="button"
                onClick={() => setSourceMode("enriched")}
                className={`flex cursor-pointer items-start gap-2.5 rounded-xl border p-3.5 text-left transition ${
                  sourceMode === "enriched"
                    ? "border-indigo-400/70 bg-indigo-500/15 text-text"
                    : "border-border bg-elevated/60 text-text-secondary hover:border-border-strong"
                }`}
              >
                <Sparkles
                  size={17}
                  className={
                    sourceMode === "enriched"
                      ? "mt-0.5 shrink-0 text-indigo-300"
                      : "mt-0.5 shrink-0"
                  }
                />
                <div>
                  <div className="text-[13px] font-semibold">Boleh Tambah Pengayaan (Enriched)</div>
                  <div className="mt-0.5 text-[11.5px] text-text-muted">
                    Utama dari materimu + boleh tambah studi kasus &amp; konsep terkait.
                  </div>
                </div>
              </button>
            </div>
          </div>

          {/* Unlimited Question Count (Presets + Manual Input + 100% Full Coverage) + Visual Mode */}
          <div className="mb-4 grid grid-cols-1 gap-3 md:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[11px] font-semibold text-text-muted">
                  Jumlah Soal (Preset, Bebas, atau 100% Materi)
                </span>
                <button
                  type="button"
                  onClick={() => {
                    setFullCoverageMode((v) => !v);
                    setBlueprint(null);
                    setBlueprintTopics([]);
                  }}
                  className={`inline-flex cursor-pointer items-center gap-1 rounded-full border px-2.5 py-0.5 text-[10.5px] font-semibold transition ${
                    fullCoverageMode
                      ? "border-emerald-400/60 bg-emerald-500/20 text-emerald-200"
                      : "border-border bg-white/[0.04] text-text-secondary hover:text-text"
                  }`}
                >
                  <Layers size={11} />
                  <span>100% Semua Materi (Auto-Plan)</span>
                </button>
              </div>
              {fullCoverageMode ? (
                <div className="rounded-xl border border-emerald-500/35 bg-emerald-500/[0.08] px-3 py-2 text-[11.5px] text-emerald-200">
                  AI akan membaca seluruh materi dulu, memecahnya ke semua sub-topik, dan menampilkan estimasi jumlah soal untuk kamu setujui sebelum generate.
                </div>
              ) : (
                <div className="flex items-center gap-1.5">
                  <div className="grid flex-1 grid-cols-4 gap-1 rounded-xl border border-border bg-elevated p-1">
                    {[5, 10, 15, 20].map((n) => (
                      <button
                        key={n}
                        type="button"
                        onClick={() => {
                          setQuestionCount(n);
                          setQuestionCountInput(String(n));
                        }}
                        className={`cursor-pointer rounded-lg py-1.5 text-[12px] font-semibold transition ${
                          questionCount === n
                            ? "bg-accent text-white"
                            : "text-text-secondary hover:text-text"
                        }`}
                      >
                        {n}
                      </button>
                    ))}
                  </div>
                  <input
                    type="number"
                    min={1}
                    value={questionCountInput}
                    onChange={(e) => {
                      setQuestionCountInput(e.target.value);
                      const parsed = parseInt(e.target.value, 10);
                      if (!Number.isNaN(parsed) && parsed >= 1) {
                        setQuestionCount(parsed);
                      }
                    }}
                    onBlur={() => {
                      const parsed = parseInt(questionCountInput, 10);
                      const safe = !Number.isNaN(parsed) && parsed >= 1 ? parsed : 10;
                      setQuestionCount(safe);
                      setQuestionCountInput(String(safe));
                    }}
                    placeholder="Bebas"
                    title="Ketik jumlah soal bebas (mis. 25, 30, 50, dst.)"
                    className="w-20 rounded-xl border border-border bg-elevated px-2.5 py-2 text-center text-[12.5px] font-semibold text-text outline-none focus:border-accent"
                  />
                </div>
              )}
            </div>

            <div className="flex flex-col gap-1.5">
              <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-text-muted">
                <ImageIcon size={12} className="text-accent" />
                <span>Visual / Grafik &amp; Foto Soal</span>
              </span>
              <select
                value={visualMode}
                onChange={(e) => setVisualMode(e.target.value as QuizVisualMode)}
                className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
              >
                <option value="auto">Otomatis (Grafik matplotlib + SVG + Foto PDF)</option>
                <option value="charts_svg">Grafik matplotlib &amp; Diagram SVG Saja</option>
                <option value="pdf_only">Foto dari PDF Materi Saja</option>
                <option value="none">Teks Saja (Tercepat)</option>
              </select>
            </div>
          </div>

          {/* Difficulty + Type + Timer */}
          <div className="mb-5 grid grid-cols-1 gap-3 sm:grid-cols-3">
            <div className="flex flex-col gap-1.5">
              <span className="text-[11px] font-semibold text-text-muted">Kesulitan</span>
              <select
                value={difficulty}
                onChange={(e) => setDifficulty(e.target.value as QuizDifficulty)}
                className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
              >
                <option value="easy">Mudah</option>
                <option value="medium">Sedang</option>
                <option value="hard">Sulit</option>
                <option value="mixed">Campuran</option>
              </select>
            </div>

            <div className="flex flex-col gap-1.5">
              <span className="text-[11px] font-semibold text-text-muted">Tipe Soal</span>
              <select
                value={questionType}
                onChange={(e) => setQuestionType(e.target.value as QuizQuestionType)}
                className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
              >
                <option value="mcq">Pilihan Ganda</option>
                <option value="true_false">Benar / Salah</option>
                <option value="mixed">Campuran</option>
              </select>
            </div>

            <div className="flex flex-col gap-1.5">
              <span className="text-[11px] font-semibold text-text-muted">Timer / Soal</span>
              <select
                value={timerSeconds}
                onChange={(e) => setTimerSeconds(Number(e.target.value) as QuizTimerOption)}
                className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
              >
                <option value={0}>Tanpa Timer</option>
                <option value={15}>15 detik</option>
                <option value={20}>20 detik</option>
                <option value={30}>30 detik</option>
                <option value={45}>45 detik</option>
              </select>
            </div>
          </div>

          {/* Optional Custom Improvisation Instructions */}
          <div className="mb-4">
            <label className="mb-1 block text-[12px] font-semibold text-text-secondary">
              Instruksi Khusus / Improvisasi (opsional)
            </label>
            <input
              type="text"
              value={customInstructions}
              onChange={(e) => setCustomInstructions(e.target.value)}
              placeholder='Misal: "soal teori saja", "semua soal pakai grafik/gambar", "fokus kebanyakan dari Bab 2"...'
              className="w-full rounded-xl border border-border bg-elevated px-3.5 py-2 text-[12.5px] text-text placeholder:text-text-muted outline-none focus:border-accent"
            />
            <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
              {[
                "Soal teori & konsep saja",
                "Semua soal pakai grafik atau diagram",
                "Fokus hitungan & studi kasus",
                "Buat pilihan pengecoh mirip & menantang",
              ].map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => {
                    setCustomInstructions((prev) =>
                      prev.trim() ? `${prev.trim()}; ${preset}` : preset,
                    );
                    if (preset.includes("grafik") && visualMode === "none") {
                      setVisualMode("auto");
                    }
                  }}
                  className="cursor-pointer rounded-full border border-border bg-white/[0.04] px-2.5 py-0.5 text-[10.5px] text-text-secondary transition hover:border-accent/50 hover:text-text"
                >
                  + {preset}
                </button>
              ))}
            </div>
          </div>

          {genError && (
            <div className="mb-3 rounded-xl border border-rose-500/40 bg-rose-500/12 px-3.5 py-2.5 text-[12px] text-rose-200">
              {genError}
            </div>
          )}

          {/* Interactive Blueprint Review Card (for 100% Full Material Coverage) */}
          {fullCoverageMode && blueprint && blueprintTopics.length > 0 && (
            <div className="mb-4 rounded-2xl border border-emerald-500/35 bg-emerald-500/[0.06] p-4">
              <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
                <div>
                  <div className="flex items-center gap-2 text-[13.5px] font-bold text-emerald-300">
                    <Layers size={15} />
                    <span>Blueprint 100% Cakupan Materi</span>
                  </div>
                  <p className="mt-0.5 mb-0 text-[11.5px] text-text-secondary">
                    {blueprint.summary}
                    {blueprint.pdf_image_count > 0
                      ? ` · ${blueprint.pdf_image_count} gambar PDF terdeteksi`
                      : ""}
                  </p>
                </div>
                <div className="rounded-full bg-emerald-500/20 px-3 py-1 text-[12px] font-bold text-emerald-200">
                  Total:{" "}
                  {blueprintTopics
                    .filter((t) => t.enabled)
                    .reduce((s, t) => s + t.question_count, 0)}{" "}
                  Soal
                </div>
              </div>

              <div className="max-h-[260px] space-y-2 overflow-y-auto pr-1">
                {blueprintTopics.map((topic) => (
                  <div
                    key={topic.id}
                    className={`flex flex-wrap items-center justify-between gap-2 rounded-xl border px-3 py-2 ${
                      topic.enabled
                        ? "border-border bg-elevated/80 text-text"
                        : "border-border/50 bg-elevated/30 text-text-muted opacity-60"
                    }`}
                  >
                    <label className="flex min-w-0 flex-1 cursor-pointer items-start gap-2.5">
                      <input
                        type="checkbox"
                        checked={topic.enabled}
                        onChange={() =>
                          setBlueprintTopics((prev) =>
                            prev.map((t) =>
                              t.id === topic.id ? { ...t, enabled: !t.enabled } : t,
                            ),
                          )
                        }
                        className="mt-1 accent-emerald-500"
                      />
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5 text-[12.5px] font-semibold">
                          <span>{topic.title}</span>
                          {topic.suggest_visual && (
                            <span className="rounded bg-accent/20 px-1.5 py-0.5 text-[10px] font-medium text-accent">
                              Grafik/Diagram
                            </span>
                          )}
                        </div>
                        {topic.key_points && (
                          <div className="text-[11px] text-text-muted">{topic.key_points}</div>
                        )}
                      </div>
                    </label>
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        disabled={!topic.enabled || topic.question_count <= 1}
                        onClick={() =>
                          setBlueprintTopics((prev) =>
                            prev.map((t) =>
                              t.id === topic.id
                                ? { ...t, question_count: Math.max(1, t.question_count - 1) }
                                : t,
                            ),
                          )
                        }
                        className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.04] text-[13px] font-bold hover:bg-white/[0.1] disabled:opacity-40"
                      >
                        -
                      </button>
                      <span className="min-w-[34px] text-center text-[12px] font-bold">
                        {topic.question_count}
                      </span>
                      <button
                        type="button"
                        disabled={!topic.enabled}
                        onClick={() =>
                          setBlueprintTopics((prev) =>
                            prev.map((t) =>
                              t.id === topic.id
                                ? { ...t, question_count: t.question_count + 1 }
                                : t,
                            ),
                          )
                        }
                        className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.04] text-[13px] font-bold hover:bg-white/[0.1] disabled:opacity-40"
                      >
                        +
                      </button>
                    </div>
                  </div>
                ))}
              </div>

              <div className="mt-3 flex flex-wrap items-center justify-end gap-2">
                <button
                  type="button"
                  disabled={isPlanningBlueprint || isGenerating}
                  onClick={() => void handlePlanBlueprint()}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-xl border border-border bg-white/[0.05] px-3 py-2 text-[12px] font-medium text-text-secondary hover:text-text"
                >
                  <RotateCcw size={13} />
                  <span>Analisis Ulang</span>
                </button>
                <button
                  type="button"
                  disabled={
                    isGenerating ||
                    blueprintTopics.filter((t) => t.enabled && t.question_count > 0).length === 0
                  }
                  onClick={() => {
                    const approved = blueprintTopics
                      .filter((t) => t.enabled && t.question_count > 0)
                      .map(({ enabled: _enabled, ...rest }) => rest);
                    void handleGenerateAndStart(approved);
                  }}
                  className="inline-flex cursor-pointer items-center gap-2 rounded-xl bg-emerald-600 px-4 py-2 text-[13px] font-semibold text-white shadow-sm hover:bg-emerald-500 disabled:opacity-50"
                >
                  {isGenerating ? (
                    <>
                      <Loader2 size={14} className="animate-spin" />
                      <span>Meng-generate seluruh topik...</span>
                    </>
                  ) : (
                    <>
                      <Play size={14} />
                      <span>
                        Lanjut Generate{" "}
                        {blueprintTopics
                          .filter((t) => t.enabled)
                          .reduce((s, t) => s + t.question_count, 0)}{" "}
                        Soal
                      </span>
                    </>
                  )}
                </button>
              </div>
            </div>
          )}

          {(!fullCoverageMode || !blueprint) && (
            <button
              type="button"
              disabled={isGenerating || isPlanningBlueprint}
              onClick={() => {
                if (fullCoverageMode) {
                  void handlePlanBlueprint();
                } else {
                  void handleGenerateAndStart();
                }
              }}
              className="inline-flex w-full cursor-pointer items-center justify-center gap-2 rounded-xl bg-accent px-4 py-3 text-[14px] font-semibold text-white shadow-sm transition hover:brightness-110 disabled:opacity-50"
            >
              {isPlanningBlueprint ? (
                <>
                  <Loader2 size={16} className="animate-spin" />
                  <span>Menganalisis seluruh materi &amp; menyusun Blueprint 100% topik...</span>
                </>
              ) : isGenerating ? (
                <>
                  <Loader2 size={16} className="animate-spin" />
                  <span>
                    Menyusun {questionCount} soal dari materimu
                    {questionCount > 20 ? " (otomatis multi-batch)..." : "..."}
                  </span>
                </>
              ) : fullCoverageMode ? (
                <>
                  <Layers size={15} />
                  <span>Analisis Materi &amp; Susun Blueprint 100% Soal</span>
                </>
              ) : (
                <>
                  <Play size={15} />
                  <span>Generate &amp; Mulai Kuis ({questionCount} Soal)</span>
                </>
              )}
            </button>
          )}
        </section>
      ) : (
        <section className="space-y-3.5 rounded-2xl border border-border bg-card/90 p-5 shadow-sm">
          {renderReplaySettingsBar()}
          {isLoadingLibrary ? (
            <div className="flex items-center gap-2 py-10 text-[12.5px] text-text-muted">
              <Loader2 size={14} className="animate-spin" />
              <span>Memuat daftar kuis...</span>
            </div>
          ) : quizSets.length === 0 ? (
            <div className="rounded-xl border border-dashed border-border bg-elevated/30 px-4 py-12 text-center text-[13px] text-text-muted">
              Belum ada kuis tersimpan. Buka tab <strong>Buat Kuis Baru</strong> untuk membuat simulasi kuis pertamamu!
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3.5 md:grid-cols-2">
              {quizSets.map((q) => (
                <div
                  key={q.id}
                  className="flex flex-col justify-between gap-3 rounded-xl border border-border bg-elevated/65 p-4 transition hover:border-border-strong"
                >
                  <div className="min-w-0">
                    <button
                      type="button"
                      onClick={() => openQuizInspect(q)}
                      className="block max-w-full cursor-pointer truncate bg-transparent p-0 text-left text-[14px] font-semibold text-text hover:text-accent"
                      title="Klik untuk melihat semua soal & pembahasan"
                    >
                      {q.title}
                    </button>
                    <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[11px]">
                      <span
                        className={`rounded-full px-2 py-0.5 font-semibold ${
                          q.source_mode === "strict"
                            ? "bg-emerald-500/15 text-emerald-300"
                            : "bg-indigo-500/15 text-indigo-300"
                        }`}
                      >
                        {q.source_mode === "strict" ? "Strict Materi" : "Enriched"}
                      </span>
                      <span className="rounded bg-white/10 px-2 py-0.5 text-text-secondary">
                        {q.questions.length} soal
                      </span>
                      <span className="rounded bg-white/10 px-2 py-0.5 text-text-secondary capitalize">
                        {q.difficulty}
                      </span>
                      {q.play_count > 0 && (
                        <span className="text-emerald-300">
                          Best: {Math.round(q.best_accuracy)}% ({q.best_score} pts)
                        </span>
                      )}
                    </div>
                    {q.source_summary && (
                      <div className="mt-1.5 truncate text-[11.5px] text-text-muted">
                        Sumber: {q.source_summary}
                      </div>
                    )}
                  </div>

                  <div className="flex items-center justify-start gap-2 border-t border-white/[0.06] pt-2.5">
                    <button
                      type="button"
                      onClick={() => startQuiz(q)}
                      className="inline-flex cursor-pointer justify-center items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 text-[12px] font-semibold text-white hover:brightness-110"
                    >
                      <Play size={12} />
                    </button>
                    
                    <button
                      type="button"
                      onClick={() => openQuizInspect(q)}
                      className="inline-flex cursor-pointer justify-center items-center gap-1.5 rounded-lg border border-border bg-white/[0.05] px-3 py-1.5 text-[12px] font-medium text-text hover:bg-white/[0.1]"
                      title="Lihat semua soal, kunci jawaban, dan pembahasan"
                    >
                      <Eye size={13} />
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleDeleteQuiz(q.id)}
                      className="inline-flex cursor-pointer justify-center items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11.5px] text-text-muted hover:bg-danger/15 hover:text-danger"
                      title="Hapus kuis"
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
