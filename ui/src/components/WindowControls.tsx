import { RiCloseFill, RiSubtractFill } from "@remixicon/react";
import { windowCommand } from "../store";

/** Minimize and close for the frameless window, drawn into the frosted title bar. */
export function WindowControls() {
  return (
    <div className="wc" role="group" aria-label="Window">
      <button className="wc-btn" aria-label="Minimize" title="Minimize" onClick={() => windowCommand("minimize")}>
        <RiSubtractFill size={16} />
      </button>
      <button className="wc-btn close" aria-label="Close" title="Close" onClick={() => windowCommand("close")}>
        <RiCloseFill size={18} />
      </button>
    </div>
  );
}
