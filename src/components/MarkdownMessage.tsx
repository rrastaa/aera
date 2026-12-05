import { useState, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import rehypeHighlight from "rehype-highlight";
import { Check, Copy, Send } from "lucide-react";
import "highlight.js/styles/github-dark.css";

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
      <div className="markdown-options-loading">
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
    <div className="markdown-options-container">
      {groups.map((group, groupIdx) => (
        <div key={groupIdx} className="markdown-options-group">
          {group.question && (
            <div className="markdown-options-question">{group.question}</div>
          )}
          <div className="markdown-options-chips">
            {group.choices.map((choice) => {
              const isSelected = selectedByGroup[groupIdx] === choice;
              return (
                <button
                  key={choice}
                  type="button"
                  className={`markdown-option-chip ${isSelected ? "selected" : ""}`}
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
          className="markdown-options-send"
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
        remarkPlugins={[remarkGfm]}
        rehypePlugins={[rehypeHighlight]}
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
