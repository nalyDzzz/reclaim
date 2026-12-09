import { Fragment, useMemo, useRef, useState, type ReactNode } from "react";
import { CalendarClock, ChevronDown, CircleCheck, Cog, FileText, Folder, KeyRound, ListTree, Shield, TriangleAlert } from "lucide-react";
import { api, errorMessage, type Leftover } from "../../lib/api";
import { formatBytes, plural } from "../../lib/format";
import { useApp } from "../../state/app";
import { Dialog } from "../../components/Dialog";
import { Badge, Button, Checkbox, cx, Spinner } from "../../components/ui";

type Step =
  | { kind: "review" }
  | { kind: "removing"; permanent: boolean }
  | { kind: "restartingExplorer" }
  | ({ kind: "done"; failures: Failure[] } & Totals)
  | { kind: "error"; message: string };

/**
 * `tooBig`: only the Recycle Bin refused it, so deleting permanently works.
 * `heldByShell`: only File Explorer holds it, so restarting Explorer frees it.
 */
type Failure = { item: Leftover; error: string; tooBig: boolean; heldByShell: boolean };
type Totals = { removed: number; recycledBytes: number; deletedBytes: number };

/** What a later pass does about a failure: try again, delete permanently, or restart File Explorer first. */
type Remedy = "again" | "permanent" | "explorer";
const remedyFor = (f: Failure): Remedy => (f.tooBig ? "permanent" : f.heldByShell ? "explorer" : "again");

const NO_TOTALS: Totals = { removed: 0, recycledBytes: 0, deletedBytes: 0 };

/**
 * Reviewing and removing what uninstalled apps left behind: choose, remove,
 * then retry or delete permanently whatever Windows refused.
 */
export function LeftoverCleanup({
  title,
  leftovers,
  owners,
  lead,
  subject,
  many = false,
  onClose,
}: {
  title: ReactNode;
  leftovers: Leftover[];
  /** Which app each leftover came from, when they're from more than one. */
  owners?: string[];
  /** Said before the rest, like how the uninstalls went. */
  lead?: ReactNode;
  /** Who left the leftovers: an app's name, or "They". */
  subject: string;
  /** `subject` is more than one app. */
  many?: boolean;
  /** `removed` is true once anything was removed. */
  onClose: (removed: boolean) => void;
}) {
  const { addReclaimed, toast, system } = useApp();
  const [step, setStep] = useState<Step>({ kind: "review" });
  const [selected, setSelected] = useState<Set<number>>(
    () => new Set(leftovers.flatMap((l, i) => (l.confidence === "high" ? [i] : []))),
  );
  const removed = useRef(false);

  /** On a later pass, `before` carries the earlier totals and `kept` the failures this pass leaves alone. */
  const removeItems = async (items: Leftover[], { permanent = false, before = NO_TOTALS, kept = [] as Failure[] } = {}) => {
    setStep({ kind: "removing", permanent });
    try {
      const results = await api.removeLeftovers(items, permanent);
      removed.current = true;
      const failures = items.flatMap((item, i) => {
        const result = results[i];
        if (result?.ok) return [];
        const error = result?.error ?? "Unknown error";
        return [{ item, error, tooBig: result?.tooBigForRecycleBin ?? false, heldByShell: result?.heldByShell ?? false }];
      });
      const freed = items
        .filter((item, i) => results[i]?.ok && (item.kind === "folder" || item.kind === "file"))
        .reduce((sum, item) => sum + item.sizeBytes, 0);
      if (permanent) addReclaimed(freed);
      setStep({
        kind: "done",
        failures: [...kept, ...failures],
        removed: before.removed + items.length - failures.length,
        recycledBytes: before.recycledBytes + (permanent ? 0 : freed),
        deletedBytes: before.deletedBytes + (permanent ? freed : 0),
      });
    } catch (e) {
      setStep({ kind: "error", message: errorMessage(e) });
    }
  };

  /** Retries the failures that `remedy` fixes, leaving the rest listed. */
  const retry = async (remedy: Remedy) => {
    if (step.kind !== "done") return;
    const again = step.failures.filter((f) => remedyFor(f) === remedy);
    const kept = step.failures.filter((f) => remedyFor(f) !== remedy);
    if (remedy === "explorer") {
      setStep({ kind: "restartingExplorer" });
      try {
        await api.releaseFromShell(again.map((f) => f.item.path));
      } catch (e) {
        toast("Couldn't restart File Explorer", { detail: errorMessage(e), tone: "danger" });
        return setStep(step);
      }
    }
    removeItems(
      again.map((f) => f.item),
      { permanent: remedy === "permanent", before: step, kept },
    );
  };

  const close = () => onClose(removed.current);
  const busy = step.kind === "removing" || step.kind === "restartingExplorer";

  if (step.kind === "review") {
    return (
      <LeftoverReview
        title={title}
        leftovers={leftovers}
        owners={owners}
        lead={lead}
        subject={subject}
        many={many}
        selected={selected}
        setSelected={setSelected}
        onSkip={close}
        onRemove={() => removeItems(leftovers.filter((_, i) => selected.has(i)))}
      />
    );
  }

  return (
    <Dialog title={title} onClose={busy ? undefined : close} footer={<Footer step={step} onClose={close} onRetry={retry} />}>
      {step.kind === "removing" && (
        <Progress
          label={step.permanent ? "Deleting permanently" : "Removing leftovers"}
          detail={
            (step.permanent
              ? "These skip the Recycle Bin."
              : "Files go to the Recycle Bin. Registry entries, services, and tasks are backed up before they're removed.") +
            (system?.elevated ? "" : " If Windows asks for permission, approve it so Reclaim can clear protected places like Program Files.")
          }
        />
      )}
      {step.kind === "restartingExplorer" && (
        <Progress label="Restarting File Explorer" detail="Your taskbar and File Explorer windows disappear for a moment, then come back." />
      )}
      {step.kind === "done" && <DoneSummary step={step} onEmptyBin={() => toast("Open Cleanup and select Recycle Bin to free this space")} />}
      {step.kind === "error" && <ErrorMessage message={step.message} />}
    </Dialog>
  );
}

