import { createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";

const storageKey = "baddiecore.previewWidths";
const presets = [0, 768, 390];
const styles = stylex.create({
  widths: {
    // Zoomed in to 200%, a window is short, and the page needs that room more.
    display: {
      default: "flex",
      "@media (max-width: 1050px) and (max-height: 600px)": "none",
    },
    alignItems: "center",
    justifyContent: "flex-end",
    gap: 6,
    flexShrink: 0,
    marginLeft: { default: "auto", "@media (max-width: 1050px)": 0 },
    // Always on its own row in a narrow window, so the row above can't push it there.
    width: { default: null, "@media (max-width: 1050px)": "100%" },
    flexWrap: { default: null, "@media (max-width: 1050px)": "wrap" },
  },
  // A window without room for them keeps the three standard widths.
  custom: {
    display: { default: "flex", "@media (min-width: 1051px) and (max-width: 1320px)": "none" },
    alignItems: "center",
    gap: 6,
  },
  select: { width: "auto", padding: "7px 8px" },
  input: { width: 82, padding: "7px 8px" },
});

export function PreviewWidths(p: {
  width: number;
  /** The look of its buttons in the bar that they are in. */
  button?: stylex.StyleXStyles;
  onChange: (width: number) => void;
}) {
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
    <div {...stylex.attrs(styles.widths)} role="group" aria-label="Preview width">
      <For each={presets}>
        {(width, index) => (
          <button
            type="button"
            {...stylex.attrs(common.button, p.button, p.width === width && common.selected)}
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
        {...stylex.attrs(styles.custom)}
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
        <button {...stylex.attrs(common.button, p.button)}>Add width</button>
        <Show when={saved().includes(p.width)}>
          <button
            type="button"
            {...stylex.attrs(common.button, p.button)}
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
