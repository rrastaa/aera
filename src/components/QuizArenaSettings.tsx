import { useState } from "react";
import { Gamepad2, RotateCcw, Volume2, VolumeX, Zap } from "lucide-react";
import {
  DEFAULT_QUIZ_SETTINGS,
  loadQuizSettings,
  saveQuizSettings,
  type QuizArenaSettings as QuizArenaSettingsState,
  type QuizTimerOption,
} from "../services/quizSettings";
import type {
  QuizDifficulty,
  QuizQuestionType,
  QuizSourceMode,
  QuizVisualMode,
} from "../services/quiz";
import ModelVariantPicker from "./ModelVariantPicker";

export default function QuizArenaSettings() {
  const [settings, setSettings] = useState<QuizArenaSettingsState>(() => loadQuizSettings());

  const persist = (next: QuizArenaSettingsState) => {
    setSettings(next);
    saveQuizSettings(next);
  };

  return (
    <section className="rounded-[18px] border border-border bg-card/85 p-5 shadow-sm">
      <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
        <div className="flex items-start gap-3">
          <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl border border-accent/35 bg-accent/15 text-accent">
            <Gamepad2 size={19} />
          </div>
          <div>
            <h3 className="m-0 text-[15px] font-semibold text-text">Quiz Arena (Flows)</h3>
            <p className="mt-0.5 text-[12px] text-text-muted">
              Atur mode sumber soal default (Strict vs Enriched), timer per soal, skor kecepatan, efek suara, dan pembahasan.
            </p>
          </div>
        </div>

        <button
          type="button"
          onClick={() => persist(DEFAULT_QUIZ_SETTINGS)}
          className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-white/[0.04] px-2.5 py-1 text-[11px] text-text-muted hover:text-text"
        >
          <RotateCcw size={11} />
          <span>Reset Default</span>
        </button>
      </div>

      {/* Default Material Scope */}
      <div className="mb-4">
        <label className="mb-1.5 block text-[11.5px] font-semibold text-text-secondary">
          Cakupan Materi Default
        </label>
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          {(
            [
              {
                id: "strict" as QuizSourceMode,
                title: "Khusus Materi Ini Saja (Strict)",
                desc: "100% soal berasal dari teks/file/Notes yang diberikan + kutipan sumber.",
              },
              {
                id: "enriched" as QuizSourceMode,
                title: "Materi + Pengayaan (Enriched)",
                desc: "Berbasis materi kamu, boleh ditambah studi kasus & konsep relevan.",
              },
            ] as const
          ).map((opt) => (
            <button
              key={opt.id}
              type="button"
              onClick={() => persist({ ...settings, defaultSourceMode: opt.id })}
              className={`cursor-pointer rounded-xl border p-3 text-left transition ${
                settings.defaultSourceMode === opt.id
                  ? "border-accent bg-accent/15 text-text"
                  : "border-border bg-elevated/60 text-text-secondary hover:border-border-strong"
              }`}
            >
              <div className="text-[12.5px] font-semibold">{opt.title}</div>
              <div className="mt-0.5 text-[11px] text-text-muted">{opt.desc}</div>
            </button>
          ))}
        </div>
      </div>

      {/* Grid: Question Count, Difficulty, Question Type, Timer */}
      <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2 lg:grid-cols-4">
        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">
            Jumlah Soal Default
          </label>
          <div className="flex items-center gap-1.5">
            <div className="grid flex-1 grid-cols-4 gap-1 rounded-xl border border-border bg-elevated p-1">
              {[5, 10, 15, 20].map((n) => (
                <button
                  key={n}
                  type="button"
                  onClick={() => persist({ ...settings, defaultQuestionCount: n })}
                  className={`cursor-pointer rounded-lg py-1.5 text-[11.5px] font-semibold transition ${
                    settings.defaultQuestionCount === n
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
              value={settings.defaultQuestionCount}
              onChange={(e) => {
                const v = parseInt(e.target.value, 10);
                if (!Number.isNaN(v) && v >= 1) {
                  persist({ ...settings, defaultQuestionCount: v });
                }
              }}
              title="Atau ketik jumlah soal manual (tanpa batas)"
              className="w-16 rounded-xl border border-border bg-elevated px-2 py-2 text-center text-[12px] font-semibold text-text outline-none focus:border-accent"
            />
          </div>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">Kesulitan</label>
          <select
            value={settings.defaultDifficulty}
            onChange={(e) =>
              persist({ ...settings, defaultDifficulty: e.target.value as QuizDifficulty })
            }
            className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
          >
            <option value="easy">Mudah</option>
            <option value="medium">Sedang</option>
            <option value="hard">Sulit</option>
            <option value="mixed">Campuran</option>
          </select>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">Tipe Soal</label>
          <select
            value={settings.defaultQuestionType}
            onChange={(e) =>
              persist({ ...settings, defaultQuestionType: e.target.value as QuizQuestionType })
            }
            className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
          >
            <option value="mcq">Pilihan Ganda (4 Opsi)</option>
            <option value="true_false">Benar / Salah</option>
            <option value="mixed">Campuran</option>
          </select>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">
            Timer per Soal
          </label>
          <select
            value={settings.secondsPerQuestion}
            onChange={(e) =>
              persist({
                ...settings,
                secondsPerQuestion: Number(e.target.value) as QuizTimerOption,
              })
            }
            className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
          >
            <option value={0}>Tanpa Timer (Santai)</option>
            <option value={15}>15 detik (Cepat)</option>
            <option value={20}>20 detik (Standar Kahoot)</option>
            <option value={30}>30 detik</option>
            <option value={45}>45 detik</option>
          </select>
        </div>
      </div>

      {/* Gameplay Toggles */}
      <div className="mt-4 grid grid-cols-1 gap-2.5 border-t border-border pt-4 sm:grid-cols-3">
        <button
          type="button"
          onClick={() =>
            persist({ ...settings, enableSpeedScoring: !settings.enableSpeedScoring })
          }
          className={`flex cursor-pointer items-center justify-between gap-2 rounded-xl border px-3.5 py-2.5 text-left transition ${
            settings.enableSpeedScoring
              ? "border-accent/45 bg-accent/12 text-text"
              : "border-border bg-elevated/50 text-text-muted"
          }`}
        >
          <div className="flex items-center gap-2">
            <Zap size={14} className={settings.enableSpeedScoring ? "text-accent" : ""} />
            <span className="text-[12px] font-medium">Skor Kecepatan & Streak</span>
          </div>
          <span className="text-[11px] font-semibold">
            {settings.enableSpeedScoring ? "ON" : "OFF"}
          </span>
        </button>

        <button
          type="button"
          onClick={() =>
            persist({ ...settings, enableSoundEffects: !settings.enableSoundEffects })
          }
          className={`flex cursor-pointer items-center justify-between gap-2 rounded-xl border px-3.5 py-2.5 text-left transition ${
            settings.enableSoundEffects
              ? "border-accent/45 bg-accent/12 text-text"
              : "border-border bg-elevated/50 text-text-muted"
          }`}
        >
          <div className="flex items-center gap-2">
            {settings.enableSoundEffects ? (
              <Volume2 size={14} className="text-accent" />
            ) : (
              <VolumeX size={14} />
            )}
            <span className="text-[12px] font-medium">Efek Suara (SFX)</span>
          </div>
          <span className="text-[11px] font-semibold">
            {settings.enableSoundEffects ? "ON" : "OFF"}
          </span>
        </button>

        <button
          type="button"
          onClick={() =>
            persist({ ...settings, autoShowExplanation: !settings.autoShowExplanation })
          }
          className={`flex cursor-pointer items-center justify-between gap-2 rounded-xl border px-3.5 py-2.5 text-left transition ${
            settings.autoShowExplanation
              ? "border-accent/45 bg-accent/12 text-text"
              : "border-border bg-elevated/50 text-text-muted"
          }`}
        >
          <span className="text-[12px] font-medium">Pembahasan Instan</span>
          <span className="text-[11px] font-semibold">
            {settings.autoShowExplanation ? "ON" : "OFF"}
          </span>
        </button>
      </div>
      {/* Default Visual Mode & Full Coverage */}
      <div className="mt-4 grid grid-cols-1 gap-3 border-t border-border pt-4 sm:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">
            Visual / Grafik Soal Default
          </label>
          <select
            value={settings.defaultVisualMode}
            onChange={(e) =>
              persist({ ...settings, defaultVisualMode: e.target.value as QuizVisualMode })
            }
            className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent"
          >
            <option value="auto">Otomatis (Grafik matplotlib + SVG + Foto PDF)</option>
            <option value="charts_svg">Grafik matplotlib &amp; Diagram SVG Saja</option>
            <option value="pdf_only">Foto dari PDF Materi Saja</option>
            <option value="none">Teks Saja (Tercepat)</option>
          </select>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">
            Mode 100% Semua Materi (Auto-Plan) Default
          </label>
          <button
            type="button"
            onClick={() =>
              persist({ ...settings, defaultFullCoverage: !settings.defaultFullCoverage })
            }
            className={`flex cursor-pointer items-center justify-between gap-2 rounded-xl border px-3.5 py-2 text-left transition ${
              settings.defaultFullCoverage
                ? "border-emerald-400/50 bg-emerald-500/15 text-text"
                : "border-border bg-elevated/60 text-text-muted"
            }`}
          >
            <span className="text-[12px] font-medium">
              Analisis Blueprint 100% Materi Dulu
            </span>
            <span className="text-[11px] font-semibold">
              {settings.defaultFullCoverage ? "ON" : "OFF"}
            </span>
          </button>
        </div>
      </div>

      {/* Dedicated AI Model Picker for Quiz Arena */}
      <div className="mt-4 border-t border-border pt-4">
        <ModelVariantPicker
          label="Model AI untuk Generate Soal Quiz Arena"
          helperText="Pilih model favoritmu dari semua provider/variant yang aktif (misal Gemini, OpenAI, TokenMurah, Ollama) atau biarkan mengikuti routing Chat default."
          value={settings.modelOverride}
          onChange={(nextModel) => persist({ ...settings, modelOverride: nextModel })}
        />
      </div>
    </section>
  );
}
