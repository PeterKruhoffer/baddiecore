"use client";
// React adapter for Next.js (Pages and App Router) and TanStack Start.
// Plain createElement, so it needs no JSX transform.
import { createElement, useEffect } from "react";
import { startBridge } from "./bridge.js";

/** Wraps one rendered block so the editor can select it. */
export function BaddieBlock({ block, children }) {
  return createElement("div", { "data-baddie-block": block.id }, children);
}

/** Starts the bridge. Render it once on preview pages only. */
export function BaddieBridge({ cmsOrigin }) {
  useEffect(() => startBridge({ cmsOrigin }), [cmsOrigin]);
  return null;
}
