import { createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { MemberGroup, MemberGroups } from "../types";
import { api } from "../lib/api";
import { createAction } from "../lib/resource";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";

const styles = stylex.create({
  row: {
    display: "grid",
    gridTemplateColumns: "minmax(0, 1fr) auto",
    alignItems: "end",
    gap: 10,
    padding: "10px 0",
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  label: { margin: 0 },
  id: { fontSize: 12, color: "var(--muted)" },
});

/** The ID that a site sends for a group, made from its name once and kept when that changes. */
function idFor(name: string, taken: string[]) {
  const letters = name
    .toLowerCase()
    .replace(/æ/g, "ae")
    .replace(/ø/g, "oe")
    .replace(/å/g, "aa")
    .normalize("NFD")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 50);
  const base = letters || "group";
  let id = base;
  for (let n = 2; taken.includes(id); n++) id = `${base}-${n}`;
  return id;
}

/** The groups of members that pages and components can be for. */
export function MemberGroupsEditor(p: { value: MemberGroups; onSaved: () => Promise<void> }) {
  const action = createAction();
  const [name, setName] = createSignal("");
  const save = (groups: MemberGroup[]) =>
    action.run(async () => {
      await api.saveMemberGroups({ revision: p.value.revision, groups });
      await p.onSaved();
    });
  const rename = (id: string, name: string) =>
    save(p.value.groups.map((group) => (group.id === id ? { ...group, name } : group)));
  return (
    <section {...stylex.attrs(common.panel)} aria-label="Member groups">
      <p {...stylex.attrs(common.muted)}>
        Kinds of members on your site, such as students. Editors choose which of them can read a
        page or see a component. Your site signs members in and tells Baddiecore which groups each
        one is in, by the ID below.
      </p>
      <Show when={action.error()}>
        <ErrorAlert message={action.error()} screen="Organization" />
      </Show>
      <div inert={action.busy()}>
        <For each={p.value.groups}>
          {(group) => (
            <div {...stylex.attrs(styles.row)}>
              <label {...stylex.attrs(common.label, styles.label)}>
                <span>
                  Name <code {...stylex.attrs(styles.id)}>{group.id}</code>
                </span>
                <input
                  {...stylex.attrs(common.control)}
                  value={group.name}
                  onChange={(e) => {
                    const input = e.currentTarget;
                    void rename(group.id, input.value).then((saved) => {
                      if (!saved) input.value = group.name;
                    });
                  }}
                />
              </label>
              <button
                type="button"
                {...stylex.attrs(common.button, common.danger)}
                aria-label={`Remove ${group.name}`}
                onClick={() => {
                  if (confirm(`Remove ${group.name}? Members keep their sign-in on your site.`))
                    void save(p.value.groups.filter((other) => other.id !== group.id));
                }}
              >
                Remove
              </button>
            </div>
          )}
        </For>
        <form
          {...stylex.attrs(styles.row)}
          onSubmit={(e) => {
            e.preventDefault();
            const id = idFor(
              name(),
              p.value.groups.map((group) => group.id),
            );
            void save([...p.value.groups, { id, name: name() }]).then((saved) => {
              if (saved) setName("");
            });
          }}
        >
          <label {...stylex.attrs(common.label, styles.label)}>
            New member group
            <input
              {...stylex.attrs(common.control)}
              required
              maxlength={80}
              placeholder="Public employees"
              value={name()}
              onInput={(e) => setName(e.currentTarget.value)}
            />
          </label>
          <button {...stylex.attrs(common.button, common.primary)}>Add group</button>
        </form>
      </div>
    </section>
  );
}
