import { RiCloseLine, RiDownload2Line } from "@remixicon/react";
import { useRef, useState } from "react";
import type { DashboardData, Range, View } from "../data";
import { buildExport } from "../export";
import { saveExport, type ExportResult } from "../store";

const OPTIONS: { value: View; label: string }[] = [
  { value: "cost", label: "Cost" },
  { value: "tokens", label: "Tokens" },
  { value: "limits", label: "Limits" },
];
const ALL = OPTIONS.map(({ value }) => value);

interface Props {
  data: DashboardData | null;
  range: Range;
  provider: string;
  view: View;
  exporting: boolean;
  result: ExportResult | null;
}

export function ExportButton({ data, range, provider, view, exporting, result }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [sections, setSections] = useState<View[]>(ALL);
  const [browserMessage, setBrowserMessage] = useState("");

  const download = () => {
    if (!data || !sections.length) return;
    const json = JSON.stringify(buildExport(data, range, provider, sections), null, 2) + "\n";
    if (window.ipc) {
      saveExport(json);
      return;
    }
    const url = URL.createObjectURL(new Blob([json], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `genkai-${new Date(data.generatedAt).toISOString().slice(0, 10)}.json`;
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 30_000);
    setBrowserMessage("Download started.");
  };

  return (
    <>
      <button type="button" className="icon-btn" aria-label="Export JSON" title="Export JSON" aria-haspopup="dialog"
        disabled={!data} onClick={() => { setBrowserMessage(""); dialog.current?.showModal(); }}>
        <RiDownload2Line size={18} />
      </button>
      <dialog ref={dialog} className="export-dialog" aria-labelledby="export-heading">
        <div className="export-head">
          <h2 id="export-heading">Export JSON</h2>
          <button type="button" className="icon-btn" aria-label="Close export" onClick={() => dialog.current?.close()}>
            <RiCloseLine size={18} />
          </button>
        </div>
        <div className="export-options" role="group" aria-label="Sections to export">
          {OPTIONS.map(({ value, label }) => (
            <label key={value}>
              <input type="checkbox" checked={sections.includes(value)} onChange={({ target }) =>
                setSections((current) => target.checked ? [...current, value] : current.filter((item) => item !== value))
              } />
              {label}
            </label>
          ))}
        </div>
        <div className="export-actions">
          <button type="button" onClick={() => setSections(ALL)}>Select all</button>
          <button type="button" onClick={() => setSections([view])}>Current view</button>
        </div>
        <button type="button" className="export-download" disabled={!sections.length || exporting} onClick={download}>
          {exporting ? "Saving…" : "Download JSON"}
        </button>
        <div className="export-status" role="status">
          {result ? ("error" in result ? result.error : `Saved to ${result.path}`) : browserMessage}
        </div>
      </dialog>
    </>
  );
}
