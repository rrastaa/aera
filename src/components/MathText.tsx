import { memo, useMemo } from "react";
import ReactMarkdown from "react-markdown";
import remarkMath from "remark-math";
import rehypeKatex from "rehype-katex";
import "katex/dist/katex.min.css";
import { normalizeMathMarkdown } from "../services/mathFormatting";

interface MathTextProps {
  text: string;
  className?: string;
}

const MathText = memo(function MathText({ text, className }: MathTextProps) {
  const normalized = useMemo(() => normalizeMathMarkdown(text), [text]);
  return (
    <span className={className}>
      <ReactMarkdown
        remarkPlugins={[remarkMath]}
        rehypePlugins={[
          [rehypeKatex, { output: "html", strict: "ignore", throwOnError: false }],
        ]}
        components={{
          p: ({ children }) => <span className="inline">{children}</span>,
        }}
      >
        {normalized}
      </ReactMarkdown>
    </span>
  );
});

export default MathText;
