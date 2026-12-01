// One of the learner's own files was moved or deleted. Eksigo looks for it by itself first (same name and size, in
// the folder it was in and the usual folders); when that finds nothing, the learner points to it or removes it.
// The progress is kept in Eksigo either way until the item is removed.

import { useEffect, useState } from "react";
import { AUDIO_EXTENSIONS, backend, type Item } from "../lib/backend";
import { t } from "../lib/i18n";

export function MissingFile({ item, onRemoved }: { item: Item; onRemoved: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);

  // A file found again turns the page back to normal through the "library" event.
  useEffect(() => {
    backend.findMoved().catch(() => {});
  }, [item.id]);

  const find = async () => {
    const [path] = await backend.pickFiles(t("Find the file"), AUDIO_EXTENSIONS);
    if (!path) return;
    setBusy(true);
    setError(null);
    try {
      await backend.relink(item.id, path);
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };

  const remove = async () => {
    await backend.remove(item.id);
    onRemoved();
  };

  return (
    <div className="notice notice-error" role="alert" style={{ alignItems: "flex-start", flexWrap: "wrap" }}>
      <div style={{ flexGrow: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: 4 }}>
        <span>{t("This file was moved or deleted. Your progress is saved.")}</span>
        {item.path && (
          <span className="muted" style={{ fontSize: 12, overflowWrap: "anywhere" }}>
            {t("It was at {path}", { path: item.path })}
          </span>
        )}
        {error && <span style={{ fontSize: 13 }}>{t(error)}</span>}
      </div>
      {confirming ? (
        <div style={{ display: "flex", gap: 8, alignItems: "center", flexShrink: 0 }}>
          <span style={{ fontSize: 13 }}>{t("Remove it and its progress?")}</span>
          <button type="button" className="btn btn-sm btn-danger" onClick={remove}>
            {t("Remove")}
          </button>
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => setConfirming(false)}>
            {t("Cancel")}
          </button>
        </div>
      ) : (
        <div style={{ display: "flex", gap: 8, flexShrink: 0 }}>
          <button type="button" className="btn btn-sm" disabled={busy} onClick={find}>
            {t(busy ? "Checking…" : "Find the file…")}
          </button>
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => setConfirming(true)}>
            {t("Remove from Library")}
          </button>
        </div>
      )}
    </div>
  );
}
