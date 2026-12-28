import { memo, useMemo, useState, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import rehypeHighlight from "rehype-highlight";
import rehypeKatex from "rehype-katex";
import { Check, CheckCircle2, Copy, ExternalLink, Maximize2, RotateCcw, Send, X, XCircle } from "lucide-react";
import "highlight.js/styles/github-dark.css";
import "katex/dist/katex.min.css";
import { normalizeMathMarkdown } from "../services/mathFormatting";
import MathText from "./MathText";

interface MarkdownMessageProps {
  content: string;
  onSelectOptions?: (formattedAnswer: string) => void;
}

interface OptionGroup {
  question?: string;
  choices: string[];
}

interface QuizQuestion {
  q: string;
  o: string[];
  a: number;
  e?: string;
}

// Mengekstrak teks mentah dari node React untuk disalin ke clipboard
function extractText(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") {
    return String(node);
  }
  if (Array.isArray(node)) {
    return node.map(extractText).join("");
  }
  if (node && typeof node === "object" && "props" in node) {
    const props = (node as { props?: { children?: ReactNode } }).props;
    return extractText(props?.children);
  }
  return "";
}

// Memastikan URL tautan hanya menggunakan protokol yang aman
function sanitizeHref(url: string): string {
  const trimmed = url.trim();
  if (!trimmed) return "";

  if (trimmed.startsWith("#") || trimmed.startsWith("/")) {
    return trimmed;
  }

  if (trimmed === "aera-underline://u") {
    return trimmed;
  }

  try {
    const parsed = new URL(trimmed);
    if (
      parsed.protocol === "http:" ||
      parsed.protocol === "https:" ||
      parsed.protocol === "mailto:"
    ) {
      return parsed.toString();
    }
  } catch {
    return "";
  }

  return "";
}

// Mengonversi array objek JS sederhana (seperti `{q:"...",o:[...],a:1,e:"..."}`) menjadi JSON valid tanpa eval
function parseJsObjectArraySafely(raw: string): QuizQuestion[] | null {
  let normalized = "";
  let inString = false;
  let quoteChar = "";
  let escaped = false;
  let i = 0;

  while (i < raw.length) {
    const ch = raw[i];
    if (inString) {
      if (escaped) {
        normalized += ch;
        escaped = false;
      } else if (ch === "\\") {
        normalized += ch;
        escaped = true;
      } else if (ch === quoteChar) {
        normalized += '"';
        inString = false;
      } else if (quoteChar === "'" && ch === '"') {
        normalized += '\\"';
      } else {
        normalized += ch;
      }
      i++;
      continue;
    }

    if (ch === '"' || ch === "'") {
      inString = true;
      quoteChar = ch;
      normalized += '"';
      i++;
      continue;
    }

    // Jika menemukan identifier diikuti ':' setelah '{' atau ',', kutip sebagai key JSON
    if (/[a-zA-Z_$]/.test(ch)) {
      const prevNonWs = normalized.trimEnd().slice(-1);
      if (prevNonWs === "{" || prevNonWs === ",") {
        const match = /^[a-zA-Z_$][a-zA-Z0-9_$]*\s*:/.exec(raw.slice(i));
        if (match) {
          const colonIdx = match[0].indexOf(":");
          const keyName = match[0].slice(0, colonIdx).trim();
          normalized += `"${keyName}":`;
          i += match[0].length;
          continue;
        }
      }
    }

    normalized += ch;
    i++;
  }

  // Hapus trailing comma sebelum ']' atau '}'
  normalized = normalized.replace(/,\s*([}\]])/g, "$1");

  try {
    const parsed: unknown = JSON.parse(normalized);
    if (!Array.isArray(parsed) || parsed.length === 0) return null;
    const valid = parsed.filter(
      (item): item is QuizQuestion =>
        Boolean(item) &&
        typeof item === "object" &&
        typeof (item as QuizQuestion).q === "string" &&
        Array.isArray((item as QuizQuestion).o) &&
        typeof (item as QuizQuestion).a === "number",
    );
    return valid.length > 0 ? valid : null;
  } catch {
    return null;
  }
}

