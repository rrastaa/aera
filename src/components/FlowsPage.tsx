import { useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  BarChart3,
  BookOpenCheck,
  Gamepad2,
  Mail,
  Sparkles,
  Workflow,
} from "lucide-react";
import QuizArenaView from "./QuizArenaView";

type ActiveFlowId = null | "quiz" | "automations";

export default function FlowsPage() {
  const [activeFlow, setActiveFlow] = useState<ActiveFlowId>(null);

  if (activeFlow === "quiz") {
    return (
      <div className="animate-page-enter mx-auto max-w-[1080px] space-y-4 [[data-fullscreen=true]_&]:max-w-none">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-3">
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={() => setActiveFlow(null)}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-surface px-3 py-1.5 text-[12px] font-medium text-text-secondary transition hover:border-border-strong hover:text-text"
            >
              <ArrowLeft size={14} />
              <span>Semua Flows</span>
            </button>
            <div className="flex items-center gap-2">
              <div className="grid h-8 w-8 place-items-center rounded-lg bg-accent/15 text-accent">
                <Gamepad2 size={16} />
              </div>
              <div>
                <h2 className="m-0 text-[15px] font-semibold text-text">Quiz Arena</h2>
                <p className="m-0 text-[11px] text-text-muted">
                  Simulasi kuis ala Kahoot · Pengaturan default &amp; model tersedia di Settings → Quiz Arena
                </p>
              </div>
            </div>
          </div>
        </div>

        <QuizArenaView />
      </div>
    );
  }

  if (activeFlow === "automations") {
    return (
      <div className="animate-page-enter mx-auto max-w-[1080px] space-y-4 [[data-fullscreen=true]_&]:max-w-none">
        <div className="flex items-center gap-3 border-b border-border pb-3">
          <button
            type="button"
            onClick={() => setActiveFlow(null)}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-surface px-3 py-1.5 text-[12px] font-medium text-text-secondary transition hover:border-border-strong hover:text-text"
          >
            <ArrowLeft size={14} />
            <span>Semua Flows</span>
          </button>
          <h2 className="m-0 text-[15px] font-semibold text-text">Automations</h2>
        </div>

        <section className="rounded-2xl border border-dashed border-border bg-card/60 p-10 text-center">
          <div className="mx-auto mb-3 grid h-12 w-12 place-items-center rounded-2xl bg-accent/15 text-accent">
            <Workflow size={22} />
          </div>
          <h3 className="m-0 text-[15px] font-semibold text-text">
            Automations Hub (Segera Hadir)
          </h3>
          <p className="mx-auto mt-1.5 max-w-[460px] text-[12.5px] text-text-muted">
            Ruang ini disiapkan untuk alur otomatis seperti Gmail → Jadwal &amp; Inbox Task,
            Daily Briefing pagi, dan Folder Watcher.
          </p>
        </section>
      </div>
    );
  }

  // --- FLOWS HUB: CARD GRID ---
  const flowCards = [
    {
      id: "quiz" as const,
      title: "Quiz Arena",
      badge: "Aktif",
      badgeClass: "bg-emerald-500/15 text-emerald-300 border-emerald-500/30",
      description:
        "Ubah materi teks, file PDF/Word, atau catatan Notes menjadi simulasi kuis interaktif ala Kahoot. Pilih Strict (khusus materi) atau Enriched, jumlah soal bebas, timer, streak, dan review.",
      icon: Gamepad2,
      accentClass: "bg-accent/15 text-accent border-accent/35",
      available: true,
    },
    {
      id: "automations" as const,
      title: "Gmail & Daily Automations",
      badge: "Roadmap",
      badgeClass: "bg-white/[0.06] text-text-muted border-border",
      description:
        "Otomatisasi pembacaan email penting menjadi jadwal Calendar & Inbox Task, Daily Briefing pagi via Voiceover, serta Folder Watcher otomatis.",
      icon: Mail,
      accentClass: "bg-indigo-500/12 text-indigo-300 border-indigo-500/25",
      available: true,
    },
    {
      id: null,
      title: "Data & Chart Builder",
      badge: "Segera",
      badgeClass: "bg-white/[0.06] text-text-muted border-border",
      description:
        "Upload CSV/Excel mentah untuk analisis statistik Python, visualisasi grafik otomatis, dan ekspor langsung ke laporan Word/PDF.",
      icon: BarChart3,
      accentClass: "bg-amber-500/12 text-amber-300 border-amber-500/25",
      available: false,
    },
    {
      id: null,
      title: "Study Flashcards",
      badge: "Segera",
      badgeClass: "bg-white/[0.06] text-text-muted border-border",
      description:
        "Buat kartu belajar otomatis dengan metode Spaced Repetition dari catatan Notes dan dokumen materi kuliahmu.",
      icon: BookOpenCheck,
      accentClass: "bg-emerald-500/12 text-emerald-300 border-emerald-500/25",
      available: false,
    },
  ];

  return (
    <div className="animate-page-enter mx-auto max-w-[1080px] space-y-5 [[data-fullscreen=true]_&]:max-w-none">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <div className="inline-flex items-center gap-1.5 rounded-full border border-accent/30 bg-accent/10 px-2.5 py-0.5 text-[11px] font-semibold text-accent">
            <Sparkles size={11} />
            <span>AERA Flows Workspace</span>
          </div>
          <h2 className="mt-2 mb-1 text-[19px] font-bold text-text">
            Pilih Flow &amp; Fitur Interaktif
          </h2>
          <p className="m-0 text-[12.5px] text-text-muted">
            Semua alat belajar, simulasi, dan otomatisasi produktivitas AERA tersusun rapi di sini.
          </p>
        </div>
      </div>

      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {flowCards.map((card) => {
          const Icon = card.icon;
          return (
            <button
              key={card.title}
              type="button"
              disabled={!card.available}
              onClick={() => {
                if (card.id) setActiveFlow(card.id);
              }}
              className={`group flex flex-col justify-between gap-4 rounded-2xl border p-5 text-left transition-all duration-150 ${
                card.available
                  ? "cursor-pointer border-border bg-card/90 hover:-translate-y-0.5 hover:border-accent/55 hover:bg-surface-hover hover:shadow-lg"
                  : "cursor-not-allowed border-border/60 bg-card/45 opacity-65"
              }`}
            >
              <div>
                <div className="mb-3.5 flex items-center justify-between gap-2">
                  <div
                    className={`grid h-11 w-11 place-items-center rounded-xl border ${card.accentClass}`}
                  >
                    <Icon size={21} />
                  </div>
                  <span
                    className={`rounded-full border px-2.5 py-0.5 text-[10.5px] font-semibold ${card.badgeClass}`}
                  >
                    {card.badge}
                  </span>
                </div>
                <h3 className="m-0 text-[15.5px] font-bold text-text">{card.title}</h3>
                <p className="mt-1.5 mb-0 text-[12.5px] leading-relaxed text-text-muted">
                  {card.description}
                </p>
              </div>

              {card.available && (
                <div className="inline-flex items-center gap-1.5 text-[12px] font-semibold text-accent">
                  <span>Buka {card.title}</span>
                  <ArrowRight
                    size={14}
                    className="transition-transform group-hover:translate-x-1"
                  />
                </div>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}
