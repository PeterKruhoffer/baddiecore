// Tables in a rich text editor: their nodes, their keys and the tools that change them. A table has
// even rows of cells with paragraphs and lists, and stands at the top of the text. kit/tables.js is
// this file without its types.
import { type Editor, Extension, mergeAttributes, Node } from "@tiptap/core";
import { type Command, type EditorState, TextSelection } from "@tiptap/pm/state";
import {
  addColumnAfter,
  addColumnBefore,
  addRowAfter,
  addRowBefore,
  CellSelection,
  columnIsHeader,
  deleteColumn,
  deleteRow,
  deleteTable,
  goToNextCell,
  isInTable,
  selectedRect,
  tableEditing,
  TableMap,
  toggleHeader,
} from "@tiptap/pm/tables";

const roles: Record<string, string> = {
  table: "table",
  tableRow: "row",
  tableCell: "cell",
  tableHeader: "header_cell",
};
// The table package reads these of every cell. No cell is ever merged.
const single = () => ({ default: 1, parseHTML: () => 1, renderHTML: () => ({}) });

/**
 * What an editor needs for tables, in place of the document of StarterKit. `lists` says whether the
 * text may hold lists, and `onTools` goes to the buttons.
 */
export const tableExtensions = ({
  lists,
  attributes = {},
  onTools,
}: {
  lists: string[];
  /** Attributes for the elements, where `box` is around the table. */
  attributes?: Partial<
    Record<"box" | "table" | "striped" | "row" | "cell" | "header", Record<string, unknown>>
  >;
  onTools: () => void;
}) => {
  const content = `(${["paragraph", ...lists].join(" | ")})+`;
  const spans = () => ({ colspan: single(), rowspan: single() });
  return [
    Node.create({ name: "doc", topNode: true, content: "(block | table)+" }),
    Node.create({
      name: "table",
      content: "tableRow+",
      isolating: true,
      extendNodeSchema: ({ name }) => (roles[name] ? { tableRole: roles[name] } : {}),
      addAttributes: () => ({
        striped: {
          default: false,
          parseHTML: (table) => table.hasAttribute("data-striped"),
          renderHTML: ({ striped }) =>
            striped ? { ...attributes.striped, "data-striped": "" } : {},
        },
      }),
      parseHTML: () => [{ tag: "table" }],
      // The same box as on the page, where a wide table scrolls sideways.
      renderHTML: ({ HTMLAttributes }) => [
        "div",
        attributes.box ?? { style: "overflow-x: auto" },
        ["table", mergeAttributes(attributes.table ?? {}, HTMLAttributes), ["tbody", 0]],
      ],
      addProseMirrorPlugins: () => [tableEditing()],
    }),
    Node.create({
      name: "tableRow",
      content: "(tableCell | tableHeader)+",
      parseHTML: () => [{ tag: "tr" }],
      renderHTML: () => ["tr", attributes.row ?? {}, 0],
    }),
    Node.create({
      name: "tableCell",
      content,
      isolating: true,
      addAttributes: spans,
      parseHTML: () => [{ tag: "td" }],
      renderHTML: () => ["td", attributes.cell ?? {}, 0],
    }),
    Node.create({
      name: "tableHeader",
      content,
      isolating: true,
      addAttributes: spans,
      parseHTML: () => [{ tag: "th" }],
      renderHTML: () => ["th", attributes.header ?? {}, 0],
    }),
    Extension.create({
      name: "tableKeys",
      // Before the keys of lists and line breaks.
      priority: 1000,
      addKeyboardShortcuts() {
        const { editor } = this;
        const inTable = (run: () => unknown) => () => isInTable(editor.state) && (run(), true);
        const use = (id: string) =>
          inTable(() => {
            const tool = tableTools(editor).find((tool) => tool.id === id);
            if (tool && !tool.disabled) tool.run();
          });
        const clear = () => {
          const { selection } = editor.state;
          if (!(selection instanceof CellSelection)) return false;
          const { width, height } = TableMap.get(selection.$anchorCell.node(-1));
          let cells = 0;
          selection.forEachCell(() => cells++);
          return cells === width * height && deleteTable(editor.state, editor.view.dispatch);
        };
        /** Leaves a table at the edge of the text, which has no line there to go to yet. */
        const leave = (direction: "up" | "down") => () => {
          const { state, view } = editor;
          const { $head, empty } = state.selection;
          if (!empty || !isInTable(state) || !view.endOfTextblock(direction)) return false;
          const { top, bottom, map } = selectedRect(state);
          const down = direction === "down";
          // The table is at depth 1, so its cells are at 3.
          const inside = $head.depth - 3;
          const isAtEdge = down
            ? bottom === map.height && $head.end() + inside === $head.end(3)
            : top === 0 && $head.start() - inside === $head.start(3);
          if (!isAtEdge || $head.index(0) !== (down ? state.doc.childCount - 1 : 0)) return false;
          const at = down ? $head.after(1) : $head.before(1);
          const tr = state.tr.insert(at, state.schema.nodes.paragraph.create());
          view.dispatch(tr.setSelection(TextSelection.create(tr.doc, at + 1)).scrollIntoView());
          return true;
        };
        return {
          ArrowUp: leave("up"),
          ArrowDown: leave("down"),
          Tab: inTable(() => {
            if (!goToNextCell(1)(editor.state, editor.view.dispatch)) {
              addRowAfter(editor.state, editor.view.dispatch);
              goToNextCell(1)(editor.state, editor.view.dispatch);
            }
          }),
          // From the first cell, the key leaves the text.
          "Shift-Tab": () => goToNextCell(-1)(editor.state, editor.view.dispatch),
          "Mod-Enter": use("row_below"),
          "Mod-Shift-Enter": use("column_right"),
          "Mod-Shift-Backspace": use("delete_row"),
          Backspace: clear,
          Delete: clear,
          "Alt-F10": () => (onTools(), true),
        };
      },
    }),
  ];
};

