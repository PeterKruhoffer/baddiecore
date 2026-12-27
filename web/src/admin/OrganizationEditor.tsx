import { createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Group, Member, MemberGroups, Organization, Role } from "../types";
import { api } from "../lib/api";
import { createAction, createRequest } from "../lib/resource";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { MemberGroupsEditor } from "./MemberGroupsEditor";

const styles = stylex.create({
  member: {
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    marginBottom: 8,
    overflowWrap: "anywhere",
  },
  memberName: { padding: "14px 16px" },
  memberDetail: { color: "var(--muted)", marginLeft: 8, fontWeight: 400 },
  card: { marginBottom: 18 },
  row: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit,minmax(min(190px,100%),1fr))",
    columnGap: 12,
  },
  groups: {
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    padding: 12,
    marginBottom: 14,
  },
});
const paths = (value: FormDataEntryValue | null) =>
  String(value || "")
    .split(/[\s,]+/)
    .filter(Boolean);

export function OrganizationEditor(p: {
  passwords: boolean;
  singleSignOn: boolean;
  memberGroups: MemberGroups;
  onDirty: (value: boolean) => void;
  onRefresh: () => Promise<void>;
}) {
  const request = createRequest(api.organization);
  const [search, setSearch] = createSignal("");
  const matches = (m: Member) =>
    `${m.name} ${m.id}`.toLowerCase().includes(search().trim().toLowerCase());
  const { busy, error, run } = createAction();
  const save = (org: Organization, after?: () => Promise<void>) =>
    run(async () => {
      await api.saveOrganization(org);
      await after?.();
      p.onDirty(false);
      await request.refetch();
      await p.onRefresh();
    });
  /** How a member's single sign-on stands, or undefined for a local account. */
  const signedOn = (id?: string) =>
    request.value()?.single_sign_on.find((account) => account.id === id);
  const followsProvider = (group: Group) => !!group.provider_group;
  function memberForm(member?: Member) {
    const provided = !!signedOn(member?.id);
    return (
      <form
        {...stylex.attrs(common.panel, styles.card)}
        onInput={() => p.onDirty(true)}
        onSubmit={(e) => {
          e.preventDefault();
          const form = e.currentTarget;
          const data = new FormData(form),
            org = request.value()!;
          const next: Member = {
            id: String(data.get("id")),
            name: String(data.get("name")),
            // A disabled control is not in the form's data.
            role: provided ? member!.role : (String(data.get("role")) as Role),
            paths: paths(data.get("paths")),
            groups: [
              ...data.getAll("groups").map(String),
              ...org.groups
                .filter((g) => provided && followsProvider(g) && member!.groups.includes(g.id))
                .map((g) => g.id),
            ],
          };
          const password = String(data.get("password") || "");
          void save(
            {
              ...org,
              members: [...org.members.filter((m) => m.id !== member?.id), next],
            },
            password ? () => api.setMemberPassword(next.id, password) : undefined,
          ).then((saved) => {
            if (saved && !member) form.reset();
          });
        }}
      >
        <h3>{member ? member.name : "Add member"}</h3>
        <Show when={provided}>
          <p {...stylex.attrs(common.notice)}>
            Signs in with single sign-on, which decides their name and role.{" "}
            {signedOn(member!.id)?.confirmed_at
              ? `It last confirmed them ${formatTime(signedOn(member!.id)!.confirmed_at!)}.`
              : "They have no access now, because it refused them."}
          </p>
        </Show>
        <Show when={!member && p.singleSignOn}>
          <p {...stylex.attrs(common.muted)}>
            For people without single sign-on. The others appear here once they sign in.
          </p>
        </Show>
        <div {...stylex.attrs(styles.row)}>
          <label {...stylex.attrs(common.label)}>
            {p.passwords ? "Username" : "Provider user ID"}
            <input
              {...stylex.attrs(common.control)}
              name="id"
              required
              value={member?.id || ""}
              readonly={!!member}
            />
          </label>
          <label {...stylex.attrs(common.label)}>
            Display name
            <input
              {...stylex.attrs(common.control)}
              name="name"
              required
              readonly={provided}
              value={member?.name || ""}
            />
          </label>
          <Show when={p.passwords && !provided}>
            <label {...stylex.attrs(common.label)}>
              {member ? "New password (optional)" : "Password"}
              <input
                {...stylex.attrs(common.control)}
                name="password"
                type="password"
                autocomplete="new-password"
                minlength={8}
                required={!member}
              />
            </label>
          </Show>
          <label {...stylex.attrs(common.label)}>
            Role
            <select
              {...stylex.attrs(common.control)}
              name="role"
              value={member?.role || "editor"}
              disabled={provided}
            >
              <option value="editor">Editor</option>
              <option value="reviewer">Reviewer</option>
              <option value="admin">Administrator</option>
            </select>
          </label>
        </div>
        <label {...stylex.attrs(common.label)}>
          Individual path grants, separated by commas
          <input
            {...stylex.attrs(common.control)}
            name="paths"
            placeholder="/news, /about/team"
            value={member?.paths.join(", ") || ""}
          />
          <small {...stylex.attrs(common.muted, member && styles.memberDetail)}>
            For editors, leave blank to use group access only. No grants means no drafts. Use / for
            all pages. Administrators and reviewers already have access to all pages.
          </small>
        </label>
        <Show when={request.value()?.groups.length}>
          <fieldset {...stylex.attrs(styles.groups)}>
            <legend>Groups</legend>
            <For each={request.value()?.groups}>
              {(group) => (
                <label>
                  <input
                    type="checkbox"
                    name="groups"
                    value={group.id}
                    checked={member?.groups.includes(group.id) || false}
                    disabled={provided && followsProvider(group)}
                  />{" "}
                  {group.name}{" "}
                </label>
              )}
            </For>
          </fieldset>
        </Show>
        <button {...stylex.attrs(common.button, common.primary)} disabled={busy()}>
          Save member
        </button>
        <Show when={member}>
          <button
            type="button"
            {...stylex.attrs(common.button, common.danger)}
            disabled={busy()}
            onClick={() => {
              const back = provided
                ? " They get in again at their next sign-in unless you also remove them at your sign-in provider."
                : "";
              if (confirm(`Remove ${member!.name}'s CMS access?${back}`)) {
                const org = request.value()!;
                void save({ ...org, members: org.members.filter((m) => m.id !== member!.id) });
              }
            }}
          >
            Remove member
          </button>
        </Show>
      </form>
    );
  }
  function groupForm(group?: Group) {
    return (
      <form
        {...stylex.attrs(common.panel, styles.card)}
        onInput={() => p.onDirty(true)}
        onSubmit={(e) => {
          e.preventDefault();
          const form = e.currentTarget;
          const data = new FormData(form),
            org = request.value()!;
          const next: Group = {
            id: group?.id || crypto.randomUUID(),
            name: String(data.get("name")),
            paths: paths(data.get("paths")),
            provider_group: String(
              data.get("provider_group") ?? group?.provider_group ?? "",
            ).trim(),
          };
          void save({
            ...org,
            groups: [...org.groups.filter((g) => g.id !== group?.id), next],
          }).then((saved) => {
            if (saved && !group) form.reset();
          });
        }}
      >
        <h3>{group ? group.name : "Add group"}</h3>
        <label {...stylex.attrs(common.label)}>
          Group name
          <input {...stylex.attrs(common.control)} name="name" required value={group?.name || ""} />
        </label>
        <label {...stylex.attrs(common.label)}>
          Path grants
          <input
            {...stylex.attrs(common.control)}
            name="paths"
            placeholder="/news, /about/team"
            value={group?.paths.join(", ") || ""}
          />
        </label>
        <Show when={p.singleSignOn}>
          <label {...stylex.attrs(common.label)}>
            Group at the sign-in provider (optional)
            <input
              {...stylex.attrs(common.control)}
              name="provider_group"
              value={group?.provider_group || ""}
            />
            <small {...stylex.attrs(common.muted)}>
              People in that group join this one when they sign in, and leave it with that group.
              Enter it as the provider sends it, which in Microsoft Entra ID is a group's object ID
              or an app role's value.
            </small>
          </label>
        </Show>
        <button {...stylex.attrs(common.button, common.primary)} disabled={busy()}>
          Save group
        </button>
        <Show when={group}>
          <button
            type="button"
            {...stylex.attrs(common.button, common.danger)}
            disabled={busy()}
            onClick={() => {
              if (confirm(`Remove ${group!.name} and its grants?`)) {
                const org = request.value()!;
                void save({
                  ...org,
                  groups: org.groups.filter((g) => g.id !== group!.id),
                  members: org.members.map((m) => ({
                    ...m,
                    groups: m.groups.filter((id) => id !== group!.id),
                  })),
                });
              }
            }}
          >
            Remove group
          </button>
        </Show>
      </form>
    );
  }
  return (
    <section {...stylex.attrs(common.screen)}>
      <header>
        <p {...stylex.attrs(common.eyebrow)}>Settings</p>
        <h1>Organization</h1>
        <p {...stylex.attrs(common.muted)}>
          Save one member or group at a time. Saving reloads all forms.
        </p>
      </header>
      <details {...stylex.attrs(common.notice)}>
        <summary>How roles and path grants work</summary>
        <p>
          Administrators have full access. Reviewers edit all pages and approve submissions. Editors
          can edit and submit only within their individual or group paths. A grant includes its
          descendants, and stays at that path when pages move. Use / for all paths.
        </p>
      </details>
      <Show when={p.passwords}>
        <p {...stylex.attrs(common.muted)}>
          Setting a password signs that member out everywhere. Removing a member deletes their
          password.
        </p>
      </Show>
      <Show when={error() || request.error()}>
        <ErrorAlert message={error() || String(request.error())} screen="Organization" />
        <button {...stylex.attrs(common.button)} onClick={() => void request.refetch()}>
          Reload membership
        </button>
      </Show>
      <Show when={request.value()}>
        <div inert={busy()}>
          <h2>Members</h2>
          <div {...stylex.attrs(common.filters)}>
            <input
              type="search"
              {...stylex.attrs(common.control, common.filter)}
              aria-label="Search members"
              placeholder="Search by name or user ID"
              onInput={(e) => setSearch(e.currentTarget.value)}
            />
          </div>
          <Show when={!request.value()?.members.some(matches)}>
            <p>No matching members.</p>
          </Show>
          <For each={request.value()?.members}>
            {(member) => (
              <details {...stylex.attrs(styles.member)} hidden={!matches(member)}>
                <summary {...stylex.attrs(styles.memberName)}>
                  {member.name}{" "}
                  <small {...stylex.attrs(styles.memberDetail)}>
                    {member.id} · {member.role}
                    {signedOn(member.id) &&
                      (signedOn(member.id)!.confirmed_at
                        ? " · single sign-on"
                        : " · single sign-on, no access now")}
                  </small>
                </summary>
                {memberForm(member)}
              </details>
            )}
          </For>
          {memberForm()}
          <h2>Editor groups</h2>
          <For each={request.value()?.groups}>{(group) => groupForm(group)}</For>
          {groupForm()}
        </div>
      </Show>
      <h2>Member groups on your site</h2>
      <MemberGroupsEditor value={p.memberGroups} onSaved={p.onRefresh} />
    </section>
  );
}
