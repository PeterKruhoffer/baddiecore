import { createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";

const storageKey = "baddiecore.previewWidths";
const presets = [0, 768, 390];
const styles = stylex.create({
  select: { width: "auto", padding: "7px 8px" },
  input: { width: 82, padding: "7px 8px" },
});

export function PreviewWidths(p: { width: number; onChange: (width: number) => void }) {
  let initial: number[] = [];
  let unavailable = false;
  try {
    const widths = (localStorage.getItem(storageKey) ?? "").split(",").map(Number);
    initial = widths.filter((n) => Number.isInteger(n) && n >= 240 && n <= 3840);
  } catch {
    unavailable = true;
  }
  const [saved, setSaved] = createSignal(initial);
  const [temporary, setTemporary] = createSignal(unavailable);
  function remember(widths: number[]) {
    setSaved(widths);
    try {
      localStorage.setItem(storageKey, widths.join(","));
    } catch {
      setTemporary(true);
    }
  }
  return (
    <div class="preview-widths" role="group" aria-label="Preview width">
      <For each={presets}>
        {(width, index) => (
          <button
            type="button"
            {...stylex.attrs(common.button, p.width === width && common.selected)}
            aria-pressed={p.width === width ? "true" : "false"}
            onClick={() => p.onChange(width)}
          >
            {["Desktop", "Tablet", "Mobile"][index()]}
          </button>
        )}
      </For>
      <Show when={saved().length}>
        <select
          aria-label="Saved widths"
          {...stylex.attrs(common.control, styles.select)}
          value={saved().includes(p.width) ? p.width : ""}
          onChange={(e) => p.onChange(Number(e.currentTarget.value))}
        >
          <option value="">Custom</option>
          <For each={saved()}>{(width) => <option value={width}>{width} px</option>}</For>
        </select>
      </Show>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const width = Number(new FormData(e.currentTarget).get("width"));
          if (![...presets, ...saved()].includes(width)) remember([...saved(), width]);
          p.onChange(width);
          e.currentTarget.reset();
        }}
      >
        <input
          {...stylex.attrs(common.control, styles.input)}
          aria-label="Custom width in pixels"
          name="width"
          placeholder="px"
          type="number"
          min={240}
          max={3840}
          required
        />
        <button {...stylex.attrs(common.button)}>Add width</button>
        <Show when={saved().includes(p.width)}>
          <button
            type="button"
            {...stylex.attrs(common.button)}
            onClick={() => {
              remember(saved().filter((n) => n !== p.width));
              p.onChange(0);
            }}
          >
            Forget width
          </button>
        </Show>
      </form>
      <Show when={temporary()}>
        <small>Widths available for this session only.</small>
      </Show>
    </div>
  );
}