function Footer({ step, onClose, onRetry }: { step: Step; onClose: () => void; onRetry: (remedy: Remedy) => void }) {
  if (step.kind !== "done" && step.kind !== "error") return null;
  // The apps are gone from the list now, so this is the last chance to clear what's left.
  const failures = step.kind === "done" ? step.failures : [];
  const needs = (remedy: Remedy) => failures.some((f) => remedyFor(f) === remedy);
  const tooBigBytes = failures.filter((f) => f.tooBig).reduce((sum, f) => sum + f.item.sizeBytes, 0);
  return (
    <>
      {needs("again") && <Button onClick={() => onRetry("again")}>Try again</Button>}
      {needs("explorer") && <Button onClick={() => onRetry("explorer")}>Restart File Explorer and try again</Button>}
      {needs("permanent") && (
        <Button variant="danger" onClick={() => onRetry("permanent")}>
          {tooBigBytes > 0 ? `Delete ${formatBytes(tooBigBytes)} permanently` : "Delete permanently"}
        </Button>
      )}
      <Button variant="primary" onClick={onClose} data-autofocus>
        Done
      </Button>
    </>
  );
}

export function Progress({ label, detail }: { label: string; detail: string }) {
  return (
    <div className="flex items-start gap-3 py-1">
      <Spinner className="mt-0.5 size-4 text-uv-300" />
      <div>
        <div className="font-medium text-ink">{label}</div>
        <div className="mt-1">{detail}</div>
      </div>
    </div>
  );
}

export function ErrorMessage({ message }: { message: string }) {
  return (
    <div className="flex gap-3">
      <TriangleAlert className="mt-0.5 size-4 shrink-0 text-danger" />
      <p className="break-words">{message}</p>
    </div>
  );
}

