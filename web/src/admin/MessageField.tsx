import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";

const styles = stylex.create({ input: { minHeight: 64 } });

/** What the reviewer reads beside the submission, in the dialogs that submit. */
export function MessageField(p: {
  value: string;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <label {...stylex.attrs(common.label)}>
      Message to the reviewer (optional)
      <textarea
        {...stylex.attrs(common.control, common.textarea, styles.input)}
        placeholder="Such as what is new, or what to check"
        value={p.value}
        disabled={p.disabled}
        onInput={(e) => p.onChange(e.currentTarget.value)}
      />
    </label>
  );
}
