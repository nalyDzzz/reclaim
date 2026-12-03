/** Whether every word of the search appears in the text. */
export function matches(query: string, ...texts: string[]): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const haystack = texts.join(" ").toLowerCase();
  return words.every((w) => haystack.includes(w));
}

export function GroupHeading({ label, note }: { label: string; note?: string }) {
  return (
    <div className="mb-1 px-3 py-1.5">
      <h2 className="text-[12px] font-semibold tracking-[0.1em] text-ink-3 uppercase">{label}</h2>
      {note && <p className="mt-1 text-[12px] text-ink-3">{note}</p>}
    </div>
  );
}
