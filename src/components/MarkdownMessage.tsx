import { useState, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import rehypeHighlight from "rehype-highlight";
import rehypeKatex from "rehype-katex";
import { Check, Copy, Send } from "lucide-react";
import "highlight.js/styles/github-dark.css";
import "katex/dist/katex.min.css";

interface MarkdownMessageProps {
  content: string;
  onSelectOptions?: (formattedAnswer: string) => void;
}

interface OptionGroup {
  question?: string;
  choices: string[];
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

// Merender Markdown asisten secara aman tanpa raw HTML
export default function MarkdownMessage({
  content,
  onSelectOptions,
}: MarkdownMessageProps) {
  return (
    <div className="markdown-body">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkMath]}
        rehypePlugins={[rehypeHighlight, [rehypeKatex, { output: "html" }]]}
        urlTransform={(url) => sanitizeHref(url)}
        components={{
          a({ href, children, ...props }) {
            const safeHref = href ? sanitizeHref(href) : "";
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

            return (
              <CodeBlock language={language} rawCode={rawCode}>
                {children}
              </CodeBlock>
            );
          },
          code({ className, children, ...props }) {
            const isBlock = Boolean(className && className.includes("language-")) ||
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
        {content}
      </ReactMarkdown>
    </div>
  );
}
