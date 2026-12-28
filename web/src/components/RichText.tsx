import { For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { JSONContent } from "@tiptap/core";
import * as stylex from "@stylexjs/stylex";
import type { RichTextConfig } from "../types";
import { richTextDocument, safeHref, safeSrc } from "../lib/richtext";

export const richTextStyles = stylex.create({
  content: { lineHeight: 1.65, overflowWrap: "anywhere", fontWeight: 400 },
  paragraph: { margin: "0 0 var(--paragraph-gap, 12px)", whiteSpace: "pre-wrap" },
  heading: { lineHeight: 1.25, margin: "18px 0 10px" },
  quote: {
    borderLeftWidth: 3,
    borderLeftStyle: "solid",
    borderLeftColor: "#94a3b8",
    paddingLeft: 16,
    margin: "12px 0",
  },
  icon: {
    width: "1em",
    height: "1em",
    objectFit: "contain",
    verticalAlign: "-0.15em",
    marginInline: 2,
  },
  link: { color: "inherit", textDecoration: "underline" },
  table: { margin: "12px 0", overflowX: "auto" },
  grid: { width: "100%", borderCollapse: "collapse" },
  striped: { "--stripe": "color-mix(in srgb, currentColor 5%, transparent)" },
  // Counts only rows with other cells than headers, so stripes stay where they are when a header
  // row is in the same part of the table, as in the editor.
  row: {
    backgroundColor: { default: null, ":nth-child(even of :has(> td))": "var(--stripe)" },
  },
  cell: {
    "--paragraph-gap": "4px",
    minWidth: 72,
    padding: "7px 12px 3px",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "color-mix(in srgb, currentColor 28%, transparent)",
    textAlign: "left",
    verticalAlign: "top",
    // Columns stay as wide as their longest word, and a phone scrolls the table sideways.
    overflowWrap: "normal",
  },
  header: { fontWeight: 700, backgroundColor: "color-mix(in srgb, currentColor 7%, transparent)" },
});

export function RichText(p: { value: string; config?: RichTextConfig; inline?: boolean }) {
  return <RichTextNode node={richTextDocument(p.value)} config={p.config} inline={p.inline} />;
}

export function RichTextNode(p: {
  node: JSONContent;
  config?: RichTextConfig;
  inline?: boolean;
  depth?: number;
}): JSX.Element {
  const children = () => (
    <For each={p.node.content}>
      {(node) => (
        <RichTextNode node={node} config={p.config} inline={p.inline} depth={(p.depth ?? 0) + 1} />
      )}
    </For>
  );
  if ((p.depth ?? 0) > 20) return null;
  const marked = (value: JSX.Element): JSX.Element => {
    for (const mark of p.node.marks ?? []) {
      const previous = value;
      switch (mark.type) {
        case "bold":
          value = <strong>{previous}</strong>;
          break;
        case "italic":
          value = <em>{previous}</em>;
          break;
        case "underline":
          value = <u>{previous}</u>;
          break;
        case "strike":
          value = <s>{previous}</s>;
          break;
        case "link": {
          const href = safeHref(mark.attrs?.href);
          if (href)
            value = (
              <a
                {...stylex.attrs(richTextStyles.link)}
                href={href}
                {...(mark.attrs?.new_tab === true && { target: "_blank", rel: "noopener" })}
              >
                {previous}
              </a>
            );
          break;
        }
      }
    }
    return value;
  };
  switch (p.node.type) {
    case "doc":
      return children();
    case "text":
      return marked(p.node.text ?? "");
    case "hardBreak":
      return <br />;
    case "icon": {
      const icon = untrack(() => p.config?.icons?.find((icon) => icon.id === p.node.attrs?.id));
      const src = safeSrc(icon?.src);
      return icon && src
        ? marked(<img {...stylex.attrs(richTextStyles.icon)} src={src} alt={icon.label} />)
        : null;
    }
    default:
      if (p.inline) return <span>{children()} </span>;
      switch (p.node.type) {
        case "paragraph":
          return <p {...stylex.attrs(richTextStyles.paragraph)}>{children()}</p>;
        case "heading":
          return p.node.attrs?.level === 3 ? (
            <h3 {...stylex.attrs(richTextStyles.heading)}>{children()}</h3>
          ) : (
            <h2 {...stylex.attrs(richTextStyles.heading)}>{children()}</h2>
          );
        case "bulletList":
          return <ul>{children()}</ul>;
        case "orderedList":
          return (
            <ol start={p.node.attrs?.start ?? 1} type={p.node.attrs?.type ?? undefined}>
              {children()}
            </ol>
          );
        case "listItem":
          return <li>{children()}</li>;
        case "table":
          return <Table node={p.node} config={p.config} depth={p.depth ?? 0} />;
        case "blockquote":
          return <blockquote {...stylex.attrs(richTextStyles.quote)}>{children()}</blockquote>;
        default:
          return null;
      }
  }
}

function Table(p: { node: JSONContent; config?: RichTextConfig; depth: number }) {
  const isHead = (row?: JSONContent) =>
    !!row?.content?.every((cell) => cell.type === "tableHeader");
  const all = () => p.node.content ?? [];
  const striped = () => p.node.attrs?.striped === true;
  const head = () => (isHead(all()[0]) ? all().slice(0, 1) : []);
  const rows = (rows: JSONContent[]) => (
    <For each={rows}>
      {(row) => (
        <tr {...stylex.attrs(richTextStyles.row)}>
          <For each={row.content}>
            {(cell) => {
              const content = () => (
                <For each={cell.content}>
                  {(node) => <RichTextNode node={node} config={p.config} depth={p.depth + 3} />}
                </For>
              );
              return cell.type === "tableHeader" ? (
                <th
                  {...stylex.attrs(richTextStyles.cell, richTextStyles.header)}
                  scope={isHead(row) ? "col" : "row"}
                >
                  {content()}
                </th>
              ) : (
                <td {...stylex.attrs(richTextStyles.cell)}>{content()}</td>
              );
            }}
          </For>
        </tr>
      )}
    </For>
  );
  return (
    // The keyboard scrolls what has the focus.
    <div {...stylex.attrs(richTextStyles.table)} tabindex="0">
      <table {...stylex.attrs(richTextStyles.grid, striped() && richTextStyles.striped)}>
        <Show when={head().length}>
          <thead>{rows(head())}</thead>
        </Show>
        <tbody>{rows(all().slice(head().length))}</tbody>
      </table>
    </div>
  );
}
