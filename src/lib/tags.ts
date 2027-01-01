export const TAG_PALETTE = [
  "#EF5350",
  "#FF7043",
  "#FFA726",
  "#FFCA28",
  "#9CCC65",
  "#66BB6A",
  "#26A69A",
  "#26C6DA",
  "#29B6F6",
  "#42A5F5",
  "#5C6BC0",
  "#7E57C2",
  "#AB47BC",
  "#EC407A",
  "#8D6E63",
  "#78909C",
];

export const TAG_FALLBACK_COLOR = "#78909C";

export function getTagColor(tag: string, tagColors: Record<string, string>): string {
  return tagColors[tag] ?? TAG_FALLBACK_COLOR;
}

export function pickRandomTagColor(): string {
  return TAG_PALETTE[Math.floor(Math.random() * TAG_PALETTE.length)];
}