function mapWidgetIcon(tag: string): string {
  const nameMatch = /\bname\s*=\s*["']([^"']+)["']/.exec(tag);
  const name = nameMatch?.[1] ?? "";
  switch (name) {
    case "arrow-down":
      return "\n\n↓\n\n";
    case "arrow-up":
      return "\n\n↑\n\n";
    case "arrow-down-up":
      return "\n\n↕\n\n";
    case "arrow-right":
      return " → ";
    case "check-circle-filled":
    case "check-circle":
      return "✅ ";
    case "x-circle":
      return "❌ ";
    default:
      return "";
  }
}

function extractXmlAttrValue(tag: string, attrName: string): string {
  const regex = new RegExp(`\\b${attrName}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`, "i");
  const match = regex.exec(tag);
  return (match?.[1] ?? match?.[2] ?? "").trim();
}

// Membersihkan markup UI ChatGPT/DIL (`<box>`, `<row>`, `<AsyncImage>`, `<Entity>`, `<Link>`, `{@body ...}`)
// di luar fenced code block dan inline code agar tetap terbaca rapi atau dirender sebagai kuis interaktif
// tanpa pernah mengubah isi ```code``` block atau `inline code` nyata.
function sanitizeNonCodeProse(segment: string): string {
  const hasWidgetMarkup =
    /<(?:box|row|col|stack|card|grid|text|badge|pill|chip|icon|divider|AsyncImage|Entity|Link|radio-group|radio|title|button|avatar|citation|cite)\b/i.test(
      segment,
    ) || /\{(?:@body|#each|#if)\b/.test(segment);

  if (!hasWidgetMarkup) {
    return segment;
  }

  // Lindungi `inline code` agar contoh kode JSX/HTML di dalam backtick tidak tersentuh
  const inlineCodes: string[] = [];
  let out = segment.replace(/`[^`\n]+`/g, (match) => {
    const idx = inlineCodes.length;
    inlineCodes.push(match);
    return `\uE000CODE${idx}\uE001`;
  });

  // 1. Tangani blok kuis DIL: `{@body const questions = [...]} ... <box ...>{#each questions ...}...</box>`
  const questionsMatch =
    /\{@body\s+const\s+questions\s*=\s*(\[[\s\S]*?\])\s*\}/.exec(out);
  if (questionsMatch) {
    const parsedQuestions = parseJsObjectArraySafely(questionsMatch[1]);
    if (parsedQuestions) {
      const startIdx = questionsMatch.index;
      // Cari akhir blok kuis (`</box>` terakhir setelah `{#each questions` atau akhir segmen jika terpotong)
      const tailSlice = out.slice(startIdx);
      const quizEndMatch = /\{#each\s+questions[\s\S]*?<\/box>/i.exec(
        tailSlice,
      );
      const quizFence = `\n\n\`\`\`aera-quiz\n${JSON.stringify(parsedQuestions)}\n\`\`\`\n\n`;

      if (quizEndMatch) {
        const endIdx = startIdx + quizEndMatch.index + quizEndMatch[0].length;
        out = out.slice(0, startIdx) + quizFence + out.slice(endIdx);
      } else {
        // Sedang streaming atau penutup `</box>` terlewat: gantikan dari `{@body` sampai akhir `{@body`/`<box`
        const partialEnd = /<box\b[\s\S]*$/i.exec(tailSlice);
        if (partialEnd) {
          out = out.slice(0, startIdx) + quizFence;
        }
      }
    }
  }

  // 2. Bersihkan ekspresi DIL/Svelte dan konversi komponen visual menjadi Markdown standar yang bersih
  out = out
    .replace(/\{@body[\s\S]*?\}/g, "")
    .replace(/\{(?:\/?(?:each|if)|:else(?:\s+if[^}]*)?)[^}]*\}/g, "")
    .replace(/<AsyncImage\b[^>]*\/?>/gi, "")
    .replace(/<avatar\b[^>]*\/?>/gi, "")
    .replace(/<Entity\b[^>]*>([\s\S]*?)<\/Entity>/gi, (tag, inner: string) => {
      const val = extractXmlAttrValue(tag, "value");
      return inner.trim() || val;
    })
    .replace(/<Entity\b[^>]*\/?>/gi, (tag) => extractXmlAttrValue(tag, "value"))
    .replace(/<Link\b[^>]*>([\s\S]*?)<\/Link>/gi, (tag, inner: string) => {
      const href = extractXmlAttrValue(tag, "href") || extractXmlAttrValue(tag, "url");
      const label = inner.trim() || extractXmlAttrValue(tag, "title") || href;
      const safe = href ? sanitizeHref(href) : "";
      return safe ? `[${label}](${safe})` : label;
    })
    .replace(/<Link\b[^>]*\/?>/gi, (tag) => {
      const href = extractXmlAttrValue(tag, "href") || extractXmlAttrValue(tag, "url");
      const label = extractXmlAttrValue(tag, "title") || extractXmlAttrValue(tag, "label") || href;
      const safe = href ? sanitizeHref(href) : "";
      return safe ? `[${label}](${safe})` : label;
    })
    .replace(/<divider\b[^>]*\/?>/gi, "\n\n---\n\n")
    .replace(/<icon\b[^>]*\/?>/gi, (tag) => mapWidgetIcon(tag))
    .replace(/<(?:badge|pill|chip)\b[^>]*>([\s\S]*?)<\/(?:badge|pill|chip)>/gi, " `$1` ")
    .replace(/<title\b[^>]*>([\s\S]*?)<\/title>/gi, "**$1**")
    .replace(/<text\b[^>]*>([\s\S]*?)<\/text>/gi, "$1")
    .replace(/<(?:b|strong)\b[^>]*>([\s\S]*?)<\/(?:b|strong)>/gi, "**$1**")
    .replace(/<(?:i|em)\b[^>]*>([\s\S]*?)<\/(?:i|em)>/gi, "*$1*")
    .replace(/<(?:s|del|strike)\b[^>]*>([\s\S]*?)<\/(?:s|del|strike)>/gi, "~~$1~~")
    .replace(/<u\b[^>]*>([\s\S]*?)<\/u>/gi, "[$1](aera-underline://u)")
    .replace(/\+\+([^\n+][\s\S]*?[^\n+]|[^\n+])\+\+/g, "[$1](aera-underline://u)");

  // 3. Gabungkan `<row>...</row>` sederhana (seperti skor pertandingan) menjadi 1 baris horizontal rapi
  out = out.replace(/<row\b[^>]*>([\s\S]*?)<\/row>/gi, (full, inner: string) => {
    if (/<(?:box|row|col|stack|card|grid)\b/i.test(inner) || /\|[-:]+\|/.test(inner)) {
      return full;
    }
    const items = inner
      .split("\n")
      .map((l) => l.trim())
      .filter(Boolean);
    return items.length > 0 ? `\n\n${items.join("  ")}\n\n` : "\n";
  });

  // 4. Hapus tag pembungkus layout yang tersisa
  out = out.replace(
    /<\/?(?:box|row|col|stack|card|grid|radio-group|radio|button|citation|cite)\b[^>]*\/?>/gi,
    "\n",
  );

  // 5. Hapus indentasi berlebih dari dalam `<box>/<row>` & pastikan ada baris kosong sebelum tabel GFM
  const lines = out
    .split("\n")
    .map((line) => line.replace(/^[ \t]+(?![-*+]\s|\d+\.\s)/, "").trimEnd());

  const normalizedLines: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    const curr = lines[i];
    const next = lines[i + 1] ?? "";
    const prev = normalizedLines[normalizedLines.length - 1] ?? "";
    const isTableHeader =
      curr.startsWith("|") && /^\|\s*[-:]+/.test(next);
    if (isTableHeader && prev !== "" && !prev.startsWith("|")) {
      normalizedLines.push("");
    }
    normalizedLines.push(curr);
  }

  out = normalizedLines
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();

  // Kembalikan inline code yang dilindungi
  out = out.replace(/\uE000CODE(\d+)\uE001/g, (_, idx: string) => inlineCodes[Number(idx)] ?? "");

  return out;
}