/** Whether Shift+Tab has a cell to go to. */
export const isInFirstCell = (state: EditorState) => isInTable(state) && !goToNextCell(-1)(state);

export const canInsertTable = (editor: Editor) => !isInTable(editor.state);

/** Adds a table with a header row after the block that holds the cursor, or in place of an empty one. */
export function insertTable(editor: Editor) {
  const { state, view } = editor;
  const { $to } = state.selection;
  const row = (type: string) => ({
    type: "tableRow",
    content: Array.from({ length: 3 }, () => ({ type, content: [{ type: "paragraph" }] })),
  });
  const table = state.schema.nodeFromJSON({
    type: "table",
    content: [row("tableHeader"), row("tableCell"), row("tableCell")],
  });
  const at = $to.depth ? $to.after(1) : $to.pos;
  const isEmpty = $to.depth === 1 && !$to.parent.content.size;
  const from = isEmpty ? $to.before(1) : at;
  const { tr } = state;
  tr.replaceWith(from, at, table);
  view.dispatch(tr.setSelection(TextSelection.near(tr.doc.resolve(from + 1))).scrollIntoView());
  view.focus();
}

export interface TableTool {
  id: string;
  label: string;
  /** Whether it is on, for one that turns something on and off. */
  pressed?: boolean;
  disabled?: boolean;
  keys?: string;
  run: () => void;
}

/** What can be done to the table that holds the cursor, or nothing when it is in none. */
export function tableTools(editor: Editor): TableTool[] {
  const { state } = editor;
  if (!isInTable(state)) return [];
  const { map, table, tableStart, top, left, right, bottom } = selectedRect(state);
  const headerRow = Array.from(
    { length: map.width },
    (_, x) => table.nodeAt(map.map[x])?.type.name,
  ).every((name) => name === "tableHeader");
  const headerColumn = columnIsHeader(map, table, 0);
  const run = (command: Command) => () => {
    command(state, editor.view.dispatch);
    editor.view.focus();
  };
  /** Changes the rows or columns, and goes to the cell at `x` and `y`, or the last one before it. */
  const change = (command: Command, y: number, x: number) => () => {
    command(state, (tr) => {
      const map = TableMap.get(tr.doc.nodeAt(tableStart - 1)!);
      const at = map.map[Math.min(y, map.height - 1) * map.width + Math.min(x, map.width - 1)];
      const cell = TextSelection.near(tr.doc.resolve(tableStart + at + 1));
      editor.view.dispatch(tr.setSelection(cell).scrollIntoView());
    });
    editor.view.focus();
  };
  return [
    { id: "header_row", label: "Header row", pressed: headerRow, run: run(toggleHeader("row")) },
    {
      id: "header_column",
      label: "Header column",
      pressed: headerColumn,
      run: run(toggleHeader("column")),
    },
    {
      id: "striped",
      label: "Striped rows",
      pressed: table.attrs.striped,
      run: run((state, dispatch) => {
        dispatch?.(state.tr.setNodeAttribute(tableStart - 1, "striped", !table.attrs.striped));
        return true;
      }),
    },
    // The first row and column are the ones that can be headers.
    {
      id: "row_above",
      label: "Row above",
      disabled: headerRow && top === 0,
      run: change(addRowBefore, top, left),
    },
    {
      id: "row_below",
      label: "Row below",
      keys: "Ctrl+Enter or ⌘+Enter",
      run: change(addRowAfter, bottom, left),
    },
    {
      id: "column_left",
      label: "Column left",
      disabled: headerColumn && left === 0,
      run: change(addColumnBefore, top, left),
    },
    {
      id: "column_right",
      label: "Column right",
      keys: "Ctrl+Shift+Enter or ⌘+Shift+Enter",
      run: change(addColumnAfter, top, right),
    },
    {
      id: "delete_row",
      label: "Delete row",
      keys: "Ctrl+Shift+Backspace or ⌘+Shift+Backspace",
      disabled: bottom - top === map.height,
      run: change(deleteRow, top, left),
    },
    {
      id: "delete_column",
      label: "Delete column",
      disabled: right - left === map.width,
      run: change(deleteColumn, top, left),
    },
    { id: "delete_table", label: "Delete table", run: run(deleteTable) },
  ];
}
