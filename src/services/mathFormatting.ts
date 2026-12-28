// Normalisasi ekspresi matematika LaTeX dari output AI agar selalu dirender rapi oleh remark-math + rehype-katex.
// Menangani:
// 1. Delimiter LaTeX standar `\[ ... \]` (display) dan `\( ... \)` (inline)
// 2. Fallback bracket polos `[ \frac{...} ]` pada baris mandiri yang berisi perintah LaTeX
// 3. Single-line `$$ ... $$` pada baris mandiri agar menjadi blok display math (`katex-display`)
// 4. Karakter `%` tak ter-escape di dalam rumus (mis. `100% = 25%`) yang di KaTeX dianggap komentar
// 5. Melindungi fenced code block (``` / ~~~) dan inline code (`...`) agar tidak tersentuh

const LATEX_COMMAND_RE =
  /\\(?:frac|dfrac|tfrac|cfrac|sqrt|times|div|cdot|pm|mp|sum|prod|int|iint|iiint|oint|lim|log|ln|exp|sin|cos|tan|cot|sec|csc|arcsin|arccos|arctan|leq|le|geq|ge|neq|ne|approx|equiv|sim|simeq|cong|propto|infty|partial|nabla|forall|exists|in|notin|subset|subseteq|supset|supseteq|cup|cap|setminus|emptyset|varnothing|alpha|beta|gamma|delta|epsilon|varepsilon|zeta|eta|theta|vartheta|iota|kappa|lambda|mu|nu|xi|pi|varpi|rho|varrho|sigma|varsigma|tau|upsilon|phi|varphi|chi|psi|omega|Gamma|Delta|Theta|Lambda|Xi|Pi|Sigma|Upsilon|Phi|Psi|Omega|text|textrm|textbf|textit|mathrm|mathbf|mathit|mathbb|mathcal|mathfrak|mathsf|mathtt|operatorname|left|right|big|Big|bigg|Bigg|begin|end|binom|dbinom|tbinom|choose|vec|hat|bar|tilde|dot|ddot|overline|underline|overbrace|underbrace|boxed|cancel|bcancel|xcancel|rightarrow|leftarrow|leftrightarrow|Rightarrow|Leftarrow|Leftrightarrow|implies|iff|to|mapsto|quad|qquad|dots|cdots|ldots|vdots|ddots)\b/;

/**
 * Meng-escape `%` yang belum di-escape di dalam ekspresi matematika KaTeX,
 * karena `%` di LaTeX memulai komentar sampai akhir baris (memotong `= 25%`, dll.).
 */
function sanitizeMathBody(expr: string): string {
  return expr.replace(/(\\*)(%)/g, (_match, slashes: string, pct: string) => {
    // Jika jumlah backslash genap (0, 2, ...), maka `%` belum di-escape.
    return slashes.length % 2 === 0 ? `${slashes}\\%` : `${slashes}${pct}`;
  });
}

function formatDisplayMath(inner: string): string {
  const cleaned = sanitizeMathBody(inner.trim());
  if (!cleaned) return "";
  return `\n$$\n${cleaned}\n$$\n`;
}

function formatInlineMath(inner: string): string {
  const cleaned = sanitizeMathBody(inner.trim());
  if (!cleaned) return "";
  return "$" + cleaned + "$";
}

function normalizeMathSegment(segment: string): string {
  if (!segment) return segment;

  // Lindungi `inline code` agar contoh LaTeX di dalam backtick tidak diubah
  const inlineCodes: string[] = [];
  let out = segment.replace(/(`+)([^\n`]|(?<!`)\1(?!`))+?\1/g, (match) => {
    const idx = inlineCodes.length;
    inlineCodes.push(match);
    return `\uE002MCODE${idx}\uE003`;
  });

  // 1. Konversi display math `\[ ... \]` -> blok `$$\n...\n$$`
  out = out.replace(/\\\[([\s\S]*?)\\\]/g, (_m, inner: string) =>
    formatDisplayMath(inner),
  );

  // 2. Konversi inline math `\( ... \)` -> `$...$`
  out = out.replace(/\\\(([\s\S]*?)\\\)/g, (_m, inner: string) =>
    formatInlineMath(inner),
  );

  // 3. Rescue bracket polos `[ ... ]` pada baris tunggal yang jelas berisi perintah LaTeX
  //    (mis. `[ \frac{20.000}{80.000} \times 100% = 25% ]`)
  out = out.replace(
    /^[ \t]*\[([^\n]+)\][ \t]*$/gm,
    (full, inner: string) => {
      if (!LATEX_COMMAND_RE.test(inner)) {
        return full;
      }
      return formatDisplayMath(inner);
    },
  );

  // 4. Rescue bracket polos multi-baris `[\n...\n]` tanpa baris kosong yang jelas berisi perintah LaTeX
  out = out.replace(
    /^[ \t]*\[[ \t]*\n((?:[^\n]*\n)+?)[ \t]*\][ \t]*$/gm,
    (full, inner: string) => {
      if (/\n\s*\n/.test(inner) || !LATEX_COMMAND_RE.test(inner)) {
        return full;
      }
      return formatDisplayMath(inner);
    },
  );

  // 5. Normalisasi `$$ ... $$` yang sudah ada (escape `%` & pastikan baris mandiri jadi display block)
  out = out.replace(
    /^[ \t]*\$\$([^\n$]+?)\$\$[ \t]*$/gm,
    (_m, inner: string) => formatDisplayMath(inner),
  );
  out = out.replace(
    /\$\$([\s\S]*?)\$\$/g,
    (_m, inner: string) => `$$${sanitizeMathBody(inner)}$$`,
  );

  // 6. Sanitasi inline `$ ... $` yang sudah ada (escape `%` di dalam math, hindari `$$` & `\$`)
  out = out.replace(
    /(?<!\\)\$(?!\$)([^$\n]+?)(?<!\\)\$(?!\$)/g,
    (full, inner: string) => {
      if (!inner.includes("%")) return full;
      return "$" + sanitizeMathBody(inner) + "$";
    },
  );

  // Rapikan baris kosong berlebih akibat pembungkusan blok display math
  out = out.replace(/\n{3,}/g, "\n\n");

  // Kembalikan inline code yang dilindungi
  out = out.replace(
    /\uE002MCODE(\d+)\uE003/g,
    (_, idx: string) => inlineCodes[Number(idx)] ?? "",
  );

  return out;
}

/**
 * Menormalkan seluruh ekspresi matematika pada teks Markdown sambil melindungi
 * fenced code block (``` atau ~~~) dan inline code.
 */
export function normalizeMathMarkdown(raw: string): string {
  if (!raw) return "";
  // Pisahkan fenced code block agar kode asli tidak pernah dimodifikasi
  const parts = raw.split(/(```[\s\S]*?(?:```|$)|~~~[\s\S]*?(?:~~~|$))/g);
  return parts
    .map((part, idx) => (idx % 2 === 1 ? part : normalizeMathSegment(part)))
    .join("");
}
