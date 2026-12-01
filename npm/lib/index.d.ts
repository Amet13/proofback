export interface RoundFile {
  $schema: string;
  schema_version: number;
  round: { name: string; created: string; anonymized: boolean; source: Record<string, unknown> };
  items: Array<Record<string, unknown>>;
}
export function load(): Promise<string>;
export function importReview(
  pdf: Uint8Array,
  opts: { synctex?: Uint8Array; sources: Record<string, string>; round: string; anonymize?: boolean },
): RoundFile;
export function patch(round: RoundFile, sources: Record<string, string>, ids?: string[]): string;
export function exportRound(round: RoundFile, format: 'markdown' | 'letter_markdown' | 'letter_latex' | 'sarif'): string;
export function answer(pdf: Uint8Array, round: RoundFile, author?: string): Uint8Array;
export function resolveItem(
  round: RoundFile,
  sources: Record<string, string>,
  id: string,
  opts?: { status?: string; reply?: string; author?: string },
): RoundFile;

/** A locator query: at least one of `rect` and `text`. */
export interface LocateQuery {
  /** 1-based page. */
  page: number;
  /** `[x0, y0, x1, y1]` in PDF points, origin at the bottom left. */
  rect?: [number, number, number, number];
  /** The text at that position. */
  text?: string;
}
/**
 * Where a query points. With confidence `page` there is no source location. Lines
 * and columns are 1-based; columns count Unicode code points; `end_column` is
 * exclusive. Schema: https://amet13.github.io/proofback/schema/locate-v1.json
 */
export interface LocateResult {
  file?: string;
  line?: number;
  column?: number;
  end_line?: number;
  end_column?: number;
  confidence: 'exact' | 'line' | 'region' | 'page';
  reason: string;
}
export function locate(
  pdf: Uint8Array,
  opts: { synctex?: Uint8Array; sources: Record<string, string>; queries: LocateQuery[] },
): LocateResult[];
