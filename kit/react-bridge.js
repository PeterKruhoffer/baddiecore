"use client";
import { useEffect } from "react";
import { startBridge } from "./bridge.js";

/** Starts the bridge. Render it once on preview pages only. */
export function BaddieBridge({ cmsOrigin }) {
  useEffect(() => startBridge({ cmsOrigin }), [cmsOrigin]);
  return null;
}