function DoneSummary({ step, onEmptyBin }: { step: Extract<Step, { kind: "done" }>; onEmptyBin: () => void }) {
  const { removed, failures } = step;
  return (
    <div className="flex flex-col gap-3">
      {removed > 0 ? (
        <div className="flex items-start gap-3">
          <CircleCheck className="mt-0.5 size-4 shrink-0 text-good" />
          <div>
            <div className="font-medium text-ink">Removed {plural(removed, "leftover")}</div>
            <div className="mt-1">
              Registry entries, services, and tasks were backed up before removal.
              {step.recycledBytes > 0 && (
                <>
                  {" "}
                  Files went to the Recycle Bin, so their <span className="num text-ink-2">{formatBytes(step.recycledBytes)}</span> is freed once
                  you{" "}
                  <button className="text-uv-300 hover:underline" onClick={onEmptyBin}>
                    empty it
                  </button>
                  .
                </>
              )}
              {step.deletedBytes > 0 && (
                <>
                  {" "}
                  <span className="num text-ink-2">{formatBytes(step.deletedBytes)}</span> was deleted permanently and is already free.
                </>
              )}
            </div>
          </div>
        </div>
      ) : (
        <div className="flex items-start gap-3">
          <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warn" />
          <div className="font-medium text-ink">Nothing was removed</div>
        </div>
      )}
      {failures.length > 0 && (
        <div className="rounded-lg border border-line bg-backdrop/50 p-3">
          <div className="mb-2 flex items-center gap-2 font-medium text-ink">
            <TriangleAlert className="size-3.5 text-warn" />
            {plural(failures.length, "item")} couldn't be removed
          </div>
          {failures.some((f) => f.tooBig) && (
            <p className="mb-2 text-[12px] text-ink-3">
              The Recycle Bin can't take some of these. Deleting them permanently frees the space now, but they can't be restored.
            </p>
          )}
          {failures.some((f) => f.heldByShell) && (
            <p className="mb-2 text-[12px] text-ink-3">
              File Explorer keeps an app's right-click extension loaded until it restarts. Restarting it closes File Explorer windows for a
              moment; the taskbar comes right back.
            </p>
          )}
          <ul className="flex flex-col gap-1.5">
            {failures.map(({ item, error }) => (
              <li key={item.kind + item.path + (item.valueName ?? "")} className="text-[12px]">
                <div className="flex gap-3">
                  <span className="num min-w-0 flex-1 truncate text-ink-2" title={item.path}>
                    {describe(item)}
                  </span>
                  {item.sizeBytes > 0 && <span className="num shrink-0 text-ink-2">{formatBytes(item.sizeBytes)}</span>}
                </div>
                <div className="text-ink-3">{error}</div>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

function describe(item: Leftover) {
  return item.label ?? (item.valueName ? `${item.path} → ${item.valueName}` : item.path);
}

const KIND_ICON: Record<Leftover["kind"], ReactNode> = {
  folder: <Folder />,
  file: <FileText />,
  registryKey: <ListTree />,
  registryValue: <KeyRound />,
  service: <Cog />,
  scheduledTask: <CalendarClock />,
  firewallRule: <Shield />,
};

const KIND_GROUP: Record<Leftover["kind"], number> = {
  folder: 0,
  file: 0,
  registryKey: 1,
  registryValue: 1,
  service: 2,
  scheduledTask: 2,
  firewallRule: 2,
};

/** Items sharing an app, reason, and confidence show as one row once there are this many, like an app's 100 file types. */
const BUNDLE_AT = 4;

type Row = { type: "item"; i: number } | { type: "bundle"; key: string; ids: number[] };

function rowsOf(ids: number[], leftovers: Leftover[], owners?: string[]): Row[] {
  const keyOf = (i: number) => `${owners?.[i] ?? ""}|${leftovers[i].confidence}|${leftovers[i].reason}`;
  const byKey = new Map<string, number[]>();
  ids.forEach((i) => byKey.set(keyOf(i), [...(byKey.get(keyOf(i)) ?? []), i]));
  const rows: Row[] = [];
  const placed = new Set<string>();
  for (const i of ids) {
    const key = keyOf(i);
    const same = byKey.get(key) ?? [];
    if (same.length < BUNDLE_AT) rows.push({ type: "item", i });
    else if (!placed.has(key)) {
      placed.add(key);
      rows.push({ type: "bundle", key, ids: same });
    }
  }
  return rows;
}

const ROW = "grid cursor-default grid-cols-[16px_16px_minmax(0,1fr)_auto] items-start gap-3 border-b border-line/60 px-3 py-2.5 last:border-b-0";

/** The app a leftover came from, before its reason, when there's more than one app. */
function Owner({ name }: { name?: string }) {
  if (!name) return null;
  return (
    <>
      <span className="max-w-[40%] truncate text-ink-2">{name}</span>
      <span aria-hidden>·</span>
    </>
  );
}

function ItemRow({
  leftover: l,
  owner,
  selected,
  nested,
  onToggle,
}: {
  leftover: Leftover;
  owner?: string;
  selected: boolean;
  nested: boolean;
  onToggle: (on: boolean) => void;
}) {
  const conf = CONFIDENCE[l.confidence];
  return (
    <li
      onClick={() => onToggle(!selected)}
      className={cx(ROW, nested && "pl-10", selected ? "bg-uv-600/8" : cx(nested && "bg-backdrop/30", "hover:bg-white/3"))}
    >
      <Checkbox label={describe(l)} checked={selected} onChange={onToggle} className="mt-0.5" />
      <span className="mt-0.5 text-ink-3 [&_svg]:size-4">{KIND_ICON[l.kind]}</span>
      <div className="min-w-0">
        <div className="num truncate text-[12px] text-ink" title={l.path}>
          {l.label ?? l.path}
          {!l.label && l.valueName && <span className="text-uv-300"> → {l.valueName}</span>}
        </div>
        {!nested && (
          <div className="mt-0.5 flex min-w-0 items-center gap-2 text-[12px] text-ink-3">
            <Badge tone={conf.tone}>{conf.label}</Badge>
            <Owner name={owner} />
            <span className="truncate">{l.reason}</span>
          </div>
        )}
      </div>
      <span className="num pt-0.5 text-[12px] text-ink-2">{l.sizeBytes > 0 ? formatBytes(l.sizeBytes) : ""}</span>
    </li>
  );
}

function BundleRow({
  leftovers,
  owner,
  selectedCount,
  expanded,
  onToggle,
  onExpand,
}: {
  leftovers: Leftover[];
  owner?: string;
  selectedCount: number;
  expanded: boolean;
  onToggle: (on: boolean) => void;
  onExpand: () => void;
}) {
  const [first] = leftovers;
  const conf = CONFIDENCE[first.confidence];
  const all = selectedCount === leftovers.length;
  const bytes = leftovers.reduce((sum, l) => sum + l.sizeBytes, 0);
  return (
    <li onClick={() => onToggle(!all)} className={cx(ROW, selectedCount > 0 ? "bg-uv-600/8" : "hover:bg-white/3")}>
      <Checkbox label={first.reason} checked={all} indeterminate={!all && selectedCount > 0} onChange={onToggle} className="mt-0.5" />
      <span className="mt-0.5 text-ink-3 [&_svg]:size-4">{KIND_ICON[first.kind]}</span>
      <div className="min-w-0">
        <div className="truncate text-[12px] text-ink">{first.reason}</div>
        <div className="mt-0.5 flex min-w-0 items-center gap-2 text-[12px] text-ink-3">
          <Badge tone={conf.tone}>{conf.label}</Badge>
          <Owner name={owner} />
          <span className="num shrink-0">{leftovers.length} entries</span>
          <button
            type="button"
            aria-expanded={expanded}
            onClick={(e) => {
              e.stopPropagation();
              onExpand();
            }}
            className="inline-flex shrink-0 items-center gap-0.5 text-uv-300 hover:underline"
          >
            {expanded ? "Hide" : "Show"}
            <ChevronDown className={cx("size-3 transition-transform", expanded && "rotate-180")} />
          </button>
        </div>
      </div>
      <span className="num pt-0.5 text-[12px] text-ink-2">{bytes > 0 ? formatBytes(bytes) : ""}</span>
    </li>
  );
}

const CONFIDENCE: Record<Leftover["confidence"], { label: string; tone: "good" | "uv" | "neutral" }> = {
  high: { label: "Certain", tone: "good" },
  medium: { label: "Likely", tone: "uv" },
  low: { label: "Possible", tone: "neutral" },
};

function LeftoverReview({
  title,
  leftovers,
  owners,
  lead,
  subject,
  many,
  selected,
  setSelected,
  onSkip,
  onRemove,
}: {
  title: ReactNode;
  leftovers: Leftover[];
  owners?: string[];
  lead?: ReactNode;
  subject: string;
  many: boolean;
  selected: Set<number>;
  setSelected: (s: Set<number>) => void;
  onSkip: () => void;
  onRemove: () => void;
}) {
  const groups = useMemo(() => {
    const groups = [
      { label: "Files and folders", ids: [] as number[] },
      { label: "Registry", ids: [] as number[] },
      { label: "Services, tasks, and firewall rules", ids: [] as number[] },
    ];
    leftovers.forEach((l, i) => groups[KIND_GROUP[l.kind]].ids.push(i));
    return groups.filter((g) => g.ids.length > 0).map((g) => ({ ...g, rows: rowsOf(g.ids, leftovers, owners) }));
  }, [leftovers, owners]);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());

  const selectedBytes = leftovers.reduce((sum, l, i) => sum + (selected.has(i) ? l.sizeBytes : 0), 0);
  const setMany = (ids: number[], on: boolean) => {
    const next = new Set(selected);
    ids.forEach((i) => (on ? next.add(i) : next.delete(i)));
    setSelected(next);
  };
  const itemRow = (i: number, nested = false) => (
    <ItemRow
      key={i}
      leftover={leftovers[i]}
      owner={owners?.[i]}
      selected={selected.has(i)}
      nested={nested}
      onToggle={(on) => setMany([i], on)}
    />
  );

  if (leftovers.length === 0) {
    return (
      <Dialog
        title={title}
        onClose={onSkip}
        footer={
          <Button variant="primary" onClick={onSkip} data-autofocus>
            Done
          </Button>
        }
      >
        <div className="flex items-start gap-3">
          <CircleCheck className="mt-0.5 size-4 shrink-0 text-good" />
          <p>
            {lead}
            {lead && " "}No leftovers found. {subject} cleaned up after {many ? "themselves" : "itself"}.
          </p>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      title={title}
      onClose={onSkip}
      width={720}
      footer={
        <>
          <span className="mr-auto text-[12.5px] text-ink-3">
            {plural(selected.size, "item")} selected
            {selectedBytes > 0 && <span className="num"> · {formatBytes(selectedBytes)}</span>}
          </span>
          <Button variant="ghost" onClick={onSkip}>
            Keep everything
          </Button>
          <Button variant="danger" disabled={selected.size === 0} onClick={onRemove}>
            Remove selected
          </Button>
        </>
      }
    >
      <p className="mb-4">
        {lead}
        {lead && " "}
        {subject} left {plural(leftovers.length, "item")} behind. Items marked <Badge tone="good">Certain</Badge> are selected for you;
        review the rest before adding them.
      </p>
      <div className="flex flex-col gap-4">
        {groups.map((g) => {
          const all = g.ids.every((i) => selected.has(i));
          const some = g.ids.some((i) => selected.has(i));
          return (
            <section key={g.label} className="overflow-hidden rounded-lg border border-line">
              <header className="flex items-center gap-3 border-b border-line bg-backdrop/40 px-3 py-2">
                <Checkbox
                  label={`Select all ${g.label.toLowerCase()}`}
                  checked={all}
                  indeterminate={!all && some}
                  onChange={(on) => setMany(g.ids, on)}
                />
                <span className="text-[12px] font-semibold text-ink">{g.label}</span>
                <span className="num text-[11px] text-ink-3">{g.ids.length}</span>
              </header>
              <ul>
                {g.rows.map((row) => {
                  if (row.type === "item") return itemRow(row.i);
                  const key = `${g.label}|${row.key}`;
                  const open = expanded.has(key);
                  return (
                    <Fragment key={key}>
                      <BundleRow
                        leftovers={row.ids.map((i) => leftovers[i])}
                        owner={owners?.[row.ids[0]]}
                        selectedCount={row.ids.filter((i) => selected.has(i)).length}
                        expanded={open}
                        onToggle={(on) => setMany(row.ids, on)}
                        onExpand={() => {
                          const next = new Set(expanded);
                          if (open) next.delete(key);
                          else next.add(key);
                          setExpanded(next);
                        }}
                      />
                      {open && row.ids.map((i) => itemRow(i, true))}
                    </Fragment>
                  );
                })}
              </ul>
            </section>
          );
        })}
      </div>
    </Dialog>
  );
}
