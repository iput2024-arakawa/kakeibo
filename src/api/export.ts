import { invoke } from "@tauri-apps/api/core";

/** CSV 書き出しの種類。 */
export type ExportKind = "EXPENSE" | "INCOME";

/** CSV 書き出しの入力。 */
export interface ExportCsvInput {
  kind: ExportKind;
  startDate: string;
  endDate: string;
  destinationPath: string;
}

/** CSV 書き出しの結果。 */
export interface ExportCsvResult {
  rowCount: number;
  fileName: string;
}

/** 指定期間・種類のデータを UTF-8(BOM つき) CSV として保存先パスに書き出す。 */
export async function exportCsvToFile(
  input: ExportCsvInput,
): Promise<ExportCsvResult> {
  return invoke<ExportCsvResult>("export_csv_to_file", { input });
}
