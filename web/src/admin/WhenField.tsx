import { createEffect, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { localInputSeconds, localInputValue, timeZone } from "../lib/time";
import { common } from "../common.stylex";

const styles = stylex.create({
  when: { borderWidth: 0, padding: 0, margin: "0 0 16px", display: "grid", gap: 8 },
  choice: { display: "flex", gap: 8, alignItems: "center", fontSize: 13 },
  hint: { fontWeight: 400 },
});

const DAY = 24 * 60 * 60 * 1000;
/** The input value for this time of day in `days` days. */
export const daysAhead = (days: number) => localInputValue(new Date(Date.now() + days * DAY));

/** The input value for a time in Unix seconds, or undefined without one. */
export const timeInput = (seconds?: number | null) =>
  seconds ? localInputValue(new Date(seconds * 1000)) : undefined;

/**
 * The chosen time in Unix seconds, or undefined when no time was chosen.
 * Throws the message to show when the time cannot be used.
 */
export function chosenSeconds(value: string | undefined) {
  if (value === undefined) return undefined;
  const at = localInputSeconds(value);
  if (at === undefined)
    throw new Error(
      "That time does not exist in your time zone, for example during a daylight-saving change. Choose another time.",
    );
  if (at <= Date.now() / 1000) throw new Error("Choose a future date and time.");
  return at;
}

/** Chooses between doing something now, or by default, and at a time in the viewer's time zone. */
export function WhenField(p: {
  /** Groups the radio buttons; unique on the page. */
  name: string;
  legend: string;
  /** The choice that needs no time, such as "Now". */
  otherwise: string;
  label: string;
  hint: string;
  /** The date input's value; undefined while no time is chosen. */
  value: string | undefined;
  /** What the date input starts at. */
  initial: string;
  disabled: boolean;
  onChange: (value: string | undefined) => void;
}) {
  let input!: HTMLInputElement;
  // A date typed halfway reads as "". Writing that back would erase what was typed.
  createEffect(
    () => p.value,
    (value) => {
      if (value && input.value !== value) input.value = value;
    },
  );
  return (
    <fieldset {...stylex.attrs(styles.when)}>
      <legend {...stylex.attrs(common.label)}>{p.legend}</legend>
      <label {...stylex.attrs(styles.choice)}>
        <input
          type="radio"
          name={p.name}
          checked={p.value === undefined}
          disabled={p.disabled}
          onChange={() => p.onChange(undefined)}
        />
        {p.otherwise}
      </label>
      <label {...stylex.attrs(styles.choice)}>
        <input
          type="radio"
          name={p.name}
          checked={p.value !== undefined}
          disabled={p.disabled}
          onChange={() => p.onChange(p.initial)}
        />
        At a specific date and time
      </label>
      <Show when={p.value !== undefined}>
        <label {...stylex.attrs(common.label)}>
          {p.label}
          <input
            ref={(element) => {
              input = element;
            }}
            type="datetime-local"
            {...stylex.attrs(common.control)}
            disabled={p.disabled}
            min={localInputValue(new Date())}
            onInput={(e) => p.onChange(e.currentTarget.value)}
          />
          <small {...stylex.attrs(common.muted, styles.hint)}>
            Your time zone: {timeZone}. {p.hint}
          </small>
        </label>
      </Show>
    </fieldset>
  );
}
