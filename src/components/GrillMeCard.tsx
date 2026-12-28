import { useCallback, useEffect, useState } from "react";
import {
  Check,
  CheckCircle2,
  MessageSquareText,
  Send,
  Sparkles,
} from "lucide-react";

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

  const handlePick = useCallback(
    (answer: string) => {
      const clean = answer.trim();
      if (!clean || disabled) return;
      setSubmittedChoice(clean);
      onSelectAnswer(clean);
    },
    [disabled, onSelectAnswer],
  );

  useEffect(() => {
    if (!questionCard || disabled || questionCard.options.length === 0) return;

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      const num = Number(event.key);
      if (Number.isInteger(num) && num >= 1 && num <= questionCard.options.length && num <= 9) {
        const opt = questionCard.options[num - 1];
        if (opt) {
          event.preventDefault();
          handlePick(opt.label);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [questionCard, disabled, handlePick]);

  if (questionCard) {
    const stepText =
      questionCard.step && questionCard.total_estimate
        ? `Pertanyaan ${questionCard.step} dari ~${questionCard.total_estimate}`
        : questionCard.step
          ? `Pertanyaan ${questionCard.step}`
          : "Klarifikasi Brief";

    const progressPct =
      questionCard.step && questionCard.total_estimate && questionCard.total_estimate > 0
        ? Math.min(100, Math.max(8, Math.round((questionCard.step / questionCard.total_estimate) * 100)))
        : null;

    return (
      <div className="mt-3 overflow-hidden rounded-2xl border border-[rgba(120,157,255,0.2)] bg-[rgba(16,25,44,0.88)] shadow-[0_14px_34px_rgba(2,6,18,0.45)] backdrop-blur-md">
        {progressPct !== null && (
          <div className="h-[3px] w-full bg-white/[0.06]">
            <div
              className="h-full rounded-r-full bg-gradient-to-r from-[#4b7df3] via-[#759eff] to-[#7be0b4] transition-all duration-300"
              style={{ width: `${progressPct}%` }}
            />
          </div>
        )}

        <div className="p-4">
          <div className="mb-2.5 flex items-center justify-between gap-2">
            <div className="inline-flex items-center gap-1.5 rounded-full border border-[rgba(120,157,255,0.24)] bg-[rgba(100,143,255,0.12)] px-2.5 py-0.5 text-[11px] font-semibold text-[#b4cbff]">
              <MessageSquareText className="h-3.5 w-3.5 text-[#8cb2ff]" />
              <span>Grill Me · {stepText}</span>
            </div>
            {!isInteractive ? (
              <span className="inline-flex items-center gap-1 rounded-full border border-white/10 bg-white/[0.04] px-2 py-0.5 text-[10.5px] font-medium text-[#8ba0c4]">
                <Check className="h-3 w-3 text-[#7be0b4]" />
                Terjawab
              </span>
            ) : (
              questionCard.options.length > 0 && (
                <span className="text-[10.5px] text-[#7388ad]">
                  Tekan 1–{Math.min(9, questionCard.options.length)}
                </span>
              )
            )}
          </div>

          <p className="mb-3.5 text-[13.5px] font-medium leading-[1.6] text-[#eef3ff]">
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
                    className={`group flex w-full items-center justify-between gap-2.5 rounded-xl border px-3.5 py-2.5 text-left text-[12.5px] transition-all duration-150 ${
                      isSelected
                        ? "border-[#6692ff] bg-[rgba(100,143,255,0.2)] font-medium text-white shadow-[0_0_0_1px_rgba(102,146,255,0.25)]"
                        : disabled
                          ? "cursor-default border-[#202d47] bg-[#0c1322]/55 text-[#7e91b3] opacity-70"
                          : "cursor-pointer border-[#263552] bg-[#0e1729]/85 text-[#dce6fa] hover:-translate-y-[0.5px] hover:border-[rgba(114,152,255,0.55)] hover:bg-[rgba(100,143,255,0.12)] hover:text-white"
                    }`}
                  >
                    <span className="flex min-w-0 items-center gap-2.5">
                      <span
                        className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-lg border text-[11px] font-semibold transition-colors ${
                          isSelected
                            ? "border-[#729aff] bg-[#527ff0] text-white"
                            : "border-[#2d3e60] bg-[#14213a] text-[#9bb5e6] group-hover:border-[#5b86eb] group-hover:bg-[#1a2c4d] group-hover:text-white"
                        }`}
                      >
                        {isSelected ? <Check className="h-3.5 w-3.5" /> : idx + 1}
                      </span>
                      <span className="leading-[1.45]">{opt.label}</span>
                    </span>
                    {opt.recommended && (
                      <span className="shrink-0 rounded-full border border-[rgba(101,214,164,0.28)] bg-[rgba(101,214,164,0.1)] px-2.5 py-0.5 text-[10px] font-semibold text-[#7be0b4]">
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
                className="h-9 flex-1 rounded-xl border border-[#283959] bg-[#0b1220] px-3 text-[12.5px] text-[#edf3ff] placeholder:text-[#6f82a3] transition-colors focus:border-[#6e97ff] focus:outline-none"
              />
              <button
                type="submit"
                disabled={disabled || !customInput.trim()}
                className="inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-xl border-none bg-gradient-to-r from-[#4b7df3] to-[#6391ff] px-3.5 text-[12px] font-semibold text-white shadow-sm transition-all hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <Send className="h-3.5 w-3.5" />
                <span>Kirim</span>
              </button>
            </form>
          )}
        </div>
      </div>
    );
  }

  if (readyCard) {
    return (
      <div className="mt-3 rounded-2xl border border-[rgba(101,214,164,0.3)] bg-[rgba(16,34,34,0.72)] p-4 shadow-[0_14px_34px_rgba(2,6,18,0.4)] backdrop-blur-md">
        <div className="mb-2.5 flex items-center gap-2 text-[#7be0b4]">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          <span className="text-[13.5px] font-semibold text-[#e6fbf1]">
            {readyCard.title || "Ringkasan Brief Siap Dieksekusi"}
          </span>
        </div>

        <ul className="mb-3.5 space-y-1.5 text-[12.5px] leading-relaxed text-[#d7e8e3]">
          {readyCard.summary_points.map((pt, idx) => (
            <li key={idx} className="flex items-start gap-2">
              <span className="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-[#65d6a4]" />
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
              className="inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-xl border-none bg-gradient-to-r from-[#2eb882] to-[#3cc991] px-4 text-[12.5px] font-semibold text-[#072117] shadow-sm transition-all hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-50"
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