function preprocessMessageContent(raw: string): string {
  const parts = raw.split(/(```[\s\S]*?(?:```|$))/g);
  const sanitized = parts
    .map((part, idx) => (idx % 2 === 1 ? part : sanitizeNonCodeProse(part)))
    .join("");
  return normalizeMathMarkdown(sanitized);
}

function parseOptionGroups(rawJson: string): OptionGroup[] | null {
  try {
    const parsed: unknown = JSON.parse(rawJson);
    if (!Array.isArray(parsed) || parsed.length === 0) return null;

    if (parsed.every((item) => typeof item === "string")) {
      return [{ choices: parsed as string[] }];
    }

    const groups: OptionGroup[] = [];
    for (const item of parsed) {
      if (item && typeof item === "object" && "choices" in item) {
        const obj = item as { question?: unknown; choices?: unknown };
        if (Array.isArray(obj.choices)) {
          const choices = obj.choices.filter(
            (c): c is string => typeof c === "string" && c.trim().length > 0,
          );
          if (choices.length > 0) {
            groups.push({
              question: typeof obj.question === "string" ? obj.question : undefined,
              choices,
            });
          }
        }
      }
    }

    return groups.length > 0 ? groups : null;
  } catch {
    return null;
  }
}

function InteractiveQuizBlock({ rawJson }: { rawJson: string }) {
  const questions = useMemo(() => {
    try {
      const parsed: unknown = JSON.parse(rawJson);
      return Array.isArray(parsed) ? (parsed as QuizQuestion[]) : [];
    } catch {
      return [];
    }
  }, [rawJson]);

  const [answers, setAnswers] = useState<Record<number, number>>({});
  const [submitted, setSubmitted] = useState(false);

  if (questions.length === 0) return null;

  const answeredCount = Object.keys(answers).length;
  const score = questions.filter((q, idx) => answers[idx] === q.a).length;

  return (
    <div className="my-3 flex flex-col gap-3.5 rounded-xl border border-[rgba(120,157,255,0.22)] bg-[rgba(10,17,32,0.78)] p-4">
      <div className="flex items-center justify-between gap-2 border-b border-white/[0.06] pb-2.5">
        <span className="text-[13px] font-semibold text-[#e8edf8]">
          Kuis Pemahaman
        </span>
        <span className="rounded-full border border-[rgba(114,152,255,0.3)] bg-[rgba(114,152,255,0.12)] px-2.5 py-0.5 text-[10.5px] font-semibold text-[#9ec2ff]">
          {answeredCount}/{questions.length} dijawab
        </span>
      </div>

      {questions.map((item, qIdx) => (
        <div
          key={qIdx}
          className={`flex flex-col gap-2 ${
            qIdx < questions.length - 1
              ? "border-b border-white/[0.06] pb-3.5"
              : ""
          }`}
        >
          <div className="text-[12.5px] font-medium text-[#e8edf8]">
            {qIdx + 1}. <MathText text={item.q} />
          </div>

          <div className="flex flex-col gap-1.5">
            {item.o.map((option, optIdx) => {
              const isSelected = answers[qIdx] === optIdx;
              const isCorrectChoice = submitted && optIdx === item.a;
              const isWrongSelected =
                submitted && isSelected && optIdx !== item.a;

              return (
                <button
                  key={optIdx}
                  type="button"
                  disabled={submitted}
                  onClick={() =>
                    setAnswers((prev) => ({ ...prev, [qIdx]: optIdx }))
                  }
                  className={`flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-left text-[12px] transition-colors ${
                    isCorrectChoice
                      ? "border-[rgba(101,214,164,0.45)] bg-[rgba(101,214,164,0.14)] text-[#aef0d0]"
                      : isWrongSelected
                        ? "border-[rgba(255,125,141,0.45)] bg-[rgba(255,125,141,0.14)] text-[#ffb3be]"
                        : isSelected
                          ? "border-[#7298ff] bg-[rgba(71,127,245,0.22)] text-white"
                          : "border-[#25344f] bg-[#101a2e] text-[#c7d4eb] hover:enabled:border-[#3d5682] hover:enabled:bg-[#16233d]"
                  }`}
                >
                  <span
                    className={`h-3 w-3 shrink-0 rounded-full border ${
                      isSelected
                        ? "border-[#8fb2ff] bg-[#5d8df2]"
                        : "border-[#4b5f84]"
                    }`}
                  />
                  <MathText text={option} />
                </button>
              );
            })}
          </div>

          {submitted && (
            <div className="mt-1 rounded-lg border border-white/[0.06] bg-white/[0.03] px-3 py-2 text-[11.5px]">
              <div className="mb-1 flex items-center gap-1.5 font-semibold">
                {answers[qIdx] === item.a ? (
                  <span className="inline-flex items-center gap-1 text-success">
                    <CheckCircle2 size={13} /> Benar!
                  </span>
                ) : (
                  <span className="inline-flex items-center gap-1 text-danger">
                    <XCircle size={13} /> Belum tepat. Jawaban: <MathText text={item.o[item.a] ?? ""} />
                  </span>
                )}
              </div>
              {item.e && (
                <p className="m-0 text-[#9aaac6]">
                  <MathText text={item.e} />
                </p>
              )}
            </div>
          )}
        </div>
      ))}

      {submitted ? (
        <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
          <span className="text-[14px] font-bold text-success">
            Skor: {score}/{questions.length} benar
          </span>
          <button
            type="button"
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[#34425e] bg-white/[0.05] px-3 py-1.5 text-[11.5px] font-semibold text-[#dce6fa] hover:bg-white/[0.1]"
            onClick={() => {
              setAnswers({});
              setSubmitted(false);
            }}
          >
            <RotateCcw size={13} />
            Ulangi kuis
          </button>
        </div>
      ) : (
        <button
          type="button"
          disabled={answeredCount !== questions.length}
          className="cursor-pointer rounded-lg border border-[rgba(130,163,255,0.35)] bg-[#477ff5] px-3.5 py-2 text-[12px] font-semibold text-white hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
          onClick={() => setSubmitted(true)}
        >
          Periksa jawaban
        </button>
      )}
    </div>
  );
}

function OptionBubblesBlock({
  rawJson,
  onSelectOptions,
}: {
  rawJson: string;
  onSelectOptions?: (formattedAnswer: string) => void;
}) {
  const groups = parseOptionGroups(rawJson);
  const [selectedByGroup, setSelectedByGroup] = useState<Record<number, string>>({});

  if (!groups) {
    return (
      <div className="mt-2 text-[12px] italic text-text-muted">
        Preparing interactive options...
      </div>
    );
  }

  const selectedCount = Object.keys(selectedByGroup).length;

  function handleChoiceClick(groupIdx: number, choice: string) {
    if (groups && groups.length === 1 && onSelectOptions) {
      setSelectedByGroup({ [groupIdx]: choice });
      onSelectOptions(choice);
      return;
    }

    setSelectedByGroup((prev) => {
      if (prev[groupIdx] === choice) {
        const copy = { ...prev };
        delete copy[groupIdx];
        return copy;
      }
      return { ...prev, [groupIdx]: choice };
    });
  }

  function handleSendSelected() {
    if (!onSelectOptions || !groups || selectedCount === 0) return;
    const summary = groups
      .map((group, idx) => {
        const chosen = selectedByGroup[idx];
        if (!chosen) return null;
        return group.question ? `${group.question} -> ${chosen}` : chosen;
      })
      .filter(Boolean)
      .join("\n");

    if (summary) {
      onSelectOptions(summary);
    }
  }

  return (
    <div className="mt-3 flex flex-col gap-3 rounded-xl border border-[rgba(120,157,255,0.2)] bg-[rgba(10,17,32,0.72)] px-[14px] py-3">
      {groups.map((group, groupIdx) => (
        <div key={groupIdx} className="flex flex-col gap-[7px]">
          {group.question && (
            <div className="text-[12.5px] font-semibold text-text">
              {group.question}
            </div>
          )}
          <div className="flex flex-wrap gap-[7px]">
            {group.choices.map((choice) => {
              const isSelected = selectedByGroup[groupIdx] === choice;
              return (
                <button
                  key={choice}
                  type="button"
                  className={`cursor-pointer rounded-full border px-3 py-1.5 text-[12px] transition-all duration-150 ${
                    isSelected
                      ? "border-[#79aaff] bg-[#3978e8] text-white"
                      : "border-[rgba(120,157,255,0.28)] bg-[rgba(24,38,66,0.85)] text-[#cfe0ff] hover:border-[#7298ff] hover:bg-[rgba(71,127,245,0.22)] hover:text-white"
                  }`}
                  onClick={() => handleChoiceClick(groupIdx, choice)}
                >
                  {choice}
                </button>
              );
            })}
          </div>
        </div>
      ))}

      {groups.length > 1 && selectedCount > 0 && onSelectOptions && (
        <button
          type="button"
          className="inline-flex cursor-pointer items-center gap-1.5 self-start rounded-lg border border-[rgba(130,163,255,0.4)] bg-[#477ff5] px-3 py-1.5 text-[12px] font-semibold text-white hover:brightness-[1.08]"
          onClick={handleSendSelected}
        >
          <Send size={12} />
          <span>Use selected ({selectedCount})</span>
        </button>
      )}
    </div>
  );
}

function CodeBlock({
  language,
  rawCode,
  children,
}: {
  language: string;
  rawCode: string;
  children: ReactNode;
}) {
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(rawCode.replace(/\n$/, ""));
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch (error) {
      console.error("Failed to copy code:", error);
    }
  }

  return (
    <div className="markdown-code-block">
      <div className="markdown-code-header">
        <span className="markdown-code-lang">{language || "text"}</span>
        <button
          type="button"
          className="markdown-code-copy"
          onClick={() => void handleCopy()}
          aria-label={copied ? "Code copied" : "Copy code"}
        >
          {copied ? (
            <>
              <Check size={12} />
              <span>Copied</span>
            </>
          ) : (
            <>
              <Copy size={12} />
              <span>Copy</span>
            </>
          )}
        </button>
      </div>
      <pre className="markdown-code-pre">{children}</pre>
    </div>
  );
}

