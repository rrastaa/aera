export type InlineFormatKind = "bold" | "italic" | "underline" | "strike" | "code";

const FORMAT_MARKERS: Record<
  InlineFormatKind,
  { prefix: string; suffix: string; placeholder: string }
> = {
  bold: { prefix: "**", suffix: "**", placeholder: "bold" },
  italic: { prefix: "*", suffix: "*", placeholder: "italic" },
  underline: { prefix: "<u>", suffix: "</u>", placeholder: "underlined" },
  strike: { prefix: "~~", suffix: "~~", placeholder: "strikethrough" },
  code: { prefix: "`", suffix: "`", placeholder: "code" },
};

/**
 * Applies or toggles inline Markdown / underline formatting around the current selection
 * in a `<textarea>` and restores focus + selection smoothly.
 */
export function applyInlineFormat(
  textarea: HTMLTextAreaElement | null,
  value: string,
  setValue: (next: string) => void,
  kind: InlineFormatKind,
): void {
  const { prefix, suffix, placeholder } = FORMAT_MARKERS[kind];
  const start = textarea?.selectionStart ?? value.length;
  const end = textarea?.selectionEnd ?? value.length;
  const selected = value.slice(start, end);

  // Toggle off if selection is already wrapped by the exact markers
  const before = value.slice(Math.max(0, start - prefix.length), start);
  const after = value.slice(end, end + suffix.length);
  if (selected.length > 0 && before === prefix && after === suffix) {
    const nextValue =
      value.slice(0, start - prefix.length) +
      selected +
      value.slice(end + suffix.length);
    setValue(nextValue);
    window.requestAnimationFrame(() => {
      if (!textarea) return;
      textarea.focus();
      textarea.setSelectionRange(start - prefix.length, end - prefix.length);
    });
    return;
  }

  const inner = selected || placeholder;
  const nextValue =
    value.slice(0, start) + prefix + inner + suffix + value.slice(end);
  setValue(nextValue);

  window.requestAnimationFrame(() => {
    if (!textarea) return;
    textarea.focus();
    const selStart = start + prefix.length;
    const selEnd = selStart + inner.length;
    textarea.setSelectionRange(selStart, selEnd);
  });
}

/**
 * Handles Cmd/Ctrl + B (Bold), I (Italic), U (Underline), Shift+S (Strikethrough), E (Code).
 * Returns true if the event was handled.
 */
export function handleFormatShortcut(
  event: React.KeyboardEvent<HTMLTextAreaElement>,
  textarea: HTMLTextAreaElement | null,
  value: string,
  setValue: (next: string) => void,
): boolean {
  if (!(event.metaKey || event.ctrlKey) || event.altKey) return false;
  const key = event.key.toLowerCase();

  let kind: InlineFormatKind | null = null;
  if (key === "b" && !event.shiftKey) kind = "bold";
  else if (key === "i" && !event.shiftKey) kind = "italic";
  else if (key === "u" && !event.shiftKey) kind = "underline";
  else if (key === "e" && !event.shiftKey) kind = "code";
  else if (key === "s" && event.shiftKey) kind = "strike";

  if (!kind) return false;
  event.preventDefault();
  applyInlineFormat(textarea, value, setValue, kind);
  return true;
}
