import { useState } from "react";
import { CheckCircle2, MessageSquareText, Send, Sparkles } from "lucide-react";

export interface GrillQuestionOption {
  label: string;
  recommended?: boolean;
}

export interface GrillQuestionPayload {
  step?: number;
  total_estimate?: number;
  question: string;
  options: GrillQuestionOption[];
  allow_custom?: boolean;
  custom_placeholder?: string;
}

export interface GrillReadyPayload {
  title?: string;
  summary_points: string[];
  cta_label?: string;
}

export interface ParsedGrillMeContent {
  visibleText: string;
  questionCard: GrillQuestionPayload | null;
  readyCard: GrillReadyPayload | null;
  hasStreamingPartialTag: boolean;
}

const QUESTION_REGEX = /<aera_grill_question>([\s\S]*?)<\/aera_grill_question>/;
const READY_REGEX = /<aera_grill_ready>([\s\S]*?)<\/aera_grill_ready>/;
const PARTIAL_TAG_REGEX = /<aera_grill_(?:question|ready)[\s\S]*$/;

export function parseGrillMeBlocks(rawContent: string): ParsedGrillMeContent {
  let visibleText = rawContent;
  let questionCard: GrillQuestionPayload | null = null;
  let readyCard: GrillReadyPayload | null = null;
  let hasStreamingPartialTag = false;

  const qMatch = visibleText.match(QUESTION_REGEX);
  if (qMatch) {
    try {
      const parsed = JSON.parse(qMatch[1].trim()) as Partial<GrillQuestionPayload>;
      if (parsed && typeof parsed.question === "string" && parsed.question.trim()) {
        questionCard = {
          step: typeof parsed.step === "number" ? parsed.step : undefined,
          total_estimate:
            typeof parsed.total_estimate === "number" ? parsed.total_estimate : undefined,
          question: parsed.question.trim(),
          options: Array.isArray(parsed.options)
            ? parsed.options
                .filter((opt) => opt && typeof opt.label === "string" && opt.label.trim())
                .map((opt) => ({
                  label: opt.label.trim(),
                  recommended: Boolean(opt.recommended),
                }))
            : [],
          allow_custom: parsed.allow_custom !== false,
          custom_placeholder:
            typeof parsed.custom_placeholder === "string"
              ? parsed.custom_placeholder
              : undefined,
        };
      }
    } catch {
      // Ignore malformed JSON from partial/corrupted model output
    }
    visibleText = visibleText.replace(QUESTION_REGEX, "");
  }

  const rMatch = visibleText.match(READY_REGEX);
  if (rMatch) {
    try {
      const parsed = JSON.parse(rMatch[1].trim()) as Partial<GrillReadyPayload>;
      if (parsed && Array.isArray(parsed.summary_points) && parsed.summary_points.length > 0) {
        readyCard = {
          title:
            typeof parsed.title === "string" && parsed.title.trim()
              ? parsed.title.trim()
              : "Ringkasan Brief Siap Dieksekusi",
          summary_points: parsed.summary_points
            .map((p) => String(p ?? "").trim())
            .filter(Boolean),
          cta_label:
            typeof parsed.cta_label === "string" && parsed.cta_label.trim()
              ? parsed.cta_label.trim()
              : "Lanjut Buat Sekarang",
        };
      }
    } catch {
      // Ignore malformed JSON
    }
    visibleText = visibleText.replace(READY_REGEX, "");
  }

  if (PARTIAL_TAG_REGEX.test(visibleText)) {
    hasStreamingPartialTag = true;
    visibleText = visibleText.replace(PARTIAL_TAG_REGEX, "");
  }

  // Also strip dangling empty code fences left if model wrapped the XML tag in ```
  visibleText = visibleText.replace(/```(?:xml|json)?\s*```/g, "").trim();

  return {
    visibleText,
    questionCard,
    readyCard,
    hasStreamingPartialTag,
  };
}

export function stripGrillMeDirective(content: string): {
  isGrillMe: boolean;
  displayContent: string;
} {
  const trimmed = content.trim();
  if (trimmed.startsWith("[GRILL_ME_MODE]")) {
    return {
      isGrillMe: true,
      displayContent: trimmed.replace(/^\[GRILL_ME_MODE\]\s*/i, ""),
    };
  }
  if (/^\/grill-me(?:\s|$)/i.test(trimmed)) {
    return {
      isGrillMe: true,
      displayContent: trimmed.replace(/^\/grill-me\s*/i, "") || "Mulai mode wawancara /grill-me",
    };
  }
  return { isGrillMe: false, displayContent: content };
}

interface GrillMeCardProps {
  questionCard?: GrillQuestionPayload | null;
  readyCard?: GrillReadyPayload | null;
  isInteractive: boolean;
  isBusy: boolean;
  onSelectAnswer: (answer: string) => void;
}