function InlineReferenceImage({ src, alt }: { src?: string; alt?: string }) {
  const [failed, setFailed] = useState(false);
  const [zoomed, setZoomed] = useState(false);

  const safeSrc = src ? sanitizeHref(src) : "";
  if (!safeSrc || (!safeSrc.startsWith("https://") && !safeSrc.startsWith("http://"))) {
    return null;
  }

  let domain = "web";
  try {
    domain = new URL(safeSrc).hostname.replace(/^www\./, "");
  } catch {
    // ignore
  }

  const caption = (alt || "").trim();

  if (failed) {
    return (
      <a
        href={safeSrc}
        target="_blank"
        rel="noopener noreferrer"
        className="my-2 inline-flex items-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.04] px-2.5 py-1.5 text-[11.5px] text-accent no-underline hover:bg-white/[0.08]"
      >
        <ExternalLink size={12} />
        <span>{caption || "Open reference image"}</span>
        <span className="text-[10.5px] text-text-muted">({domain})</span>
      </a>
    );
  }

  return (
    <>
      <span className="my-2.5 block w-full max-w-[440px] overflow-hidden rounded-xl border border-white/12 bg-[rgba(10,16,30,0.75)] shadow-[0_8px_24px_rgba(0,0,0,0.28)]">
        <button
          type="button"
          onClick={() => setZoomed(true)}
          className="group relative block w-full cursor-zoom-in border-none bg-black/25 p-0 text-left"
          title="Click to zoom reference image"
        >
          <img
            src={safeSrc}
            alt={caption || "Reference image"}
            loading="lazy"
            referrerPolicy="no-referrer"
            onError={() => setFailed(true)}
            className="block max-h-[260px] w-full object-contain bg-black/20"
          />
          <span className="pointer-events-none absolute top-2 right-2 grid h-7 w-7 place-items-center rounded-lg bg-black/60 text-white/85 opacity-0 backdrop-blur-sm transition-opacity group-hover:opacity-100">
            <Maximize2 size={13} />
          </span>
        </button>
        <span className="flex items-center justify-between gap-2 border-t border-white/[0.07] px-3 py-1.5 text-[11px] text-[#a9bbd9]">
          <span className="min-w-0 truncate font-medium">
            {caption || "Reference image"}
          </span>
          <a
            href={safeSrc}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex shrink-0 items-center gap-1 text-[10.5px] text-accent no-underline hover:underline"
          >
            <span>{domain}</span>
            <ExternalLink size={10} />
          </a>
        </span>
      </span>

      {zoomed && (
        <span
          className="fixed inset-0 z-[100] flex items-center justify-center bg-black/80 p-6 backdrop-blur-sm"
          onClick={() => setZoomed(false)}
        >
          <span
            className="relative flex max-h-[90vh] max-w-[90vw] flex-col overflow-hidden rounded-2xl border border-white/15 bg-[#0d1526] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <button
              type="button"
              onClick={() => setZoomed(false)}
              className="absolute top-3 right-3 z-10 grid h-8 w-8 cursor-pointer place-items-center rounded-full bg-black/65 text-white hover:bg-black/85"
              aria-label="Close image preview"
            >
              <X size={15} />
            </button>
            <img
              src={safeSrc}
              alt={caption || "Reference image"}
              referrerPolicy="no-referrer"
              className="max-h-[80vh] max-w-[86vw] object-contain bg-black/30"
            />
            <span className="flex items-center justify-between gap-3 border-t border-white/10 px-4 py-2.5 text-[12px] text-[#dce7fa]">
              <span className="truncate">{caption || "Reference image"}</span>
              <a
                href={safeSrc}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex shrink-0 items-center gap-1 text-accent no-underline hover:underline"
              >
                <span>{domain}</span>
                <ExternalLink size={11} />
              </a>
            </span>
          </span>
        </span>
      )}
    </>
  );
}

