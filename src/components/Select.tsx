import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

export type Option = { value: string; label: string };

type Props = {
  value: string;
  options: Option[];
  onChange: (value: string) => void;
  /** Accessible name; the visible value is announced by the combobox itself. */
  label: string;
  disabled?: boolean;
  style?: React.CSSProperties;
};

type Pos = { left: number; minWidth: number; top?: number; bottom?: number; maxHeight: number; origin: string };

const ROW = 34;
const EXIT_MS = 140;

/**
 * Select-only combobox (WAI-ARIA APG). Focus stays on the trigger; the active option is
 * exposed through aria-activedescendant. The list is portalled to <body> so it is never
 * clipped by, or re-anchored inside, an animated ancestor.
 */
export function Select({ value, options, onChange, label, disabled, style }: Props) {
  const id = useId();
  const btn = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const exitTimer = useRef<number>();
  const typed = useRef({ text: "", at: 0 });
  const [open, setOpen] = useState(false);
  const [mounted, setMounted] = useState(false); // stays true while the exit animation plays
  const [active, setActive] = useState(0);
  const [pos, setPos] = useState<Pos | null>(null);
  const selected = options.findIndex((o) => o.value === value);

  const openList = () => {
    if (disabled || !btn.current) return;
    const r = btn.current.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    const want = Math.min(280, options.length * ROW + 8);
    const flip = below < want && above > below;
    window.clearTimeout(exitTimer.current);
    setPos({
      left: r.left,
      minWidth: r.width,
      ...(flip ? { bottom: window.innerHeight - r.top + 6 } : { top: r.bottom + 6 }),
      maxHeight: Math.max(120, Math.min(280, flip ? above : below)),
      origin: flip ? "bottom left" : "top left",
    });
    setActive(selected >= 0 ? selected : 0);
    setMounted(true);
    setOpen(true);
  };

  const close = useCallback((refocus = true) => {
    setOpen(false);
    if (refocus) btn.current?.focus();
    window.clearTimeout(exitTimer.current);
    exitTimer.current = window.setTimeout(() => setMounted(false), EXIT_MS);
  }, []);

  const choose = (i: number) => {
    const o = options[i];
    if (o) onChange(o.value);
    close();
  };

  // Dismiss on outside press, resize, or scrolling anything other than the list itself.
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!btn.current?.contains(t) && !list.current?.contains(t)) close(false);
    };
    const scroll = (e: Event) => { if (!list.current?.contains(e.target as Node)) close(false); };
    const away = () => close(false);
    document.addEventListener("mousedown", down);
    window.addEventListener("scroll", scroll, true);
    window.addEventListener("resize", away);
    window.addEventListener("blur", away);
    return () => {
      document.removeEventListener("mousedown", down);
      window.removeEventListener("scroll", scroll, true);
      window.removeEventListener("resize", away);
      window.removeEventListener("blur", away);
    };
  }, [open, close]);

  useEffect(() => { return () => window.clearTimeout(exitTimer.current); }, []);

  useEffect(() => {
    if (open) (list.current?.children[active] as HTMLElement | undefined)?.scrollIntoView({ block: "nearest" });
  }, [active, open, mounted]);

  const typeahead = (ch: string) => {
    const now = Date.now();
    typed.current.text = now - typed.current.at > 600 ? ch : typed.current.text + ch;
    typed.current.at = now;
    const q = typed.current.text.toLowerCase();
    const from = q.length === 1 ? active + 1 : active; // repeating one letter cycles matches
    for (let n = 0; n < options.length; n++) {
      const i = (from + n) % options.length;
      if (options[i].label.toLowerCase().startsWith(q)) { setActive(i); return; }
    }
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (disabled) return;
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) { e.preventDefault(); openList(); }
      return;
    }
    switch (e.key) {
      case "ArrowDown": e.preventDefault(); setActive((a) => Math.min(options.length - 1, a + 1)); break;
      case "ArrowUp": e.preventDefault(); setActive((a) => Math.max(0, a - 1)); break;
      case "Home": e.preventDefault(); setActive(0); break;
      case "End": e.preventDefault(); setActive(options.length - 1); break;
      case "Enter": case " ": e.preventDefault(); choose(active); break;
      case "Escape": e.preventDefault(); close(); break;
      case "Tab": close(false); break;
      default:
        if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) typeahead(e.key);
    }
  };

  return (
    <>
      <button
        ref={btn}
        type="button"
        role="combobox"
        className={`input select ${open ? "open" : ""}`}
        style={style}
        disabled={disabled}
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={id}
        aria-activedescendant={open ? `${id}-${active}` : undefined}
        onClick={() => (open ? close() : openList())}
        onKeyDown={onKey}
      >
        <span className="select-value">{options[selected]?.label ?? ""}</span>
        <svg className="chev" width="12" height="8" viewBox="0 0 12 8" aria-hidden>
          <path d="M1 1.5l5 5 5-5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {mounted && pos && createPortal(
        <ul
          ref={list}
          id={id}
          role="listbox"
          aria-label={label}
          className={`popover ${open ? "in" : "out"}`}
          style={{ left: pos.left, minWidth: pos.minWidth, top: pos.top, bottom: pos.bottom, maxHeight: pos.maxHeight, transformOrigin: pos.origin }}
        >
          {options.map((o, i) => (
            <li
              key={o.value}
              id={`${id}-${i}`}
              role="option"
              aria-selected={i === selected}
              className={`${i === active ? "active" : ""} ${i === selected ? "selected" : ""}`}
              onMouseEnter={() => setActive(i)}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => choose(i)}
            >
              <span>{o.label}</span>
              {i === selected && (
                <svg className="tick" width="14" height="14" viewBox="0 0 14 14" aria-hidden>
                  <path d="M2.5 7.5l3 3 6-7" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
                </svg>
              )}
            </li>
          ))}
        </ul>,
        // A modal dialog sits above the body, so its menus must live inside it.
        btn.current?.closest("dialog") ?? document.body,
      )}
    </>
  );
}
