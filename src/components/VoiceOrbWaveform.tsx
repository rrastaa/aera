import { useMemo } from "react";

export type VoiceVisualState =
  | "idle"
  | "calibrating"
  | "listening"
  | "user_speaking"
  | "processing"
  | "speaking"
  | "paused";

interface VoiceOrbWaveformProps {
  state: VoiceVisualState;
  audioLevel: number; // 0..1
  waveform: number[]; // 16 normalized bands
  compact?: boolean;
}

export function AeraMiniOrb({
  state,
  audioLevel = 0,
}: {
  state: VoiceVisualState;
  audioLevel?: number;
}) {
  const isActive =
    state === "calibrating" ||
    state === "listening" ||
    state === "user_speaking" ||
    state === "processing" ||
    state === "speaking";

  const scale = 1 + Math.min(0.24, audioLevel * 0.25);

  const coreGradient =
    state === "user_speaking"
      ? "from-[#5eead4] via-[#477ff5] to-[#8b5cf6]"
      : state === "speaking"
        ? "from-[#93c5fd] via-[#6b9cff] to-[#a78bfa]"
        : state === "processing"
          ? "from-[#c4b5fd] via-[#6b9cff] to-[#38bdf8]"
          : "from-[#6b9cff] via-[#477ff5] to-[#3b5bdb]";

  return (
    <div className="relative grid h-8 w-8 shrink-0 place-items-center">
      {isActive && (
        <span
          aria-hidden="true"
          className="absolute inset-0 rounded-full bg-[#6b9cff]/30 blur-[6px] transition-transform duration-100"
          style={{ transform: `scale(${scale + 0.15})` }}
        />
      )}
      <span
        aria-hidden="true"
        className={`relative h-6 w-6 rounded-full bg-gradient-to-br ${coreGradient} shadow-[0_0_16px_rgba(107,156,255,0.55)] transition-transform duration-100 ${
          state === "processing" ? "animate-spin" : ""
        }`}
        style={{ transform: `scale(${scale})` }}
      >
        <span className="absolute top-1 left-1.5 h-1.5 w-2.5 rounded-full bg-white/55 blur-[1px]" />
      </span>
    </div>
  );
}