// Merender Markdown asisten secara aman tanpa raw HTML maupun tag UI eksternal yang bocor
const MarkdownMessage = memo(function MarkdownMessage({
  content,
  onSelectOptions,
}: MarkdownMessageProps) {
  const cleanContent = useMemo(() => preprocessMessageContent(content), [content]);

  return (
    <div className="markdown-body">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkMath]}
        rehypePlugins={[
          rehypeHighlight,
          [rehypeKatex, { output: "html", strict: "ignore", throwOnError: false }],
        ]}
        urlTransform={(url) => sanitizeHref(url)}
        components={{
          p({ children }) {
            return <p>{children}</p>;
          },
          li({ children }) {
            return <li>{children}</li>;
          },
          h1({ children }) {
            return <h1>{children}</h1>;
          },
          h2({ children }) {
            return <h2>{children}</h2>;
          },
          h3({ children }) {
            return <h3>{children}</h3>;
          },
          h4({ children }) {
            return <h4>{children}</h4>;
          },
          blockquote({ children }) {
            return <blockquote>{children}</blockquote>;
          },
          img({ src, alt }) {
            return <InlineReferenceImage src={src} alt={alt} />;
          },
          a({ href, children, ...props }) {
            if (href === "aera-underline://u") {
              return (
                <u className="underline decoration-current underline-offset-2">
                  {children}
                </u>
              );
            }
            const safeHref = href ? sanitizeHref(urlOrHref(href)) : "";
            if (!safeHref) {
              return <span className="markdown-unsafe-link">{children}</span>;
            }
            return (
              <a
                href={safeHref}
                target="_blank"
                rel="noopener noreferrer"
                {...props}
              >
                {children}
              </a>
            );
          },
          pre({ children }) {
            const childArray = Array.isArray(children) ? children : [children];
            const firstChild = childArray[0] as
              | { props?: { className?: string; children?: ReactNode } }
              | undefined;
            const className = firstChild?.props?.className ?? "";
            const langMatch = /language-([a-zA-Z0-9_+-]+)/.exec(className);
            const language = langMatch ? langMatch[1] : "text";
            const rawCode = extractText(firstChild?.props?.children ?? children);

            if (language === "options" || language === "aera-options") {
              return (
                <OptionBubblesBlock
                  rawJson={rawCode}
                  onSelectOptions={onSelectOptions}
                />
              );
            }

            if (language === "aera-quiz") {
              return <InteractiveQuizBlock rawJson={rawCode} />;
            }

            return (
              <CodeBlock language={language} rawCode={rawCode}>
                {children}
              </CodeBlock>
            );
          },
          code({ className, children, ...props }) {
            const isBlock =
              Boolean(className && className.includes("language-")) ||
              Boolean(className && className.includes("hljs"));
            if (isBlock) {
              return (
                <code className={className} {...props}>
                  {children}
                </code>
              );
            }
            return (
              <code className="markdown-inline-code" {...props}>
                {children}
              </code>
            );
          },
          table({ children }) {
            return (
              <div className="markdown-table-wrap">
                <table>{children}</table>
              </div>
            );
          },
        }}
      >
        {cleanContent}
      </ReactMarkdown>
    </div>
  );
});

export default MarkdownMessage;

function urlOrHref(href: string): string {
  return href;
}
