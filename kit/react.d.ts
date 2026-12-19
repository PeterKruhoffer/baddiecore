import type { ReactNode } from "react";
import type { Block } from "./server";

export function BaddieBlock(props: { block: Pick<Block, "id">; children?: ReactNode }): ReactNode;
export function BaddieBridge(props: { cmsOrigin: string }): null;
