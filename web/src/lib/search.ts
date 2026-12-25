/** The words of a search, in lower case. */
export const searchWords = (query: string) =>
  query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);

/** Whether `text` has every word, in any order and inside other words too. */
export function hasWords(text: string, words: string[]) {
  const lower = text.toLocaleLowerCase();
  return words.every((word) => lower.includes(word));
}
