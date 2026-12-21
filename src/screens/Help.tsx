// The guides, with a search box. What they say lives in docs/help/; this only shows it.
import { useEffect, useMemo, useRef, useState } from "react";
import { Markdown } from "../components/Markdown";
import { DOCS, SECTIONS, search, type Section } from "../lib/docs";

export function Help() {
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<{ doc: string; anchor: string | null }>({ doc: DOCS[0].id, anchor: null });
  const page = useRef<HTMLElement>(null);
  const hits = useMemo(() => search(query), [query]);
  const doc = DOCS.find((d) => d.id === open.doc) ?? DOCS[0];
  const idPrefix = `help-${doc.id}`;

  useEffect(() => {
    const heading = open.anchor ? page.current?.querySelector(`[id="help-${open.doc}-${open.anchor}"]`) : null;
    if (heading) heading.scrollIntoView?.({ block: "start" });
    else if (page.current) page.current.scrollTop = 0;
  }, [open]);

  const show = (s: Section) => setOpen({ doc: s.doc, anchor: s.anchor });
  const asking = query.trim() !== "";

  return (
    <div className="help">
      <aside className="card help-side">
        <form
          className="help-search"
          role="search"
          onSubmit={(e) => {
            e.preventDefault();
            if (hits[0]) show(hits[0].section);
          }}
        >
          <input type="search" className="input" aria-label="Search help" placeholder="Search, or ask a question" value={query} onChange={(e) => setQuery(e.target.value)} />
        </form>
        {asking ? (
          <>
            <div className="sr-only" aria-live="polite">{hits.length} results</div>
            {hits.length === 0 && <p className="small muted help-none">Nothing found. Try fewer or different words.</p>}
            {hits.map(({ section, snippet }) => (
              <button key={section.id} type="button" className="help-hit" onClick={() => show(section)}>
                <span className="xs muted">{section.trail.join(" › ")}</span>
                <b>{section.title}</b>
                <span className="small muted">{snippet.map((p, i) => (p.match ? <mark key={i}>{p.text}</mark> : p.text))}</span>
              </button>
            ))}
          </>
        ) : (
          <nav aria-label="Contents">
            {SECTIONS.map((s) => (
              <button
                key={s.id}
                type="button"
                className={`help-link level-${s.level}`}
                aria-current={s.doc === open.doc && s.anchor === open.anchor ? "true" : undefined}
                onClick={() => show(s)}
              >
                {s.title}
              </button>
            ))}
          </nav>
        )}
      </aside>
      <main className="card help-page" ref={page}>
        <Markdown tokens={doc.tokens} idPrefix={idPrefix} onAnchor={(anchor) => setOpen({ doc: doc.id, anchor })} />
      </main>
    </div>
  );
}