export default function VoiceOrbWaveform({
  state,
  audioLevel,
  waveform,
  compact = false,
}: VoiceOrbWaveformProps) {
  const bars = useMemo(() => {
    const src = waveform.length >= 16 ? waveform.slice(0, 16) : Array(16).fill(0.1);
    return src.map((v, idx) => {
      // Taper outer bars softly for a natural acoustic envelope
      const centerDist = Math.abs(idx - 7.5) / 7.5;
      const envelope = 1 - centerDist * 0.36;
      const base =
        state === "paused" || state === "idle"
          ? 0.12
          : state === "processing"
            ? 0.22 + ((idx % 4) * 0.08)
            : Math.max(0.12, Math.min(1, v));
      return Math.max(0.1, Math.min(1, base * envelope));
    });
  }, [waveform, state]);

  const orbScale =
    state === "paused" || state === "idle"
      ? 0.94
      : 1 + Math.min(0.22, audioLevel * 0.26);

  const statusMeta = useMemo(() => {
    switch (state) {
      case "calibrating":
        return {
          label: "Calibrating mic...",
          ring: "border-[#93c5fd]/40",
          glow: "rgba(147, 197, 253, 0.28)",
          barColor: "from-[#93c5fd] to-[#6b9cff]",
          orbGrad: "from-[#93c5fd] via-[#6b9cff] to-[#477ff5]",
        };
      case "listening":
        return {
          label: "Listening...",
          ring: "border-[#6b9cff]/45",
          glow: "rgba(107, 156, 255, 0.36)",
          barColor: "from-[#6b9cff] to-[#93c5fd]",
          orbGrad: "from-[#7aa7ff] via-[#477ff5] to-[#3b5bdb]",
        };
      case "user_speaking":
        return {
          label: "Hearing you...",
          ring: "border-[#5eead4]/60",
          glow: "rgba(74, 214, 161, 0.42)",
          barColor: "from-[#4ad6a1] to-[#6b9cff]",
          orbGrad: "from-[#5eead4] via-[#477ff5] to-[#7c3aed]",
        };
      case "processing":
        return {
          label: "Thinking...",
          ring: "border-[#a78bfa]/65",
          glow: "rgba(155, 130, 255, 0.42)",
          barColor: "from-[#9b82ff] to-[#6b9cff]",
          orbGrad: "from-[#c4b5fd] via-[#6b9cff] to-[#38bdf8]",
        };
      case "speaking":
        return {
          label: "Aera Speaking",
          ring: "border-[#93c5fd]/65",
          glow: "rgba(114, 152, 255, 0.48)",
          barColor: "from-[#93c5fd] via-[#6b9cff] to-[#a78bfa]",
          orbGrad: "from-[#93c5fd] via-[#5d8df2] to-[#8b5cf6]",
        };
      case "paused":
        return {
          label: "Paused",
          ring: "border-white/15",
          glow: "rgba(148, 163, 184, 0.16)",
          barColor: "from-white/30 to-white/20",
          orbGrad: "from-[#64748b] via-[#475569] to-[#334155]",
        };
      default:
        return {
          label: "Ready",
          ring: "border-white/20",
          glow: "rgba(107, 156, 255, 0.22)",
          barColor: "from-[#6b9cff]/60 to-[#93c5fd]/50",
          orbGrad: "from-[#6b9cff] via-[#477ff5] to-[#1e3a8a]",
        };
    }
  }, [state]);

  const orbSize = compact ? "h-16 w-16" : "h-[86px] w-[86px]";
  const haloSize = compact ? "h-24 w-24" : "h-[126px] w-[126px]";

  return (
    <div className="flex flex-col items-center justify-center gap-3.5 select-none">
      {/* Hybrid AI Orb */}
      <div className={`relative grid ${haloSize} place-items-center`}>
        {/* Soft ambient aura */}
        <div
          aria-hidden="true"
          className="absolute inset-0 rounded-full blur-2xl transition-all duration-150"
          style={{
            background: `radial-gradient(circle, ${statusMeta.glow} 0%, transparent 70%)`,
            transform: `scale(${orbScale + 0.12})`,
          }}
        />

        {/* Animated outer ring */}
        <div
          aria-hidden="true"
          className={`absolute inset-2 rounded-full border ${statusMeta.ring} transition-transform duration-150 ${
            state === "processing" ? "animate-spin border-dashed" : ""
          }`}
          style={{ transform: `scale(${orbScale})` }}
        />

        {/* Luminous Core Sphere */}
        <div
          className={`relative ${orbSize} rounded-full bg-gradient-to-br ${statusMeta.orbGrad} shadow-[inset_0_2px_14px_rgba(255,255,255,0.45),0_10px_32px_rgba(37,99,235,0.42)] transition-transform duration-100`}
          style={{ transform: `scale(${orbScale})` }}
        >
          <span
            aria-hidden="true"
            className="absolute top-2.5 left-3.5 h-3.5 w-6 rounded-full bg-white/50 blur-[3px]"
          />
          <span
            aria-hidden="true"
            className="absolute right-3 bottom-2.5 h-4 w-4 rounded-full bg-white/20 blur-[4px]"
          />
        </div>
      </div>

      {/* Real-time Audio Waveform */}
      <div
        className="flex h-9 items-center justify-center gap-[4px]"
        aria-hidden="true"
      >
        {bars.map((level, idx) => (
          <span
            key={idx}
            className={`w-[3.5px] rounded-full bg-gradient-to-t ${statusMeta.barColor} transition-[height] duration-75`}
            style={{
              height: `${Math.round(6 + level * 28)}px`,
              opacity: state === "paused" || state === "idle" ? 0.35 : 0.92,
            }}
          />
        ))}
      </div>

      {/* State label with shimmer when processing/listening */}
      <div className="text-center">
        <span
          className={
            state === "processing" || state === "listening"
              ? "aera-shimmer-text text-[12.5px] font-semibold tracking-[0.02em]"
              : "text-[12.5px] font-semibold tracking-[0.02em] text-[#dbe7ff]"
          }
        >
          {statusMeta.label}
        </span>
      </div>
    </div>
  );
}
