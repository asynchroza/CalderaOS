import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useViewActive } from "../lib/view";
import { useStore } from "../store";

export function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <button type="button" className="switch" role="switch" aria-checked={checked} aria-label={label} disabled={disabled} onClick={() => onChange(!checked)} />
  );
}

export function Segmented<T extends string | number>({ label, options, value, onChange }: {
  label: string;
  options: readonly (readonly [T, string])[];
  value: T;
  onChange: (v: T) => void;
}) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map(([v, text]) => (
        <button type="button" key={v} aria-pressed={v === value} onClick={() => onChange(v)}>{text}</button>
      ))}
    </div>
  );
}

export function ControlRow({ label, value, unit, onStep, nested, disabled }: {
  label: string;
  value: number;
  unit: string;
  onStep: (direction: 1 | -1) => void;
  nested?: boolean;
  disabled?: boolean;
}) {
  return (
    <div className={nested ? "ctl nested" : "ctl"} role="group" aria-label={label}>
      <span className="lbl">{label}</span>
      <span className="val"><span className="num">{value}</span><span className="unit">{unit}</span></span>
      <button type="button" aria-label={`Lower ${label}`} disabled={disabled} onClick={() => onStep(-1)}>−</button>
      <button type="button" aria-label={`Raise ${label}`} disabled={disabled} onClick={() => onStep(1)}>+</button>
    </div>
  );
}

/** Extra explanation behind a "?", shown on hover, focus or tap. */
export function Tooltip({ label, children }: { label: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  return (
    <span className="tip" onMouseEnter={() => setOpen(true)} onMouseLeave={() => setOpen(false)}>
      <button
        type="button"
        className="btn-icon on-s2"
        aria-label={label}
        aria-expanded={open}
        aria-describedby={open ? id : undefined}
        onClick={() => setOpen(true)}
        onFocus={() => setOpen(true)}
        onBlur={() => setOpen(false)}
        onKeyDown={(e) => e.key === "Escape" && setOpen(false)}
      >
        ?
      </button>
      {open && <span role="tooltip" id={id} className="tip-panel">{children}</span>}
    </span>
  );
}

/** A text field that reports its value when left or on Enter, not on every key. */
export function CommitInput({ value, onCommit, ...rest }: { value: string; onCommit: (v: string) => void } & Omit<React.InputHTMLAttributes<HTMLInputElement>, "value" | "onChange">) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => {
    if (draft !== value) onCommit(draft);
  };
  return (
    <input
      {...rest}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
      }}
    />
  );
}

/** Grams typed by hand, with − and + in steps of 10, kept inside min..max. */
export function GramStepper({ value, min, max, onChange, label }: { value: number; min: number; max: number; onChange: (v: number) => void; label: string }) {
  const clamp = (v: number) => Math.max(min, Math.min(max, Math.round(v)));
  const [draft, setDraft] = useState(String(value));
  useEffect(() => setDraft(String(value)), [value]);
  const commit = () => {
    const typed = Number(draft);
    if (draft.trim() && Number.isFinite(typed)) {
      onChange(clamp(typed));
      setDraft(String(clamp(typed)));
    } else setDraft(String(value));
  };
  return (
    <div className="batch">
      <button type="button" aria-label="Smaller batch" onClick={() => onChange(clamp(value - 10))}>−</button>
      <input
        inputMode="numeric"
        aria-label={label}
        value={draft}
        onChange={(e) => setDraft(e.target.value.replace(/[^\d]/g, ""))}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && commit()}
      />
      <span className="small muted" style={{ paddingRight: 4 }}>g</span>
      <button type="button" aria-label="Larger batch" onClick={() => onChange(clamp(value + 10))}>+</button>
    </div>
  );
}

/** A floating sheet beside the element that opened it, kept inside the window. */
export function Popover({ anchor, side, width = 380, onClose, label, children }: {
  anchor: HTMLElement;
  side: "below" | "left";
  width?: number;
  onClose: () => void;
  label: string;
  children: ReactNode;
}) {
  const sheet = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ top: 0, left: 0 });

  useLayoutEffect(() => {
    const place = () => {
      const a = anchor.getBoundingClientRect();
      const height = sheet.current?.offsetHeight ?? 0;
      const top = side === "below" ? a.bottom + 8 : a.top;
      const left = side === "below" ? a.right - width : a.left - width - 12;
      setAt({
        top: Math.max(12, Math.min(top, window.innerHeight - height - 12)),
        left: Math.max(12, Math.min(left, window.innerWidth - width - 12)),
      });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [anchor, side, width]);

  useEffect(() => {
    sheet.current?.focus();
    const outside = (e: PointerEvent) => {
      const target = e.target as Node;
      if (!sheet.current?.contains(target) && !anchor.contains(target)) onClose();
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
        anchor.focus();
      }
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, [anchor, onClose]);

  return (
    <div ref={sheet} className="sheet" role="dialog" aria-label={label} tabIndex={-1} style={{ ...at, width }}>
      {children}
    </div>
  );
}

interface DialogProps {
  title: string;
  onClose: () => void;
  children: ReactNode;
  /** A question that must be answered: Esc or a click outside it says no. */
  alert?: boolean;
}

/** Put away while its tab is hidden: a modal left open there would block the whole app unseen. */
export function Dialog(props: DialogProps) {
  return useViewActive() ? <Modal {...props} /> : null;
}

function Modal({ title, onClose, children, alert }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    if (d && !d.open) d.showModal?.();
  }, []);
  return (
    <dialog
      ref={ref}
      role={alert ? "alertdialog" : undefined}
      aria-label={title}
      onCancel={(e) => { e.preventDefault(); onClose(); }}
      // Kept from whatever the dialog opened over, which would close along with it.
      onKeyDown={(e) => {
        if (!alert || e.key !== "Escape") return;
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }}
      onClick={(e) => {
        const box = e.currentTarget.getBoundingClientRect();
        const outside = e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom;
        if (alert && e.target === e.currentTarget && outside) onClose();
      }}
    >
      <h2 className="h3" style={{ marginBottom: 12 }}>{title}</h2>
      {children}
    </dialog>
  );
}

export function Confirm({ title, message, confirm, onConfirm, onCancel, cancel = "Cancel" }: {
  title: string;
  message: string;
  confirm: string;
  cancel?: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <Dialog title={title} onClose={onCancel}>
      <p className="muted" style={{ marginTop: 0 }}>{message}</p>
      <div className="row" style={{ justifyContent: "flex-end" }}>
        <button type="button" className="btn-ghost" onClick={onCancel}>{cancel}</button>
        <button type="button" className="btn on-s2" style={{ color: "var(--danger)" }} onClick={onConfirm}>{confirm}</button>
      </div>
    </Dialog>
  );
}

export function Toasts() {
  const toasts = useStore((s) => s.toasts);
  const dismiss = useStore((s) => s.dismiss);
  return (
    <div className="toasts">
      <div role="status" aria-live="polite">
        {toasts.filter((t) => !t.danger).map((t) => (
          <div key={t.id} className="toast">{t.text}</div>
        ))}
      </div>
      <div role="alert" aria-live="assertive">
        {toasts.filter((t) => t.danger).map((t) => (
          <div key={t.id} className="toast danger">
            {t.text}
            <button type="button" aria-label="Dismiss" onClick={() => dismiss(t.id)}>×</button>
          </div>
        ))}
      </div>
    </div>
  );
}
