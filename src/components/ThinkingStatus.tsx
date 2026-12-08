import { useEffect, useMemo, useState } from "react";
import type { AIResponseMode } from "../services/ai";

interface ThinkingStatusProps {
  promptText: string;
  mode: AIResponseMode;
  liveStatus?: string | null;
  compact?: boolean;
}

// Menentukan urutan fase berpikir kontekstual berdasarkan isi prompt dan mode respons aktif
function resolveThinkingPhases(
  promptText: string,
  mode: AIResponseMode,
): string[] {
  const lower = promptText.toLowerCase();

  const isMemoryOrPersonal =
    /\b(ingat|remember|namaku|nama saya|siapa aku|siapa saya|preferensi|memori|memory|tentang aku|about me)\b/.test(
      lower,
    );
  const isCodingOrTechnical =
    /```|\b(code|kode|koding|kodingan|bug|error|debug|rust|typescript|javascript|react|tauri|sqlite|sql|api|fetch|json|function|fungsi|refactor|component|build|compile)\b/.test(
      lower,
    );
  const isDecisionOrDeep =
    mode === "deep" ||
    /\b(bandingkan|compare|pilih|keputusan|decide|decision|kenapa|mengapa|why|arsitektur|architecture|strategi|strategy|analisis|analyze|evaluasi|tradeoff|trade-off|vs)\b/.test(
      lower,
    );

  if (isMemoryOrPersonal) {
    return [
      "Recalling context",
      "Understanding request",
      "Connecting memories",
      "Composing answer",
    ];
  }

  if (isCodingOrTechnical) {
    return mode === "quick"
      ? ["Understanding", "Analyzing code", "Preparing solution"]
      : [
          "Understanding request",
          "Analyzing logic",
          "Structuring solution",
          "Drafting response",
        ];
  }

  if (isDecisionOrDeep) {
    return [
      "Understanding context",
      "Evaluating options",
      "Making decision",
      "Synthesizing answer",
    ];
  }

  if (mode === "quick") {
    return ["Understanding", "Processing", "Preparing answer"];
  }

  return ["Understanding", "Processing context", "Composing response"];
}

// Indikator proses tanpa border, background, maupun padding agar terasa ringan dan modern
export default function ThinkingStatus({
  promptText,
  mode,
  liveStatus,
  compact = false,
}: ThinkingStatusProps) {
  const phases = useMemo(
    () => resolveThinkingPhases(promptText, mode),
    [promptText, mode],
  );
  const [phaseIndex, setPhaseIndex] = useState(0);

  useEffect(() => {
    setPhaseIndex(0);
    if (liveStatus || phases.length <= 1) return;

    const intervalMs = mode === "quick" ? 1200 : mode === "deep" ? 1850 : 1550;
    const timer = window.setInterval(() => {
      setPhaseIndex((prev) =>
        prev < phases.length - 1 ? prev + 1 : prev,
      );
    }, intervalMs);

    return () => window.clearInterval(timer);
  }, [phases, mode, liveStatus]);

  const currentPhase = liveStatus?.trim() || phases[phaseIndex] || phases[0];
  const label = currentPhase.endsWith("...") ? currentPhase : `${currentPhase}...`;

  return (
    <div
      className={`relative z-10 flex items-center select-none ${
        compact ? "min-h-[22px] pt-1 pl-0.5" : "min-h-[30px]"
      }`}
      role="status"
      aria-live="polite"
      aria-label={label}
    >
      <span key={label} className="aera-phase-enter">
        <span
          className={`aera-shimmer-text font-medium tracking-[0.01em] ${
            compact ? "text-[12px]" : "text-[13px]"
          }`}
        >
          {label}
        </span>
      </span>
    </div>
  );
}
