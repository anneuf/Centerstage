// Typed access to the editor schema's node and mark types (the schema always defines them).
import type { MarkType, NodeType, Schema } from "@tiptap/pm/model";

export function nodeType(schema: Schema, name: "doc" | "line" | "chord" | "text"): NodeType {
  const t = schema.nodes[name];
  if (!t) throw new Error(`editor schema has no node type "${name}"`);
  return t;
}

export function markType(schema: Schema, name: "bold" | "voice"): MarkType {
  const t = schema.marks[name];
  if (!t) throw new Error(`editor schema has no mark type "${name}"`);
  return t;
}