export default function GrillMeCard({
  questionCard,
  readyCard,
  isInteractive,
  isBusy,
  onSelectAnswer,
}: GrillMeCardProps) {
  const [customInput, setCustomInput] = useState("");
  const [submittedChoice, setSubmittedChoice] = useState<string | null>(null);

  const disabled = !isInteractive || isBusy || submittedChoice !== null;

  const handlePick = (answer: string) => {
    const clean = answer.trim();
    if (!clean || disabled) return;
    setSubmittedChoice(clean);
    onSelectAnswer(clean);
  };

  if (questionCard) {
    const stepText =
      questionCard.step && questionCard.total_estimate
        ? `Pertanyaan ${questionCard.step} / ~${questionCard.total_estimate}`
        : questionCard.step
          ? `Pertanyaan ${questionCard.step}`
          : "Klarifikasi Brief";

    return (
      <div className="mt-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)]/90 p-4 shadow-sm">
        <div className="mb-2.5 flex items-center justify-between gap-2">
          <div className="inline-flex items-center gap-1.5 rounded-full bg-indigo-500/12 px-2.5 py-0.5 text-[11px] font-semibold text-indigo-500 dark:text-indigo-300">
            <MessageSquareText className="h-3.5 w-3.5" />
            <span>Grill Me · {stepText}</span>
          </div>
          {!isInteractive && (
            <span className="text-[11px] text-[var(--text-muted)]">Terjawab</span>
          )}
        </div>

        <p className="mb-3 text-[13.5px] font-medium leading-relaxed text-[var(--text-primary)]">
          {questionCard.question}
        </p>

        {questionCard.options.length > 0 && (
          <div className="space-y-2">
            {questionCard.options.map((opt, idx) => {
              const isSelected = submittedChoice === opt.label;
              return (
                <button
                  key={`${opt.label}-${idx}`}
                  type="button"
                  disabled={disabled}
                  onClick={() => handlePick(opt.label)}
                  className={`flex w-full items-center justify-between gap-2 rounded-xl border px-3.5 py-2.5 text-left text-[13px] transition-all ${
                    isSelected
                      ? "border-indigo-500 bg-indigo-500/15 font-medium text-[var(--text-primary)]"
                      : disabled
                        ? "cursor-default border-[var(--border-subtle)] bg-[var(--bg-elevated)]/40 text-[var(--text-muted)] opacity-75"
                        : "cursor-pointer border-[var(--border-subtle)] bg-[var(--bg-elevated)]/60 text-[var(--text-primary)] hover:border-indigo-400/70 hover:bg-indigo-500/10"
                  }`}
                >
                  <span className="flex items-center gap-2">
                    <span className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-[var(--bg-surface)] text-[11px] font-semibold text-[var(--text-secondary)]">
                      {idx + 1}
                    </span>
                    <span>{opt.label}</span>
                  </span>
                  {opt.recommended && (
                    <span className="shrink-0 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10.5px] font-semibold text-emerald-600 dark:text-emerald-300">
                      Rekomendasi
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        )}

        {questionCard.allow_custom !== false && isInteractive && submittedChoice === null && (
          <form
            className="mt-3 flex items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              handlePick(customInput);
            }}
          >
            <input
              type="text"
              value={customInput}
              disabled={disabled}
              onChange={(e) => setCustomInput(e.target.value)}
              placeholder={
                questionCard.custom_placeholder || "Atau ketik jawaban / detail sendiri..."
              }
              className="flex-1 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-3 py-2 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-indigo-400 focus:outline-none"
            />
            <button
              type="submit"
              disabled={disabled || !customInput.trim()}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3 py-2 text-[12.5px] font-medium text-white transition hover:bg-indigo-500 disabled:opacity-40"
            >
              <Send className="h-3.5 w-3.5" />
              <span>Kirim</span>
            </button>
          </form>
        )}
      </div>
    );
  }

  if (readyCard) {
    return (
      <div className="mt-3 rounded-2xl border border-emerald-500/35 bg-emerald-500/[0.06] p-4 shadow-sm">
        <div className="mb-2.5 flex items-center gap-2 text-emerald-600 dark:text-emerald-300">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          <span className="text-[13.5px] font-semibold">
            {readyCard.title || "Ringkasan Brief Siap Dieksekusi"}
          </span>
        </div>

        <ul className="mb-3.5 space-y-1.5 text-[12.5px] leading-relaxed text-[var(--text-primary)]">
          {readyCard.summary_points.map((pt, idx) => (
            <li key={idx} className="flex items-start gap-2">
              <span className="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-500" />
              <span>{pt}</span>
            </li>
          ))}
        </ul>

        {isInteractive && (
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={disabled}
              onClick={() =>
                handlePick(
                  "Lanjut buat sekarang sesuai seluruh ringkasan brief di atas. Jangan tanya lagi, langsung eksekusi pembuatan filenya."
                )
              }
              className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-4 py-2 text-[13px] font-semibold text-white shadow-sm transition hover:bg-emerald-500 disabled:opacity-50"
            >
              <Sparkles className="h-3.5 w-3.5" />
              <span>{readyCard.cta_label || "Lanjut Buat Sekarang"}</span>
            </button>
          </div>
        )}
      </div>
    );
  }

  return null;
}
